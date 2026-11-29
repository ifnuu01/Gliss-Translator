import {
  For,
  Show,
  createEffect,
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
  getConfig,
  listOcrLanguages,
  normalizeGlossaError,
  saveConfig,
  setEdgeDockState,
} from "../lib/ipc";
import { TARGET_LANGUAGES } from "../lib/languages";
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
  type ShortcutConfig,
  type ThemeMode,
  type TranslationProvider,
} from "../lib/types";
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
  { value: "openai-compatible", label: "OpenAI-Compatible" },
  { value: "gemini", label: "Google Gemini" },
  { value: "ollama", label: "Local Ollama" },
];

export interface SettingsViewProps {
  config?: AppConfig;
  onConfigChange?: (next: AppConfig) => void;
  onBack: () => void;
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

  let isDisposed = false;
  let userMutatedBeforeLoad = false;
  let saveSeq = 0;
  let aiDebounceTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingAiNotice = "Translation engine updated";

  const clearAiDebounce = (): void => {
    if (aiDebounceTimer !== undefined) {
      clearTimeout(aiDebounceTimer);
      aiDebounceTimer = undefined;
    }
  };

  createEffect(() => {
    if (props.config) {
      setConfig(cloneConfig(props.config));
    }
  });

  const persistConfig = async (
    nextConfig: AppConfig,
    notice?: string,
  ): Promise<void> => {
    userMutatedBeforeLoad = true;
    const reqSeq = ++saveSeq;
    const snapshot = cloneConfig(nextConfig);

    setConfig(snapshot);
    applyDocumentTheme(snapshot.theme);
    props.onConfigChange?.(cloneConfig(snapshot));
    setErrorMessage(null);

    try {
      const saved = await saveConfig(snapshot);
      if (isDisposed || reqSeq !== saveSeq) {
        return;
      }
      setConfig(cloneConfig(saved));
      applyDocumentTheme(saved.theme);
      setStatusMessage(notice ?? "Settings saved");
    } catch (err: unknown) {
      if (isDisposed || reqSeq !== saveSeq) {
        return;
      }
      const normalized = normalizeGlossaError(err);
      setErrorMessage(normalized.message);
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
      dockErr = normalizeGlossaError(err).message;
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

  const updateAiProvider = (
    patch: Partial<AiProviderConfig>,
    notice = "Translation engine updated",
    debounce = false,
  ): void => {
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
      void persistConfig(nextConfig, notice);
      return;
    }

    userMutatedBeforeLoad = true;
    setConfig(cloneConfig(nextConfig));
    props.onConfigChange?.(cloneConfig(nextConfig));
    pendingAiNotice = notice;
    clearAiDebounce();
    aiDebounceTimer = setTimeout(() => {
      aiDebounceTimer = undefined;
      void persistConfig(config(), pendingAiNotice);
    }, 250);
  };

  const flushPendingAiSave = (): void => {
    if (aiDebounceTimer !== undefined) {
      clearAiDebounce();
      void persistConfig(config(), pendingAiNotice);
    }
  };

  onMount(() => {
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
          setConfig(cloneConfig(loaded));
          applyDocumentTheme(loaded.theme);
        })
        .catch((err: unknown) => {
          if (!isDisposed) {
            setErrorMessage(normalizeGlossaError(err).message);
          }
        });
    }

    const handleGlobalKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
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

  const modelPlaceholder = (): string => {
    switch (config().aiProvider.provider) {
      case "ollama":
        return "llama3.2";
      case "gemini":
        return "gemini-2.5-flash";
      case "openai-compatible":
        return "gpt-4o-mini";
      default:
        return "";
    }
  };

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
        ariaLabel="Glossa settings"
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
                  Launch Glossa automatically when Windows starts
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
                placeholder="Term to protect (e.g. Glossa Core)"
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
            <div class="flex items-center justify-between gap-4">
              <div class="min-w-0">
                <label
                  for="settings-provider-select"
                  class="block text-[13.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  Optional AI Provider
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
                  updateAiProvider({ provider: nextProvider });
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
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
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
                      onBlur={flushPendingAiSave}
                      class="w-full h-8 px-2.5 rounded-[8px] text-xs font-mono border bg-transparent"
                      style={{
                        color: "var(--text-primary)",
                        "border-color": "var(--interactive-rim)",
                        "background-color": "var(--capsule-bg)",
                      }}
                    />
                  </div>

                  <div class="space-y-1 min-w-0">
                    <label
                      for="settings-ai-model"
                      class="block text-xs font-medium"
                      style={{ color: "var(--text-muted)" }}
                    >
                      Model
                    </label>
                    <input
                      id="settings-ai-model"
                      type="text"
                      value={config().aiProvider.model}
                      placeholder={modelPlaceholder()}
                      autocomplete="off"
                      spellcheck={false}
                      onInput={(event) =>
                        updateAiProvider(
                          { model: event.currentTarget.value },
                          "Model updated",
                          true,
                        )
                      }
                      onBlur={flushPendingAiSave}
                      class="w-full h-8 px-2.5 rounded-[8px] text-xs font-mono border bg-transparent"
                      style={{
                        color: "var(--text-primary)",
                        "border-color": "var(--interactive-rim)",
                        "background-color": "var(--capsule-bg)",
                      }}
                    />
                  </div>
                </div>

                <div class="space-y-1">
                  <label
                    for="settings-ai-api-key"
                    class="block text-xs font-medium"
                    style={{ color: "var(--text-muted)" }}
                  >
                    API Key
                  </label>
                  <input
                    id="settings-ai-api-key"
                    type="password"
                    value={config().aiProvider.apiKey}
                    placeholder={
                      config().aiProvider.provider === "ollama"
                        ? "Optional for local Ollama"
                        : "Enter API key"
                    }
                    autocomplete="off"
                    spellcheck={false}
                    onInput={(event) =>
                      updateAiProvider(
                        { apiKey: event.currentTarget.value },
                        "API key updated",
                        true,
                      )
                    }
                    onBlur={flushPendingAiSave}
                    class="w-full h-8 px-2.5 rounded-[8px] text-xs font-mono border bg-transparent"
                    style={{
                      color: "var(--text-primary)",
                      "border-color": "var(--interactive-rim)",
                      "background-color": "var(--capsule-bg)",
                    }}
                  />
                </div>
              </div>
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
