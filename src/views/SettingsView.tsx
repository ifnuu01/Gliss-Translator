import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onMount,
  type Component,
} from "solid-js";
import { BrandMark } from "../components/BrandMark";
import {
  GlidingSegmented,
  type SegmentedOption,
} from "../components/GlidingSegmented";
import { ScrollMaskArea } from "../components/ScrollMaskArea";
import {
  clearApiKey,
  getConfig,
  listOcrLanguages,
  listProviderModels,
  normalizeGlissError,
  saveConfig,
  setApiKey,
  setEdgeDockState,
  testAiProvider,
} from "../lib/ipc";
import { TARGET_LANGUAGES } from "../lib/languages";
import {
  PROVIDER_PRESETS,
  canListModelsWithoutApiKey,
  detectActivePresetId,
  type ProviderPreset,
} from "../lib/providerPresets";
import {
  formatKeyboardEventToShortcut,
  parseShortcutSpec,
  validateShortcuts,
} from "../lib/shortcuts";
import {
  createDefaultConfig,
  type AiProviderConfig,
  type AppConfig,
  type DockSide,
  type EdgeDockConfig,
  type GlossaryRule,
  type OcrLanguageInfo,
  type ProviderModelInfo,
  type ProviderTestResult,
  type ShortcutConfig,
  type ThemeMode,
  type TranslationProvider,
} from "../lib/types";
import {
  checkForUpdates,
  downloadUpdate,
  installAndRelaunch,
  loadAppVersion,
  updaterState,
} from "../lib/updater";
import { startWindowDragFromMouseDown } from "../lib/windowControls";

const DOCK_SIDE_OPTIONS: readonly [
  SegmentedOption<DockSide>,
  SegmentedOption<DockSide>,
] = [
  { value: "left", label: "Dock Left", id: "settings-dock-left" },
  { value: "right", label: "Dock Right", id: "settings-dock-right" },
];

const THEME_OPTIONS: readonly [
  SegmentedOption<ThemeMode>,
  SegmentedOption<ThemeMode>,
] = [
  { value: "dark", label: "Smoked Glass Dark", id: "settings-theme-dark" },
  { value: "light", label: "Daylight Glass Light", id: "settings-theme-light" },
];

const PROVIDER_OPTIONS: readonly { value: TranslationProvider; label: string }[] = [
  { value: "gtx", label: "Google GTX Default" },
  { value: "deepl", label: "DeepL" },
  { value: "openai-compatible", label: "OpenAI-Compatible (Groq, DeepSeek, OpenRouter, OpenAI)" },
  { value: "gemini", label: "Google Gemini" },
  { value: "ollama", label: "Local Ollama" },
];

export interface SettingsViewProps {
  config?: AppConfig;
  onConfigChange?: (next: AppConfig) => void;
  onBack: () => void;
  focusUpdatesSeq?: number;
  class?: string;
}

function cloneConfig(cfg: AppConfig): AppConfig {
  return {
    ...cfg,
    edgeDock: { ...cfg.edgeDock },
    shortcuts: { ...cfg.shortcuts },
    aiProvider: { ...cfg.aiProvider },
    customGlossary: (cfg.customGlossary ?? []).map((rule) => ({ ...rule })),
  };
}

function applyDocumentTheme(theme: ThemeMode): void {
  if (typeof document === "undefined") {
    return;
  }
  document.documentElement.dataset.theme = theme;
}

export const SettingsView: Component<SettingsViewProps> = (props) => {
  const [config, setConfig] = createSignal<AppConfig>(
    props.config ? cloneConfig(props.config) : createDefaultConfig(),
  );
  const [statusMessage, setStatusMessage] = createSignal("");
  const [errorMessage, setErrorMessage] = createSignal<string | null>(null);
  const [ocrLanguages, setOcrLanguages] = createSignal<OcrLanguageInfo[]>([]);
  const [glossaryTerm, setGlossaryTerm] = createSignal("");
  const [glossaryReplacement, setGlossaryReplacement] = createSignal("");
  const [glossaryError, setGlossaryError] = createSignal<string | null>(null);
  const [apiKeyDraft, setApiKeyDraft] = createSignal("");
  const [apiKeyBusy, setApiKeyBusy] = createSignal(false);
  const [testBusy, setTestBusy] = createSignal(false);
  const [testResult, setTestResult] = createSignal<ProviderTestResult | null>(null);
  const [testError, setTestError] = createSignal<string | null>(null);
  const [availableModels, setAvailableModels] = createSignal<ProviderModelInfo[]>([]);
  const [modelsLoading, setModelsLoading] = createSignal(false);
  const [modelsError, setModelsError] = createSignal<string | null>(null);
  const [modelDropdownOpen, setModelDropdownOpen] = createSignal(false);
  const [modelsBrowseAll, setModelsBrowseAll] = createSignal(false);

  const activePresetId = (): string | null => detectActivePresetId(config().aiProvider);
  const fallbackToGtxEnabled = (): boolean => config().aiProvider.fallbackToGtx ?? true;

  const supportsLiveModelList = (ai: AiProviderConfig): boolean =>
    ai.provider !== "gtx" && ai.provider !== "deepl";

  const canAutoFetchModels = (ai: AiProviderConfig): boolean =>
    supportsLiveModelList(ai) && (Boolean(ai.hasApiKey) || canListModelsWithoutApiKey(ai));

  const filteredModels = createMemo(() => {
    const models = availableModels();
    if (modelsBrowseAll()) {
      return models;
    }
    const query = config().aiProvider.model.trim().toLowerCase();
    if (query.length === 0) {
      return models;
    }
    return models.filter(
      (model) =>
        model.id.toLowerCase().includes(query) ||
        model.label.toLowerCase().includes(query) ||
        (model.ownedBy ?? "").toLowerCase().includes(query),
    );
  });

  const isSavedModelStale = createMemo(() => {
    if (modelsLoading()) {
      return false;
    }
    const models = availableModels();
    const currentModel = config().aiProvider.model.trim();
    if (models.length === 0 || currentModel.length === 0) {
      return false;
    }
    return !models.some((model) => model.id === currentModel);
  });

  const clearTestFeedback = (): void => {
    setTestResult(null);
    setTestError(null);
  };

  let isDisposed = false;
  let userMutatedBeforeLoad = false;
  let saveSeq = 0;
  let modelsReqSeq = 0;
  let aiDebounceTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingAiSavePromise: Promise<void> | null = null;
  let pendingAiNotice = "Translation engine updated";
  let aboutUpdatesRef: HTMLDivElement | undefined;
  let modelPickerRef: HTMLDivElement | undefined;

  const clearAiDebounce = (): void => {
    if (aiDebounceTimer !== undefined) {
      clearTimeout(aiDebounceTimer);
      aiDebounceTimer = undefined;
    }
  };

  const resetModelsState = (): void => {
    modelsReqSeq += 1;
    setAvailableModels([]);
    setModelsLoading(false);
    setModelsError(null);
    setModelDropdownOpen(false);
    setModelsBrowseAll(false);
  };

  createEffect(() => {
    if (props.config) {
      setConfig(cloneConfig(props.config));
    }
  });

  createEffect(() => {
    if (!modelDropdownOpen() || typeof document === "undefined") {
      return;
    }
    const handleOutsideClick = (event: MouseEvent): void => {
      const target = event.target;
      if (target instanceof Node && modelPickerRef && !modelPickerRef.contains(target)) {
        setModelDropdownOpen(false);
        setModelsBrowseAll(false);
      }
    };
    document.addEventListener("mousedown", handleOutsideClick);
    onCleanup(() => {
      document.removeEventListener("mousedown", handleOutsideClick);
    });
  });

  createEffect(() => {
    const seq = props.focusUpdatesSeq ?? 0;
    if (seq > 0 && typeof aboutUpdatesRef?.scrollIntoView === "function") {
      aboutUpdatesRef.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  });

  const persistConfig = async (
    nextConfig: AppConfig,
    notice?: string,
  ): Promise<AppConfig | null> => {
    userMutatedBeforeLoad = true;
    const reqSeq = ++saveSeq;
    const snapshot = cloneConfig(nextConfig);
    snapshot.aiProvider.apiKey = "";

    setConfig(snapshot);
    applyDocumentTheme(snapshot.theme);
    props.onConfigChange?.(cloneConfig(snapshot));
    setErrorMessage(null);

    try {
      const saved = await saveConfig(snapshot);
      if (isDisposed || reqSeq !== saveSeq) {
        return null;
      }
      const clonedSaved = cloneConfig(saved);
      setConfig(clonedSaved);
      applyDocumentTheme(clonedSaved.theme);
      props.onConfigChange?.(cloneConfig(clonedSaved));
      setStatusMessage(notice ?? "Settings saved");
      return clonedSaved;
    } catch (err: unknown) {
      if (isDisposed || reqSeq !== saveSeq) {
        return null;
      }
      const normalized = normalizeGlissError(err);
      setErrorMessage(normalized.message);
      return null;
    }
  };

  const updateEdgeDock = async (
    patch: Partial<EdgeDockConfig>,
    notice: string,
  ): Promise<void> => {
    const current = config();
    const nextDock: EdgeDockConfig = {
      ...current.edgeDock,
      ...patch,
    };
    const nextConfig: AppConfig = {
      ...current,
      edgeDock: nextDock,
    };

    userMutatedBeforeLoad = true;
    setConfig(cloneConfig(nextConfig));
    props.onConfigChange?.(cloneConfig(nextConfig));
    setErrorMessage(null);

    let dockErr: string | null = null;
    try {
      await setEdgeDockState(nextDock);
    } catch (err: unknown) {
      dockErr = normalizeGlissError(err).message;
    }

    await persistConfig(nextConfig, notice);
    if (dockErr && !isDisposed) {
      setErrorMessage(dockErr);
    }
  };

  const handleAddGlossaryRule = (): void => {
    const normalizedTerm = glossaryTerm().trim().replace(/\s+/g, " ");
    const normalizedReplacement = glossaryReplacement().trim();
    if (normalizedTerm.length === 0) {
      setGlossaryError("Glossary term cannot be empty.");
      return;
    }

    const existing = config().customGlossary ?? [];
    if (existing.length >= 200) {
      setGlossaryError("Glossary limit of 200 rules reached.");
      return;
    }

    const lowerTerm = normalizedTerm.toLowerCase();
    if (existing.some((rule) => rule.term.toLowerCase() === lowerTerm)) {
      setGlossaryError(`Rule for "${normalizedTerm}" already exists.`);
      return;
    }

    setGlossaryError(null);
    setGlossaryTerm("");
    setGlossaryReplacement("");
    const nextRules: GlossaryRule[] = [
      ...existing,
      { term: normalizedTerm, replacement: normalizedReplacement },
    ];
    void persistConfig(
      { ...config(), customGlossary: nextRules },
      `Added glossary rule "${normalizedTerm}"`,
    );
  };

  const handleRemoveGlossaryRule = (idx: number): void => {
    const existing = config().customGlossary ?? [];
    const removed = existing[idx];
    const nextRules = existing.filter((_, i) => i !== idx);
    setGlossaryError(null);
    void persistConfig(
      { ...config(), customGlossary: nextRules },
      removed ? `Removed glossary rule "${removed.term}"` : "Glossary updated",
    );
  };

  const updateShortcut = (
    field: keyof ShortcutConfig,
    rawValue: string,
  ): void => {
    const current = config();
    const parsed = parseShortcutSpec(rawValue);
    const candidateValue = parsed ? parsed.canonical : rawValue.trim();
    const candidateShortcuts: ShortcutConfig = {
      ...current.shortcuts,
      [field]: candidateValue,
    };
    const validationErr = validateShortcuts(candidateShortcuts);
    if (validationErr !== null) {
      setErrorMessage(validationErr);
      return;
    }

    const nextConfig: AppConfig = {
      ...current,
      shortcuts: {
        translateSelection:
          parseShortcutSpec(candidateShortcuts.translateSelection)?.canonical ??
          candidateShortcuts.translateSelection,
        openWordbook:
          parseShortcutSpec(candidateShortcuts.openWordbook)?.canonical ??
          candidateShortcuts.openWordbook,
        snapOcr:
          parseShortcutSpec(candidateShortcuts.snapOcr)?.canonical ??
          candidateShortcuts.snapOcr,
      },
    };
    void persistConfig(nextConfig, "Shortcut updated");
  };

  const handleShortcutKeyDown = (
    field: keyof ShortcutConfig,
    event: KeyboardEvent,
  ): void => {
    if (event.key === "Tab" || event.key === "Escape") {
      return;
    }
    const combo = formatKeyboardEventToShortcut(event);
    if (combo !== null) {
      event.preventDefault();
      updateShortcut(field, combo);
    }
  };

  const normalizeEndpointUrl = (raw: string): string =>
    raw.trim().replace(/\/+$/, "").toLowerCase();

  const runPendingAiSave = (
    nextConfig: AppConfig,
    notice: string,
  ): Promise<AppConfig | null> => {
    const promise = persistConfig(nextConfig, notice);
    const tracked = promise.then(
      () => undefined,
      () => undefined,
    );
    pendingAiSavePromise = tracked;
    void tracked.finally(() => {
      if (pendingAiSavePromise === tracked) {
        pendingAiSavePromise = null;
      }
    });
    return promise;
  };

  const flushPendingAiSave = async (): Promise<void> => {
    if (aiDebounceTimer !== undefined) {
      clearAiDebounce();
      await runPendingAiSave(config(), pendingAiNotice);
      return;
    }
    if (pendingAiSavePromise !== null) {
      await pendingAiSavePromise;
    }
  };

  const fetchLiveModels = async (options?: {
    autoSelectIfEmpty?: boolean;
  }): Promise<void> => {
    setModelsError(null);
    if (!supportsLiveModelList(config().aiProvider)) {
      modelsReqSeq += 1;
      setAvailableModels([]);
      setModelsLoading(false);
      setModelDropdownOpen(false);
      return;
    }

    await flushPendingAiSave();
    if (isDisposed || !supportsLiveModelList(config().aiProvider)) {
      modelsReqSeq += 1;
      setAvailableModels([]);
      setModelsLoading(false);
      setModelDropdownOpen(false);
      return;
    }

    const reqSeq = ++modelsReqSeq;
    setModelsLoading(true);
    try {
      const result = await listProviderModels();
      if (isDisposed || reqSeq !== modelsReqSeq) {
        return;
      }
      setAvailableModels(result.models);
      if (
        options?.autoSelectIfEmpty &&
        config().aiProvider.model.trim() === "" &&
        result.models.length > 0
      ) {
        const picked = result.models[0].id;
        clearAiDebounce();
        const current = config();
        const nextConfig: AppConfig = {
          ...current,
          aiProvider: {
            ...current.aiProvider,
            model: picked,
          },
        };
        await runPendingAiSave(nextConfig, `Model set to ${picked}`);
      }
    } catch (err: unknown) {
      if (isDisposed || reqSeq !== modelsReqSeq) {
        return;
      }
      setModelsError(normalizeGlissError(err).message);
    } finally {
      if (!isDisposed && reqSeq === modelsReqSeq) {
        setModelsLoading(false);
      }
    }
  };

  const updateAiProvider = (
    patch: Partial<AiProviderConfig>,
    notice = "Translation engine updated",
    debounce = false,
  ): Promise<AppConfig | null> => {
    clearTestFeedback();
    const current = config();
    const nextConfig: AppConfig = {
      ...current,
      aiProvider: {
        ...current.aiProvider,
        ...patch,
      },
    };
    if (!debounce) {
      clearAiDebounce();
      return runPendingAiSave(nextConfig, notice);
    }

    userMutatedBeforeLoad = true;
    setConfig(cloneConfig(nextConfig));
    props.onConfigChange?.(cloneConfig(nextConfig));
    pendingAiNotice = notice;
    clearAiDebounce();
    aiDebounceTimer = setTimeout(() => {
      aiDebounceTimer = undefined;
      void runPendingAiSave(config(), pendingAiNotice);
    }, 250);
    return Promise.resolve(null);
  };

  const handleSelectModel = (modelId: string): void => {
    setModelDropdownOpen(false);
    setModelsBrowseAll(false);
    void updateAiProvider({ model: modelId }, `Model set to ${modelId}`, false);
  };

  const handleApplyPreset = async (preset: ProviderPreset): Promise<void> => {
    const current = config().aiProvider;
    const isSwitching =
      current.provider !== preset.provider ||
      normalizeEndpointUrl(current.endpoint) !== normalizeEndpointUrl(preset.endpoint);
    const shouldClearModel =
      isSwitching || preset.provider === "gtx" || preset.provider === "deepl";

    resetModelsState();
    const saved = await updateAiProvider(
      {
        provider: preset.provider,
        endpoint: preset.endpoint,
        ...(shouldClearModel ? { model: "" } : {}),
      },
      `${preset.name} preset applied`,
      false,
    );
    if (saved && !isDisposed && canAutoFetchModels(saved.aiProvider)) {
      void fetchLiveModels({ autoSelectIfEmpty: true });
    }
  };

  const handleProviderSelectChange = async (
    nextProvider: TranslationProvider,
  ): Promise<void> => {
    resetModelsState();
    const saved = await updateAiProvider({ provider: nextProvider });
    if (saved && !isDisposed && canAutoFetchModels(saved.aiProvider)) {
      void fetchLiveModels({ autoSelectIfEmpty: true });
    }
  };

  const handleTestConnection = async (): Promise<void> => {
    if (testBusy()) {
      return;
    }
    setTestBusy(true);
    clearTestFeedback();
    await flushPendingAiSave();
    try {
      const result = await testAiProvider();
      if (!isDisposed) {
        setTestResult(result);
      }
    } catch (err: unknown) {
      if (!isDisposed) {
        setTestError(normalizeGlissError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setTestBusy(false);
      }
    }
  };

  const handleSaveApiKey = async (): Promise<void> => {
    const trimmed = apiKeyDraft().trim();
    if (trimmed.length === 0) {
      setErrorMessage("API key cannot be empty.");
      return;
    }
    setApiKeyBusy(true);
    setErrorMessage(null);
    clearTestFeedback();
    await flushPendingAiSave();
    try {
      const saved = await setApiKey(trimmed);
      if (isDisposed) {
        return;
      }
      const next = cloneConfig(saved);
      setConfig(next);
      props.onConfigChange?.(cloneConfig(next));
      setApiKeyDraft("");
      setStatusMessage("API key saved in Windows Credential Manager");
      if (supportsLiveModelList(next.aiProvider)) {
        void fetchLiveModels({ autoSelectIfEmpty: true });
      }
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlissError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setApiKeyBusy(false);
      }
    }
  };

  const handleClearApiKey = async (): Promise<void> => {
    setApiKeyBusy(true);
    setErrorMessage(null);
    clearTestFeedback();
    await flushPendingAiSave();
    try {
      const saved = await clearApiKey();
      if (isDisposed) {
        return;
      }
      const next = cloneConfig(saved);
      setConfig(next);
      props.onConfigChange?.(cloneConfig(next));
      setApiKeyDraft("");
      setModelsError(null);
      if (!canListModelsWithoutApiKey(next.aiProvider)) {
        modelsReqSeq += 1;
        setAvailableModels([]);
        setModelsLoading(false);
        setModelDropdownOpen(false);
        setModelsBrowseAll(false);
      }
      setStatusMessage("API key cleared");
    } catch (err: unknown) {
      if (!isDisposed) {
        setErrorMessage(normalizeGlissError(err).message);
      }
    } finally {
      if (!isDisposed) {
        setApiKeyBusy(false);
      }
    }
  };

  onMount(() => {
    void loadAppVersion();

    void listOcrLanguages()
      .then((langs) => {
        if (!isDisposed) {
          setOcrLanguages(langs);
        }
      })
      .catch(() => {
        // Non-fatal: keep Automatic Windows Profile OCR fallback option available.
      });

    if (!props.config) {
      void getConfig()
        .then((loaded) => {
          if (isDisposed || userMutatedBeforeLoad) {
            return;
          }
          const cloned = cloneConfig(loaded);
          setConfig(cloned);
          applyDocumentTheme(cloned.theme);
          if (canAutoFetchModels(cloned.aiProvider)) {
            void fetchLiveModels({ autoSelectIfEmpty: true });
          }
        })
        .catch((err: unknown) => {
          if (!isDisposed) {
            setErrorMessage(normalizeGlissError(err).message);
          }
        });
    } else if (canAutoFetchModels(config().aiProvider)) {
      void fetchLiveModels({ autoSelectIfEmpty: true });
    }

    const handleGlobalKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        if (modelDropdownOpen()) {
          event.preventDefault();
          setModelDropdownOpen(false);
          setModelsBrowseAll(false);
          return;
        }
        event.preventDefault();
        props.onBack();
      }
    };

    window.addEventListener("keydown", handleGlobalKeyDown);
    onCleanup(() => {
      isDisposed = true;
      clearAiDebounce();
      window.removeEventListener("keydown", handleGlobalKeyDown);
    });
  });

  const endpointPlaceholder = (): string => {
    switch (config().aiProvider.provider) {
      case "deepl":
        return "Auto (api-free.deepl.com for :fx, api.deepl.com for Pro)";
      case "ollama":
        return "http://localhost:11434";
      case "gemini":
        return "https://generativelanguage.googleapis.com/v1beta";
      case "openai-compatible":
        return "https://api.openai.com/v1";
      default:
        return "";
    }
  };

  const modelPlaceholder = (): string => "Select or type a model ID";

  return (
    <section
      aria-label="Settings"
      class={
        props.class
          ? `raycast-window w-full h-full flex flex-col overflow-hidden text-left ${props.class}`
          : "raycast-window w-full h-full flex flex-col overflow-hidden text-left"
      }
    >
      <header
        data-testid="settings-drag-region"
        data-tauri-drag-region=""
        onMouseDown={startWindowDragFromMouseDown}
        class="rc-drag-region rc-header-pad flex items-center justify-between gap-3 px-5 py-3 border-b shrink-0 select-none"
        style={{ "border-color": "var(--divider)" }}
      >
        <div class="flex items-center gap-2.5 min-w-0">
          <span class="inline-flex items-center justify-center shrink-0" style={{ color: "var(--text-primary)" }}>
            <BrandMark size={18} />
          </span>
          <h1
            class="text-[13.5px] font-semibold tracking-[-0.01em] truncate"
            style={{ color: "var(--text-primary)" }}
          >
            Settings
          </h1>
        </div>
      </header>

      <Show when={errorMessage()}>
        {(msg) => (
          <div class="px-4 pt-3">
            <div
              role="alert"
              class="rounded-[10px] px-3.5 py-2.5 border text-xs"
              style={{
                "background-color": "var(--error-bg)",
                "border-color": "var(--error-border)",
                color: "var(--error-text)",
              }}
            >
              {msg()}
            </div>
          </div>
        )}
      </Show>

      <ScrollMaskArea
        id="settings-scroll-area"
        role="region"
        tabIndex={0}
        ariaLabel="Gliss settings"
        class="px-4 py-3.5 flex-1 min-h-0 space-y-4"
      >
        {/* General */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            General
          </div>
          <div class="raycast-split-pane p-1.5">
            <button
              type="button"
              role="switch"
              id="settings-open-at-login"
              aria-checked={config().openAtLogin}
              aria-label="Open at Login"
              onClick={() => {
                const nextValue = !config().openAtLogin;
                void persistConfig(
                  { ...config(), openAtLogin: nextValue },
                  nextValue ? "Open at Login enabled" : "Open at Login disabled",
                );
              }}
              class="rc-command-row"
            >
              <span class="min-w-0 flex flex-col py-1.5">
                <span
                  class="text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Open at Login
                </span>
                <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Launch Gliss automatically when Windows starts
                </span>
              </span>
              <span
                class="rc-switch-track shrink-0"
                data-checked={String(config().openAtLogin)}
                aria-hidden="true"
              >
                <span class="rc-switch-thumb" />
              </span>
            </button>
          </div>
        </div>

        {/* Global Shortcuts */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Global Shortcuts
          </div>
          <div class="raycast-split-pane p-1.5 space-y-0.5">
            <div class="rc-command-row !py-2">
              <label
                for="shortcut-translate-selection"
                class="text-[13.5px] font-medium"
                style={{ color: "var(--text-primary)" }}
              >
                Translate Selection
              </label>
              <div class="flex items-center gap-2 shrink-0">
                <span class="raycast-keycap" aria-hidden="true">
                  {config().shortcuts.translateSelection}
                </span>
                <input
                  id="shortcut-translate-selection"
                  type="text"
                  aria-label="Translate Selection shortcut"
                  value={config().shortcuts.translateSelection}
                  onKeyDown={(event) =>
                    handleShortcutKeyDown("translateSelection", event)
                  }
                  onInput={(event) =>
                    updateShortcut("translateSelection", event.currentTarget.value)
                  }
                  class="w-[108px] h-7 px-2 rounded-[6px] text-xs font-mono border bg-transparent"
                  style={{
                    color: "var(--text-primary)",
                    "border-color": "var(--interactive-rim)",
                    "background-color": "var(--capsule-bg)",
                  }}
                />
              </div>
            </div>

            <div class="rc-command-row !py-2" style={{ "border-color": "var(--divider)" }}>
              <label
                for="shortcut-open-wordbook"
                class="text-[13.5px] font-medium"
                style={{ color: "var(--text-primary)" }}
              >
                Open Wordbook
              </label>
              <div class="flex items-center gap-2 shrink-0">
                <span class="raycast-keycap" aria-hidden="true">
                  {config().shortcuts.openWordbook}
                </span>
                <input
                  id="shortcut-open-wordbook"
                  type="text"
                  aria-label="Open Wordbook shortcut"
                  value={config().shortcuts.openWordbook}
                  onKeyDown={(event) =>
                    handleShortcutKeyDown("openWordbook", event)
                  }
                  onInput={(event) =>
                    updateShortcut("openWordbook", event.currentTarget.value)
                  }
                  class="w-[108px] h-7 px-2 rounded-[6px] text-xs font-mono border bg-transparent"
                  style={{
                    color: "var(--text-primary)",
                    "border-color": "var(--interactive-rim)",
                    "background-color": "var(--capsule-bg)",
                  }}
                />
              </div>
            </div>

            <div class="rc-command-row !py-2" style={{ "border-color": "var(--divider)" }}>
              <label
                for="shortcut-snap-ocr"
                class="text-[13.5px] font-medium"
                style={{ color: "var(--text-primary)" }}
              >
                Snap OCR
              </label>
              <div class="flex items-center gap-2 shrink-0">
                <span class="raycast-keycap" aria-hidden="true">
                  {config().shortcuts.snapOcr}
                </span>
                <input
                  id="shortcut-snap-ocr"
                  type="text"
                  aria-label="Snap OCR shortcut"
                  value={config().shortcuts.snapOcr}
                  onKeyDown={(event) => handleShortcutKeyDown("snapOcr", event)}
                  onInput={(event) =>
                    updateShortcut("snapOcr", event.currentTarget.value)
                  }
                  class="w-[108px] h-7 px-2 rounded-[6px] text-xs font-mono border bg-transparent"
                  style={{
                    color: "var(--text-primary)",
                    "border-color": "var(--interactive-rim)",
                    "background-color": "var(--capsule-bg)",
                  }}
                />
              </div>
            </div>
          </div>
        </div>

        {/* Edge Dock */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Edge Dock
          </div>
          <div class="raycast-split-pane p-1.5 space-y-0.5">
            <button
              type="button"
              role="switch"
              id="settings-edge-dock-enabled"
              aria-checked={config().edgeDock.enabled}
              aria-label="Enable Edge Dock"
              onClick={() => {
                const nextEnabled = !config().edgeDock.enabled;
                void updateEdgeDock(
                  { enabled: nextEnabled },
                  nextEnabled ? "Edge Dock enabled" : "Edge Dock hidden",
                );
              }}
              class="rc-command-row"
            >
              <span class="min-w-0 flex flex-col py-1.5">
                <span
                  class="text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Enable Edge Dock
                </span>
                <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Keep the magnetic G handle pinned to your screen edge
                </span>
              </span>
              <span
                class="rc-switch-track shrink-0"
                data-checked={String(config().edgeDock.enabled)}
                aria-hidden="true"
              >
                <span class="rc-switch-thumb" />
              </span>
            </button>

            <div class="rc-command-row !py-2 flex-wrap sm:flex-nowrap gap-y-2">
              <div class="min-w-0 flex flex-col">
                <span
                  class="text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Dock Side
                </span>
                <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Snap the floating handle to the left or right display edge
                </span>
              </div>
              <div class="shrink-0">
                <GlidingSegmented
                  id="settings-dock-side-seg"
                  ariaLabel="Edge Dock side"
                  options={DOCK_SIDE_OPTIONS}
                  value={config().edgeDock.side}
                  onChange={(nextSide) => {
                    void updateEdgeDock(
                      { side: nextSide },
                      nextSide === "left"
                        ? "Edge Dock snapped left"
                        : "Edge Dock snapped right",
                    );
                  }}
                />
              </div>
            </div>

            <button
              type="button"
              role="switch"
              id="settings-idle-edge-peek"
              aria-checked={config().edgeDock.idleEdgePeek}
              aria-label="Idle Edge Peek"
              onClick={() => {
                const nextPeek = !config().edgeDock.idleEdgePeek;
                void updateEdgeDock(
                  { idleEdgePeek: nextPeek },
                  nextPeek
                    ? "Idle Edge Peek enabled"
                    : "Idle Edge Peek disabled",
                );
              }}
              class="rc-command-row"
            >
              <span class="min-w-0 flex flex-col py-1.5">
                <span
                  class="text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Idle Edge Peek
                </span>
                <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Tuck 6px into the screen edge when idle so scrollbars stay clear
                </span>
              </span>
              <span
                class="rc-switch-track shrink-0"
                data-checked={String(config().edgeDock.idleEdgePeek)}
                aria-hidden="true"
              >
                <span class="rc-switch-thumb" />
              </span>
            </button>
          </div>
        </div>

        {/* Selection Pill */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Selection Pill
          </div>
          <div class="raycast-split-pane p-1.5">
            <button
              type="button"
              role="switch"
              id="settings-selection-capsule"
              aria-checked={config().selectionPillEnabled}
              aria-label="Enable Selection Capsule"
              onClick={() => {
                const nextVal = !config().selectionPillEnabled;
                void persistConfig(
                  { ...config(), selectionPillEnabled: nextVal },
                  nextVal
                    ? "Selection Capsule enabled"
                    : "Selection Capsule disabled",
                );
              }}
              class="rc-command-row"
            >
              <span class="min-w-0 flex flex-col py-1.5">
                <span
                  class="text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Enable Selection Capsule
                </span>
                <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Show the compact Translate and Save capsule near selected text
                </span>
              </span>
              <span
                class="rc-switch-track shrink-0"
                data-checked={String(config().selectionPillEnabled)}
                aria-hidden="true"
              >
                <span class="rc-switch-thumb" />
              </span>
            </button>
          </div>
        </div>

        {/* Appearance */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Appearance
          </div>
          <div class="raycast-split-pane p-1.5">
            <div class="rc-command-row !py-2 flex-wrap sm:flex-nowrap gap-y-2">
              <div class="min-w-0 flex flex-col">
                <span
                  class="text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Theme
                </span>
                <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Switch between Smoked Glass Dark and Daylight Glass Light
                </span>
              </div>
              <div class="shrink-0">
                <GlidingSegmented
                  id="settings-theme-seg"
                  ariaLabel="Theme"
                  options={THEME_OPTIONS}
                  value={config().theme}
                  onChange={(nextTheme) => {
                    void persistConfig(
                      { ...config(), theme: nextTheme },
                      nextTheme === "dark"
                        ? "Smoked Glass Dark applied"
                        : "Daylight Glass Light applied",
                    );
                  }}
                />
              </div>
            </div>
          </div>
        </div>

        {/* Languages & OCR */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Languages &amp; OCR
          </div>
          <div class="raycast-split-pane p-3 space-y-3">
            <div class="flex items-center justify-between gap-4">
              <div class="min-w-0">
                <label
                  for="settings-secondary-target-lang"
                  class="block text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Secondary Target Language
                </label>
                <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Fallback target when Auto Detect matches your primary target language
                </p>
              </div>
              <select
                id="settings-secondary-target-lang"
                data-testid="settings-secondary-target-lang"
                aria-label="Secondary Target Language"
                value={config().secondaryTargetLang ?? "en"}
                onChange={(event) => {
                  const nextSecondary = event.currentTarget.value;
                  void persistConfig(
                    { ...config(), secondaryTargetLang: nextSecondary },
                    "Secondary language updated",
                  );
                }}
                class="h-8 px-2.5 rounded-[8px] text-xs font-medium border shrink-0"
                style={{
                  "background-color": "var(--lang-pill-bg)",
                  color: "var(--text-primary)",
                  "border-color": "var(--interactive-rim)",
                }}
              >
                <For each={TARGET_LANGUAGES}>
                  {(lang) => (
                    <option
                      value={lang.code}
                      selected={lang.code === (config().secondaryTargetLang ?? "en")}
                    >
                      {lang.name}
                    </option>
                  )}
                </For>
              </select>
            </div>

            <div
              class="pt-3 border-t flex items-center justify-between gap-4"
              style={{ "border-color": "var(--divider)" }}
            >
              <div class="min-w-0">
                <label
                  for="settings-ocr-language"
                  class="block text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Snap OCR Language
                </label>
                <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Choose an installed Windows OCR recognizer pack or follow your Windows profile
                </p>
              </div>
              <select
                id="settings-ocr-language"
                data-testid="settings-ocr-language"
                aria-label="Snap OCR Language"
                value={config().ocrLanguage ?? "auto"}
                onChange={(event) => {
                  const nextOcr = event.currentTarget.value;
                  void persistConfig(
                    { ...config(), ocrLanguage: nextOcr },
                    "Snap OCR language updated",
                  );
                }}
                class="h-8 px-2.5 rounded-[8px] text-xs font-medium border shrink-0 max-w-[200px]"
                style={{
                  "background-color": "var(--lang-pill-bg)",
                  color: "var(--text-primary)",
                  "border-color": "var(--interactive-rim)",
                }}
              >
                <option value="auto" selected={(config().ocrLanguage ?? "auto") === "auto"}>
                  Automatic (Windows Profile)
                </option>
                <For each={ocrLanguages()}>
                  {(pack) => (
                    <option
                      value={pack.tag}
                      selected={pack.tag === (config().ocrLanguage ?? "auto")}
                    >
                      {pack.displayName}
                    </option>
                  )}
                </For>
              </select>
            </div>
          </div>
        </div>

        {/* Custom Tech-Safe Glossary */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Custom Glossary
          </div>
          <div class="raycast-split-pane p-3 space-y-2.5">
            <p class="text-xs" style={{ color: "var(--text-muted)" }}>
              Protect domain terms verbatim or map them to preferred replacements when Tech-Safe is on
            </p>
            <div class="flex items-center gap-2 flex-wrap">
              <input
                type="text"
                data-testid="settings-glossary-term"
                aria-label="Glossary term"
                value={glossaryTerm()}
                placeholder="Term to protect (e.g. Gliss Core)"
                onInput={(event) => {
                  setGlossaryTerm(event.currentTarget.value);
                  setGlossaryError(null);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    handleAddGlossaryRule();
                  }
                }}
                class="rc-clean-input flex-1 min-w-[140px] h-8 px-2.5 rounded-[8px] border text-xs focus:outline-none"
                style={{
                  "background-color": "var(--lang-pill-bg)",
                  "border-color": "var(--interactive-rim)",
                  color: "var(--text-primary)",
                }}
              />
              <input
                type="text"
                data-testid="settings-glossary-replacement"
                aria-label="Preferred replacement"
                value={glossaryReplacement()}
                placeholder="Preferred translation (optional)"
                onInput={(event) => setGlossaryReplacement(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    handleAddGlossaryRule();
                  }
                }}
                class="rc-clean-input flex-1 min-w-[140px] h-8 px-2.5 rounded-[8px] border text-xs focus:outline-none"
                style={{
                  "background-color": "var(--lang-pill-bg)",
                  "border-color": "var(--interactive-rim)",
                  color: "var(--text-primary)",
                }}
              />
              <button
                type="button"
                data-testid="settings-glossary-add-btn"
                onClick={handleAddGlossaryRule}
                class="rc-pill-btn shrink-0"
              >
                Add Rule
              </button>
            </div>

            <Show when={glossaryError()}>
              {(errMsg) => (
                <p
                  role="alert"
                  data-testid="settings-glossary-error"
                  class="text-xs"
                  style={{ color: "var(--error-text)" }}
                >
                  {errMsg()}
                </p>
              )}
            </Show>

            <Show when={(config().customGlossary ?? []).length > 0}>
              <div
                data-testid="settings-glossary-list"
                class="pt-2 border-t space-y-1.5"
                style={{ "border-color": "var(--divider)" }}
              >
                <For each={config().customGlossary ?? []}>
                  {(rule, idx) => (
                    <div class="flex items-center justify-between gap-2 text-xs">
                      <div class="flex items-center gap-1.5 min-w-0">
                        <span class="raycast-lang-pill truncate">{rule.term}</span>
                        <span style={{ color: "var(--text-muted)" }}>
                          {rule.replacement.trim().length > 0
                            ? `-> ${rule.replacement}`
                            : "Keep original"}
                        </span>
                      </div>
                      <button
                        type="button"
                        data-testid={`settings-glossary-remove-${idx()}`}
                        aria-label={`Remove glossary rule ${rule.term}`}
                        onClick={() => handleRemoveGlossaryRule(idx())}
                        class="rc-pill-btn shrink-0"
                      >
                        Remove
                      </button>
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </div>
        </div>

        {/* Translation Engine / Optional AI Provider */}
        <div class="space-y-1.5">
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            Translation Engine
          </div>
          <div class="raycast-split-pane p-3 space-y-3">
            <div class="space-y-1.5" data-testid="settings-provider-presets">
              <div
                class="text-xs font-medium"
                style={{ color: "var(--text-muted)" }}
              >
                Quick Presets
              </div>
              <div class="grid grid-cols-2 sm:grid-cols-4 gap-1.5">
                <For each={PROVIDER_PRESETS}>
                  {(preset) => {
                    const isActive = (): boolean => activePresetId() === preset.id;
                    return (
                      <button
                        type="button"
                        data-testid={`settings-preset-${preset.id}`}
                        aria-pressed={isActive()}
                        data-active={String(isActive())}
                        onClick={() => void handleApplyPreset(preset)}
                        class="flex flex-col items-start gap-0.5 px-2.5 py-2 rounded-[8px] border text-left transition-colors"
                        classList={{
                          "hover:bg-[var(--row-hover)]": !isActive(),
                        }}
                        style={{
                          "background-color": isActive()
                            ? "var(--chip-active-bg)"
                            : "var(--capsule-bg)",
                          "border-color": isActive()
                            ? "var(--chip-active-bg)"
                            : "var(--chip-idle-border)",
                          color: isActive()
                            ? "var(--chip-active-text)"
                            : "var(--text-primary)",
                        }}
                      >
                        <span class="text-xs font-semibold leading-tight truncate w-full">
                          {preset.name}
                        </span>
                        <span
                          class="text-[10.5px] leading-tight truncate w-full"
                          style={{
                            color: isActive()
                              ? "var(--chip-active-text)"
                              : "var(--text-muted)",
                            opacity: isActive() ? "0.8" : "1",
                          }}
                        >
                          {preset.badge}
                        </span>
                      </button>
                    );
                  }}
                </For>
              </div>
            </div>

            <div
              class="pt-3 border-t flex items-center justify-between gap-4"
              style={{ "border-color": "var(--divider)" }}
            >
              <div class="min-w-0">
                <label
                  for="settings-provider-select"
                  class="block text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  API Protocol
                </label>
                <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                  Use free Google GTX by default or connect a BYOK / local model for Casual and Formal tone
                </p>
              </div>
              <select
                id="settings-provider-select"
                aria-label="Translation Engine"
                value={config().aiProvider.provider}
                onChange={(event) => {
                  const nextProvider = event.currentTarget
                    .value as TranslationProvider;
                  void handleProviderSelectChange(nextProvider);
                }}
                class="h-8 px-2.5 rounded-[8px] text-xs font-medium border shrink-0"
                style={{
                  "background-color": "var(--lang-pill-bg)",
                  color: "var(--text-primary)",
                  "border-color": "var(--interactive-rim)",
                }}
              >
                <For each={PROVIDER_OPTIONS}>
                  {(opt) => (
                    <option
                      value={opt.value}
                      selected={opt.value === config().aiProvider.provider}
                    >
                      {opt.label}
                    </option>
                  )}
                </For>
              </select>
            </div>

            <Show when={config().aiProvider.provider !== "gtx"}>
              <div
                class="pt-3 border-t space-y-2.5"
                style={{ "border-color": "var(--divider)" }}
              >
                <div
                  class={
                    config().aiProvider.provider === "deepl"
                      ? "grid grid-cols-1 gap-2.5"
                      : "grid grid-cols-1 sm:grid-cols-2 gap-2.5"
                  }
                >
                  <div class="space-y-1 min-w-0">
                    <label
                      for="settings-ai-endpoint"
                      class="block text-xs font-medium"
                      style={{ color: "var(--text-muted)" }}
                    >
                      Endpoint URL
                    </label>
                    <input
                      id="settings-ai-endpoint"
                      type="url"
                      value={config().aiProvider.endpoint}
                      placeholder={endpointPlaceholder()}
                      autocomplete="off"
                      spellcheck={false}
                      onInput={(event) =>
                        updateAiProvider(
                          { endpoint: event.currentTarget.value },
                          "Endpoint updated",
                          true,
                        )
                      }
                      onBlur={() => void flushPendingAiSave()}
                      class="w-full h-8 px-2.5 rounded-[8px] text-xs font-mono border bg-transparent"
                      style={{
                        color: "var(--text-primary)",
                        "border-color": "var(--interactive-rim)",
                        "background-color": "var(--capsule-bg)",
                      }}
                    />
                  </div>

                  <Show when={config().aiProvider.provider !== "deepl"}>
                    <div
                      ref={(el) => {
                        modelPickerRef = el;
                      }}
                      class="space-y-1 min-w-0 relative"
                    >
                      <div class="flex items-center justify-between gap-2">
                        <label
                          for="settings-ai-model"
                          class="block text-xs font-medium"
                          style={{ color: "var(--text-muted)" }}
                        >
                          Model
                        </label>
                        <button
                          type="button"
                          data-testid="settings-refresh-models-btn"
                          disabled={modelsLoading()}
                          onClick={() => void fetchLiveModels({ autoSelectIfEmpty: true })}
                          class="text-[11px] font-medium px-1.5 py-0.5 rounded-[5px] border transition-colors disabled:opacity-50"
                          style={{
                            color: "var(--text-muted)",
                            "border-color": "var(--chip-idle-border)",
                            "background-color": "var(--capsule-bg)",
                          }}
                        >
                          {modelsLoading() ? "Refreshing..." : "Refresh"}
                        </button>
                      </div>
                      <div class="relative flex items-center">
                        <input
                          id="settings-ai-model"
                          type="text"
                          value={config().aiProvider.model}
                          placeholder={modelPlaceholder()}
                          autocomplete="off"
                          spellcheck={false}
                          role="combobox"
                          aria-autocomplete="list"
                          aria-expanded={modelDropdownOpen() && availableModels().length > 0}
                          aria-controls="settings-model-listbox"
                          onFocus={() => {
                            if (availableModels().length > 0) {
                              setModelsBrowseAll(true);
                              setModelDropdownOpen(true);
                            }
                          }}
                          onInput={(event) => {
                            setModelsBrowseAll(false);
                            if (availableModels().length > 0) {
                              setModelDropdownOpen(true);
                            }
                            updateAiProvider(
                              { model: event.currentTarget.value },
                              "Model updated",
                              true,
                            );
                          }}
                          onBlur={() => void flushPendingAiSave()}
                          class="w-full h-8 pl-2.5 pr-7 rounded-[8px] text-xs font-mono border bg-transparent"
                          style={{
                            color: "var(--text-primary)",
                            "border-color": "var(--interactive-rim)",
                            "background-color": "var(--capsule-bg)",
                          }}
                        />
                        <button
                          type="button"
                          data-testid="settings-model-dropdown-toggle"
                          aria-label="Browse models"
                          onMouseDown={(event) => event.preventDefault()}
                          onClick={() => {
                            const nextOpen = !modelDropdownOpen();
                            setModelDropdownOpen(nextOpen);
                            if (nextOpen) {
                              setModelsBrowseAll(true);
                              if (availableModels().length === 0 && !modelsLoading()) {
                                void fetchLiveModels({ autoSelectIfEmpty: true });
                              }
                            } else {
                              setModelsBrowseAll(false);
                            }
                          }}
                          class="absolute right-1.5 inline-flex items-center justify-center w-5 h-5 rounded-[5px]"
                          style={{ color: "var(--text-muted)" }}
                        >
                          <svg
                            aria-hidden="true"
                            width="12"
                            height="12"
                            viewBox="0 0 16 16"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="1.6"
                            stroke-linecap="round"
                            stroke-linejoin="round"
                          >
                            <path d="M4 6l4 4 4-4" />
                          </svg>
                        </button>
                      </div>

                      <Show when={modelDropdownOpen() && availableModels().length > 0}>
                        <div
                          id="settings-model-listbox"
                          role="listbox"
                          data-testid="settings-model-dropdown"
                          class="absolute left-0 right-0 top-full mt-1 max-h-52 overflow-y-auto rounded-[10px] border p-1 z-50 space-y-0.5"
                          style={{
                            background: "var(--popover-bg)",
                            "border-color": "var(--win-border)",
                            "box-shadow": "0 14px 32px rgba(0, 0, 0, 0.45)",
                          }}
                        >
                          <Show
                            when={filteredModels().length > 0}
                            fallback={
                              <div
                                class="px-2.5 py-2 text-[11px]"
                                style={{ color: "var(--text-muted)" }}
                              >
                                No matching models
                              </div>
                            }
                          >
                            <For each={filteredModels()}>
                              {(model) => {
                                const isSelected = (): boolean =>
                                  config().aiProvider.model.trim() === model.id;
                                const showLabel = (): boolean =>
                                  model.label.trim().length > 0 &&
                                  model.label.trim() !== model.id.trim();
                                return (
                                  <button
                                    type="button"
                                    role="option"
                                    aria-selected={isSelected()}
                                    data-testid={`settings-model-option-${model.id}`}
                                    onMouseDown={(event) => event.preventDefault()}
                                    onClick={() => handleSelectModel(model.id)}
                                    class="w-full flex flex-col items-start gap-0.5 px-2.5 py-1.5 rounded-[7px] text-left transition-colors"
                                    classList={{
                                      "hover:bg-[var(--row-hover)]": !isSelected(),
                                    }}
                                    style={{
                                      "background-color": isSelected()
                                        ? "var(--row-active)"
                                        : "transparent",
                                      color: "var(--text-primary)",
                                    }}
                                  >
                                    <span class="text-xs font-mono truncate w-full">
                                      {model.id}
                                    </span>
                                    <Show when={showLabel() || Boolean(model.ownedBy)}>
                                      <span
                                        class="text-[10.5px] truncate w-full"
                                        style={{ color: "var(--text-muted)" }}
                                      >
                                        {[
                                          showLabel() ? model.label : "",
                                          model.ownedBy ?? "",
                                        ]
                                          .filter(Boolean)
                                          .join(" / ")}
                                      </span>
                                    </Show>
                                  </button>
                                );
                              }}
                            </For>
                          </Show>
                        </div>
                      </Show>

                      <Show when={modelsLoading()}>
                        <p class="text-[11px]" style={{ color: "var(--text-muted)" }}>
                          Loading models from provider...
                        </p>
                      </Show>

                      <Show when={modelsError()}>
                        {(errMsg) => (
                          <p
                            role="alert"
                            data-testid="settings-models-error"
                            class="text-[11px] break-words"
                            style={{ color: "var(--error-text)" }}
                          >
                            {errMsg()}
                          </p>
                        )}
                      </Show>

                      <Show when={isSavedModelStale()}>
                        <div
                          data-testid="settings-model-stale-notice"
                          class="rounded-[8px] px-2.5 py-1.5 border text-[11px] flex items-center justify-between gap-2 flex-wrap"
                          style={{
                            "background-color": "var(--capsule-bg)",
                            "border-color": "var(--interactive-rim)",
                            color: "var(--text-muted)",
                          }}
                        >
                          <span class="min-w-0">
                            Model not in live list.
                          </span>
                          <button
                            type="button"
                            data-testid="settings-model-stale-switch-btn"
                            onClick={() => handleSelectModel(availableModels()[0].id)}
                            class="font-mono font-medium underline shrink-0"
                            style={{ color: "var(--text-primary)" }}
                          >
                            Use {availableModels()[0].id}
                          </button>
                        </div>
                      </Show>
                    </div>
                  </Show>
                </div>

                <Show when={config().aiProvider.provider === "deepl"}>
                  <p
                    data-testid="settings-deepl-key-note"
                    class="text-xs"
                    style={{ color: "var(--text-muted)" }}
                  >
                    Keys ending in :fx automatically use the DeepL Free API.
                  </p>
                </Show>

                <div class="space-y-1.5">
                  <div class="flex items-center justify-between gap-2 flex-wrap">
                    <label
                      for="settings-ai-api-key"
                      class="block text-xs font-medium"
                      style={{ color: "var(--text-muted)" }}
                    >
                      API Key
                    </label>
                    <Show when={Boolean(config().aiProvider.hasApiKey)}>
                      <span
                        data-testid="settings-api-key-status"
                        class="raycast-lang-pill"
                      >
                        Saved in Windows Credential Manager
                      </span>
                    </Show>
                  </div>
                  <div class="flex items-center gap-2 flex-wrap sm:flex-nowrap">
                    <input
                      id="settings-ai-api-key"
                      type="password"
                      value={apiKeyDraft()}
                      placeholder={
                        config().aiProvider.hasApiKey
                          ? "Enter new API key to replace"
                          : config().aiProvider.provider === "ollama"
                            ? "Optional for local Ollama"
                            : "Enter API key"
                      }
                      autocomplete="off"
                      spellcheck={false}
                      onInput={(event) => setApiKeyDraft(event.currentTarget.value)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") {
                          event.preventDefault();
                          void handleSaveApiKey();
                        }
                      }}
                      class="flex-1 min-w-[160px] h-8 px-2.5 rounded-[8px] text-xs font-mono border bg-transparent"
                      style={{
                        color: "var(--text-primary)",
                        "border-color": "var(--interactive-rim)",
                        "background-color": "var(--capsule-bg)",
                      }}
                    />
                    <button
                      type="button"
                      data-testid="settings-api-key-save-btn"
                      disabled={apiKeyBusy() || apiKeyDraft().trim().length === 0}
                      onClick={() => void handleSaveApiKey()}
                      class="rc-pill-btn shrink-0"
                    >
                      {config().aiProvider.hasApiKey ? "Replace Key" : "Save Key"}
                    </button>
                    <Show when={Boolean(config().aiProvider.hasApiKey)}>
                      <button
                        type="button"
                        data-testid="settings-api-key-clear-btn"
                        disabled={apiKeyBusy()}
                        onClick={() => void handleClearApiKey()}
                        class="rc-pill-btn shrink-0"
                      >
                        Clear Key
                      </button>
                    </Show>
                  </div>
                </div>

                <div
                  class="pt-2 border-t"
                  style={{ "border-color": "var(--divider)" }}
                >
                  <button
                    type="button"
                    role="switch"
                    id="settings-ai-fallback-gtx"
                    data-testid="settings-ai-fallback-gtx"
                    aria-checked={fallbackToGtxEnabled()}
                    aria-label="Auto-fallback to Google GTX"
                    onClick={() => {
                      const nextFallback = !fallbackToGtxEnabled();
                      updateAiProvider(
                        { fallbackToGtx: nextFallback },
                        nextFallback
                          ? "Auto-fallback to Google GTX enabled"
                          : "Auto-fallback to Google GTX disabled",
                        false,
                      );
                    }}
                    class="rc-command-row"
                  >
                    <span class="min-w-0 flex flex-col py-1.5">
                      <span
                        class="text-[13px] font-medium"
                        style={{ color: "var(--text-primary)" }}
                      >
                        Auto-fallback to Google GTX
                      </span>
                      <span class="text-xs" style={{ color: "var(--text-muted)" }}>
                        Fall back to free Google GTX if the selected provider fails
                      </span>
                    </span>
                    <span
                      class="rc-switch-track shrink-0"
                      data-checked={String(fallbackToGtxEnabled())}
                      aria-hidden="true"
                    >
                      <span class="rc-switch-thumb" />
                    </span>
                  </button>
                </div>
              </div>
            </Show>

            <div
              class="pt-3 border-t flex items-center justify-between gap-3 flex-wrap sm:flex-nowrap"
              style={{ "border-color": "var(--divider)" }}
            >
              <div class="min-w-0 flex-1">
                <Show
                  when={testResult()}
                  fallback={
                    <Show
                      when={testError()}
                      fallback={
                        <p class="text-xs" style={{ color: "var(--text-muted)" }}>
                          Verify your active engine with a quick test translation.
                        </p>
                      }
                    >
                      {(errMsg) => (
                        <p
                          role="alert"
                          data-testid="settings-test-connection-error"
                          class="text-xs break-words"
                          style={{ color: "var(--error-text)" }}
                        >
                          {errMsg()}
                        </p>
                      )}
                    </Show>
                  }
                >
                  {(res) => (
                    <p
                      role="status"
                      aria-live="polite"
                      data-testid="settings-test-connection-result"
                      class="text-xs break-words"
                      style={{ color: "var(--text-primary)" }}
                    >
                      {`Connected to ${res().providerLabel} in ${res().latencyMs}ms \u2014 "${res().sampleOutput}"`}
                    </p>
                  )}
                </Show>
              </div>
              <button
                type="button"
                data-testid="settings-test-connection-btn"
                disabled={testBusy()}
                onClick={() => void handleTestConnection()}
                class="rc-pill-btn shrink-0"
              >
                {testBusy() ? "Testing..." : "Test Connection"}
              </button>
            </div>
          </div>
        </div>

        {/* About & Updates */}
        <div
          id="settings-about-updates"
          data-testid="settings-about-updates"
          ref={(el) => {
            aboutUpdatesRef = el;
          }}
          class="space-y-1.5"
        >
          <div
            class="px-2 text-[11.5px] font-medium"
            style={{ color: "var(--text-muted)" }}
          >
            About &amp; Updates
          </div>
          <div class="raycast-split-pane p-3 space-y-2.5">
            <div class="flex items-center justify-between gap-4 flex-wrap sm:flex-nowrap">
              <div class="min-w-0 space-y-1">
                <div class="flex items-center gap-2">
                  <span
                    class="text-[13.5px] font-medium"
                    style={{ color: "var(--text-primary)" }}
                  >
                    Gliss
                  </span>
                  <span
                    data-testid="about-app-version"
                    class="raycast-lang-pill"
                  >
                    v{updaterState().currentVersion}
                  </span>
                </div>
                <p
                  data-testid="updater-status-text"
                  class={
                    updaterState().status === "checking" ||
                    updaterState().status === "downloading"
                      ? "text-xs rc-pulse-label"
                      : "text-xs"
                  }
                  style={{ color: "var(--text-muted)" }}
                >
                  {(() => {
                    const state = updaterState();
                    switch (state.status) {
                      case "checking":
                        return "Checking for updates...";
                      case "up-to-date":
                        return "You are up to date.";
                      case "available":
                        return state.availableUpdate
                          ? `Update available: v${state.availableUpdate.version}`
                          : "Update available.";
                      case "downloading":
                        return state.progressPercent !== null
                          ? `Downloading update... ${state.progressPercent}%`
                          : "Downloading update...";
                      case "ready-to-restart":
                        return state.availableUpdate
                          ? `Gliss v${state.availableUpdate.version} is ready to install.`
                          : "Update downloaded and ready to install.";
                      case "error":
                        return "Update check did not complete.";
                      case "idle":
                      default:
                        return "Check GitHub Releases for new Gliss versions.";
                    }
                  })()}
                </p>
              </div>

              <div class="shrink-0">
                <Show
                  when={
                    updaterState().status === "idle" ||
                    updaterState().status === "up-to-date" ||
                    updaterState().status === "error"
                  }
                >
                  <button
                    type="button"
                    data-testid="updater-check-btn"
                    onClick={() => void checkForUpdates({ silent: false })}
                    class="rc-pill-btn"
                  >
                    Check for Updates
                  </button>
                </Show>

                <Show when={updaterState().status === "checking"}>
                  <button
                    type="button"
                    data-testid="updater-check-btn"
                    disabled={true}
                    class="rc-pill-btn"
                  >
                    Checking...
                  </button>
                </Show>

                <Show when={updaterState().status === "available"}>
                  <button
                    type="button"
                    data-testid="updater-download-btn"
                    data-active="true"
                    onClick={() => void downloadUpdate()}
                    class="rc-pill-btn"
                  >
                    Download Update
                  </button>
                </Show>

                <Show when={updaterState().status === "downloading"}>
                  <button
                    type="button"
                    data-testid="updater-downloading-btn"
                    disabled={true}
                    class="rc-pill-btn"
                  >
                    Downloading...
                  </button>
                </Show>

                <Show when={updaterState().status === "ready-to-restart"}>
                  <button
                    type="button"
                    data-testid="updater-restart-btn"
                    data-active="true"
                    onClick={() => void installAndRelaunch()}
                    class="rc-pill-btn"
                  >
                    Restart to Update
                  </button>
                </Show>
              </div>
            </div>

            <Show when={updaterState().status === "downloading"}>
              <div class="space-y-1.5 pt-1">
                <div
                  role="progressbar"
                  data-testid="updater-progress-bar"
                  aria-label="Update download progress"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={updaterState().progressPercent ?? undefined}
                  class="w-full h-2 rounded-full overflow-hidden border"
                  style={{
                    "background-color": "var(--capsule-bg)",
                    "border-color": "var(--pane-border)",
                  }}
                >
                  <Show
                    when={updaterState().progressPercent !== null}
                    fallback={
                      <div
                        data-testid="updater-progress-indeterminate"
                        class="rc-skeleton-bar !h-full w-full"
                      />
                    }
                  >
                    <div
                      data-testid="updater-progress-fill"
                      class="h-full rounded-full transition-[width] duration-150 ease-out"
                      style={{
                        width: `${updaterState().progressPercent ?? 0}%`,
                        "background-color": "var(--text-primary)",
                      }}
                    />
                  </Show>
                </div>
                <div class="flex items-center justify-between text-[11px]">
                  <span style={{ color: "var(--text-muted)" }}>
                    {updaterState().progressPercent !== null
                      ? `${updaterState().progressPercent}%`
                      : "Downloading..."}
                  </span>
                </div>
              </div>
            </Show>

            <Show
              when={
                (updaterState().status === "available" ||
                  updaterState().status === "downloading" ||
                  updaterState().status === "ready-to-restart") &&
                (updaterState().availableUpdate?.body ?? "").trim().length > 0
              }
            >
              <div
                data-testid="updater-release-notes"
                class="pt-2.5 border-t space-y-1"
                style={{ "border-color": "var(--divider)" }}
              >
                <div
                  class="text-[11px] font-medium"
                  style={{ color: "var(--text-muted)" }}
                >
                  Release Notes
                </div>
                <div
                  class="max-h-[120px] overflow-y-auto rounded-[8px] px-2.5 py-2 border text-xs leading-relaxed whitespace-pre-wrap"
                  style={{
                    "background-color": "var(--capsule-bg)",
                    "border-color": "var(--pane-border)",
                    color: "var(--text-source)",
                  }}
                >
                  {updaterState().availableUpdate?.body}
                </div>
              </div>
            </Show>

            <Show
              when={
                updaterState().status === "error" &&
                (updaterState().errorMessage ?? "").trim().length > 0
              }
            >
              <p
                role="alert"
                data-testid="updater-error-banner"
                class="rounded-[8px] px-2.5 py-2 border text-xs"
                style={{
                  "background-color": "var(--error-bg)",
                  "border-color": "var(--error-border)",
                  color: "var(--error-text)",
                }}
              >
                {updaterState().errorMessage}
              </p>
            </Show>
          </div>
        </div>
      </ScrollMaskArea>

      <footer
        class="rc-footer-pad flex items-center justify-between gap-2 px-4 py-3 border-t shrink-0"
        style={{ "border-color": "var(--divider)" }}
      >
        <div class="flex items-center gap-3 min-w-0">
          <button
            type="button"
            id="settings-circle-back"
            aria-label="Back to Translate"
            onClick={() => props.onBack()}
            class="circle-btn-wrap hit-44 hit-center hit-compact-y -ml-0.5 relative"
          >
            <span class="raycast-circle-btn">
              <svg
                aria-hidden="true"
                width="13"
                height="13"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                stroke-width="1.6"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <path d="M10 3.5L5.5 8L10 12.5" />
              </svg>
            </span>
            <span class="rc-tooltip rc-tooltip-start z-20" aria-hidden="true">
              Back to Translate
            </span>
          </button>

          <span
            role="status"
            aria-live="polite"
            class="text-xs truncate"
            style={{ color: "var(--text-muted)" }}
          >
            {statusMessage()}
          </span>
        </div>

        <div class="raycast-bottom-capsule shrink-0">
          <button
            type="button"
            id="settings-back-btn"
            onClick={() => props.onBack()}
            class="hit-44 hit-center hit-compact-y px-2.5"
          >
            <span
              class="inline-flex items-center gap-2 text-[12.5px] font-medium whitespace-nowrap"
              style={{ color: "var(--text-primary)" }}
            >
              <span>Back to Translate</span>
              <span class="raycast-keycap" aria-hidden="true">
                Esc
              </span>
            </span>
          </button>
        </div>
      </footer>
    </section>
  );
};
