import {
  For,
  Match,
  Show,
  Switch,
  batch,
  createSignal,
  onCleanup,
  onMount,
  type Component,
} from "solid-js";
import {
  getConfig,
  isTauriRuntime,
  minimizeToEdgeDock,
  normalizeGlissError,
  patchTranslatePreferences,
  queryWordbook,
  setWindowPinned,
  triggerSnapOcr,
} from "./lib/ipc";
import { matchesShortcutEvent } from "./lib/shortcuts";
import {
  createDefaultConfig,
  type AppConfig,
  type Direction,
  type ThemeMode,
  type TranslatePreferencePatch,
} from "./lib/types";
import { checkForUpdates } from "./lib/updater";
import {
  startWindowResize,
  type WindowResizeDirection,
} from "./lib/windowControls";
import { SettingsView } from "./views/SettingsView";
import { StatusNoticeView } from "./views/StatusNoticeView";
import { TranslateView } from "./views/TranslateView";
import { WordbookView } from "./views/WordbookView";

interface ResizeGripSpec {
  direction: WindowResizeDirection;
  className: string;
}

const RESIZE_GRIPS: readonly ResizeGripSpec[] = [
  { direction: "North", className: "top-0 left-3 right-3 h-[5px] cursor-n-resize" },
  { direction: "South", className: "bottom-0 left-3 right-3 h-[5px] cursor-s-resize" },
  { direction: "West", className: "left-0 top-3 bottom-3 w-[5px] cursor-w-resize" },
  { direction: "East", className: "right-0 top-3 bottom-3 w-[5px] cursor-e-resize" },
  { direction: "NorthWest", className: "top-0 left-0 w-3 h-3 cursor-nwse-resize" },
  { direction: "NorthEast", className: "top-0 right-0 w-3 h-3 cursor-nesw-resize" },
  { direction: "SouthWest", className: "bottom-0 left-0 w-3 h-3 cursor-nesw-resize" },
  { direction: "SouthEast", className: "bottom-0 right-0 w-3 h-3 cursor-nwse-resize" },
] as const;

export type ActiveView = "translate" | "wordbook" | "settings" | "ready" | "elevated";
export type WindowStage = "open" | "entering" | "closing";

export interface AppProps {
  initialView?: ActiveView;
  initialText?: string;
  initialDirection?: Direction;
}

interface OpenTranslateEventPayload {
  text?: string | null;
  direction?: Direction | null;
  openEmptyNotice?: boolean;
}

interface StatusWarningEventPayload {
  message?: string;
}

function applyDocumentTheme(theme: ThemeMode): void {
  if (typeof document === "undefined") {
    return;
  }
  document.documentElement.setAttribute("data-theme", theme);
}

export const App: Component<AppProps> = (props) => {
  const [view, setView] = createSignal<ActiveView>(props.initialView ?? "translate");
  const [config, setConfig] = createSignal<AppConfig>(createDefaultConfig());
  const [activeText, setActiveText] = createSignal<string>(props.initialText ?? "");
  const [incomingTextSeq, setIncomingTextSeq] = createSignal<number>(0);
  const [activeDirection, setActiveDirection] = createSignal<Direction | undefined>(
    props.initialDirection,
  );
  const [savedWordCount, setSavedWordCount] = createSignal<number>(0);
  const [pinned, setPinned] = createSignal<boolean>(false);
  const [compactMode, setCompactMode] = createSignal<boolean>(true);
  const [warningNotice, setWarningNotice] = createSignal<string | null>(null);
  const [wordbookRefreshTick, setWordbookRefreshTick] = createSignal<number>(0);
  const [focusUpdatesSeq, setFocusUpdatesSeq] = createSignal<number>(0);
  const [stage, setStage] = createSignal<WindowStage>("open");

  let stageRef: HTMLDivElement | undefined;
  let enterRafId: number | undefined;

  const cancelPendingEnterFrame = (): void => {
    if (enterRafId !== undefined && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(enterRafId);
    }
    enterRafId = undefined;
  };

  const triggerEnterMotion = (): void => {
    cancelPendingEnterFrame();
    setStage("entering");
    // Flush the entering keyframe before transitioning to open on the next animation frame.
    void stageRef?.getBoundingClientRect();
    if (typeof requestAnimationFrame === "function") {
      enterRafId = requestAnimationFrame(() => {
        enterRafId = undefined;
        setStage("open");
      });
    } else {
      setStage("open");
    }
  };

  const refreshWordCount = async (): Promise<void> => {
    try {
      const payload = await queryWordbook("", "all", 1, 0);
      setSavedWordCount(payload.totalCount);
    } catch {
      // Non-fatal: Wordbook view surfaces explicit database errors when opened.
    }
  };

  const routeToTranslate = (text?: string, direction?: Direction): void => {
    batch(() => {
      if (text !== undefined) {
        setActiveText(text);
        setIncomingTextSeq((seq) => seq + 1);
      }
      setActiveDirection(direction);
      setView("translate");
    });
  };

  const handleConfigUpdate = (nextConfig: AppConfig): void => {
    setConfig(nextConfig);
    applyDocumentTheme(nextConfig.theme);
  };

  const handlePartialConfigChange = (partial: TranslatePreferencePatch): void => {
    setConfig((prev) => ({
      ...prev,
      ...partial,
    }));
    void patchTranslatePreferences(partial)
      .then((saved) => {
        setConfig(saved);
      })
      .catch((err: unknown) => {
        const normalized = normalizeGlissError(err);
        setWarningNotice(normalized.message);
      });
  };

  const handleTechSafeToggle = (nextTechSafe: boolean): void => {
    handlePartialConfigChange({ techSafe: nextTechSafe });
  };

  const handlePinnedToggle = (nextPinned: boolean): void => {
    setPinned(nextPinned);
    void setWindowPinned(nextPinned).catch((err: unknown) => {
      const normalized = normalizeGlissError(err);
      setWarningNotice(normalized.message);
    });
  };

  const handleMinimizeToDock = (): void => {
    void minimizeToEdgeDock().catch((err: unknown) => {
      const normalized = normalizeGlissError(err);
      setWarningNotice(normalized.message);
    });
  };

  const handleSnapOcrResult = (ocrText: string): void => {
    const cleaned = ocrText.trim();
    if (cleaned.length === 0) {
      setWarningNotice("No text was detected in the selected screen region.");
      return;
    }
    setWarningNotice(null);
    routeToTranslate(cleaned, undefined);
  };

  const handleGlobalSnapOcr = async (): Promise<void> => {
    try {
      const ocrText = await triggerSnapOcr();
      handleSnapOcrResult(ocrText);
    } catch (err: unknown) {
      const normalized = normalizeGlissError(err);
      if (normalized.code !== "OCR_CANCELLED") {
        setWarningNotice(normalized.message);
      }
    }
  };

  onMount(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    applyDocumentTheme(config().theme);

    void getConfig()
      .then((loaded) => {
        if (disposed) {
          return;
        }
        setConfig(loaded);
        applyDocumentTheme(loaded.theme);
      })
      .catch((err: unknown) => {
        if (!disposed) {
          const normalized = normalizeGlissError(err);
          setWarningNotice(normalized.message);
        }
      });

    void refreshWordCount();

    const handleKeyDown = (event: KeyboardEvent): void => {
      const shortcuts = config().shortcuts;

      if (matchesShortcutEvent(event, shortcuts.snapOcr) && view() !== "elevated") {
        event.preventDefault();
        void handleGlobalSnapOcr();
        return;
      }

      if (matchesShortcutEvent(event, shortcuts.translateSelection)) {
        event.preventDefault();
        setView("translate");
        return;
      }

      if (matchesShortcutEvent(event, shortcuts.openWordbook)) {
        event.preventDefault();
        setView("wordbook");
      }
    };

    window.addEventListener("keydown", handleKeyDown);

    if (isTauriRuntime()) {
      void import("@tauri-apps/api/event")
        .then(async ({ listen }) => {
          if (disposed) {
            return;
          }

          const registrations = await Promise.all([
            listen<OpenTranslateEventPayload>("gliss://open-translate", (event) => {
              const payload = event.payload ?? {};
              const incomingText = typeof payload.text === "string" ? payload.text : "";
              if (incomingText.trim().length > 0) {
                routeToTranslate(incomingText, payload.direction ?? undefined);
                return;
              }
              if (payload.openEmptyNotice) {
                setView("ready");
                return;
              }
              setView("translate");
              requestAnimationFrame(() => {
                document.getElementById("gliss-source-input")?.focus();
              });
            }),
            listen("gliss://open-wordbook", () => {
              setView("wordbook");
              void refreshWordCount();
            }),
            listen("gliss://open-settings", () => {
              setView("settings");
            }),
            listen("gliss://check-updates", () => {
              batch(() => {
                setView("settings");
                setFocusUpdatesSeq((seq) => seq + 1);
              });
              void checkForUpdates({ silent: false });
            }),
            listen("gliss://elevated-restricted", () => {
              setView("elevated");
            }),
            listen("gliss://word-saved", () => {
              setWordbookRefreshTick((tick) => tick + 1);
              void refreshWordCount();
            }),
            listen<StatusWarningEventPayload>("gliss://status-warning", (event) => {
              const message = event.payload?.message?.trim();
              if (message && message.length > 0) {
                setWarningNotice(message);
              }
            }),
            listen("gliss://window-animate-in", () => {
              triggerEnterMotion();
              void refreshWordCount();
            }),
            listen("gliss://window-animate-out", () => {
              cancelPendingEnterFrame();
              setStage("closing");
            }),
            listen<AppConfig>("gliss://config-updated", (event) => {
              if (event.payload) {
                setConfig(event.payload);
                applyDocumentTheme(event.payload.theme);
              }
            }),
          ]);

          if (disposed) {
            for (const unlisten of registrations) {
              unlisten();
            }
          } else {
            unlisteners.push(...registrations);
          }
        })
        .catch((err: unknown) => {
          if (!disposed) {
            console.warn("Failed to subscribe to Tauri events:", err);
          }
        });

      void checkForUpdates({ silent: true });
    }

    onCleanup(() => {
      disposed = true;
      cancelPendingEnterFrame();
      window.removeEventListener("keydown", handleKeyDown);
      for (const unlisten of unlisteners) {
        unlisten();
      }
    });
  });

  return (
    <div
      data-testid="gliss-app-shell"
      data-theme={config().theme}
      data-active-view={view()}
      class="raycast-shell relative w-screen h-screen overflow-hidden flex flex-col bg-transparent p-[1px]"
    >
      <div
        ref={(el) => {
          stageRef = el;
        }}
        data-testid="window-stage"
        data-stage={stage()}
        class="rc-window-stage relative w-full h-full flex flex-col"
      >
        <For each={RESIZE_GRIPS}>
          {(grip) => (
            <div
              aria-hidden="true"
              data-testid={`resize-handle-${grip.direction}`}
              data-resize-direction={grip.direction}
              class={`absolute z-40 ${grip.className}`}
              onMouseDown={(event) => startWindowResize(grip.direction, event)}
            />
          )}
        </For>

        <Show when={warningNotice()}>
          {(message) => (
            <div
              role="status"
              aria-live="polite"
              data-testid="app-warning-banner"
              class="absolute top-2 left-3 right-3 z-50 px-3.5 py-2 rounded-[10px] border flex items-center justify-between gap-3 text-[12.5px]"
              style={{
                "background-color": "var(--error-bg)",
                "border-color": "rgba(248, 113, 113, 0.28)",
                color: "var(--error-text)",
              }}
            >
              <span class="truncate">{message()}</span>
              <button
                type="button"
                class="text-[11.5px] font-medium underline shrink-0"
                onClick={() => setWarningNotice(null)}
              >
                Dismiss
              </button>
            </div>
          )}
        </Show>

        <Switch>
          <Match when={view() === "translate"}>
            <TranslateView
              config={config()}
              initialText={activeText()}
              incomingTextSeq={incomingTextSeq()}
              initialDirection={activeDirection()}
              savedWordCount={savedWordCount()}
              pinned={pinned()}
              onPinnedChange={handlePinnedToggle}
              compactMode={compactMode()}
              onCompactModeChange={setCompactMode}
              onClearText={() => setActiveText("")}
              onOpenWordbook={() => setView("wordbook")}
              onOpenSettings={() => setView("settings")}
              onMinimizeToDock={handleMinimizeToDock}
              onWordSaved={() => void refreshWordCount()}
              onElevatedRestricted={() => setView("elevated")}
              onConfigChange={handlePartialConfigChange}
            />
          </Match>

          <Match when={view() === "wordbook"}>
            <WordbookView
              refreshTick={wordbookRefreshTick()}
              onBack={() => setView("translate")}
              onTotalCountChange={(count) => setSavedWordCount(count)}
            />
          </Match>

          <Match when={view() === "settings"}>
            <SettingsView
              config={config()}
              onConfigChange={handleConfigUpdate}
              focusUpdatesSeq={focusUpdatesSeq()}
              onBack={() => setView("translate")}
            />
          </Match>

          <Match when={view() === "ready"}>
            <StatusNoticeView
              mode="ready"
              techSafe={config().techSafe}
              onTechSafeChange={handleTechSafeToggle}
              pinned={pinned()}
              onPinnedChange={handlePinnedToggle}
              onStartTyping={(direction) => routeToTranslate("", direction)}
              onBackToTranslate={() => setView("translate")}
            />
          </Match>

          <Match when={view() === "elevated"}>
            <StatusNoticeView
              mode="elevated"
              techSafe={config().techSafe}
              onTechSafeChange={handleTechSafeToggle}
              pinned={pinned()}
              onPinnedChange={handlePinnedToggle}
              onBackToTranslate={() => setView("translate")}
              onSnapOcrResult={handleSnapOcrResult}
              onSnapOcrError={(err) => setWarningNotice(err.message)}
            />
          </Match>
        </Switch>
      </div>
    </div>
  );
};

export default App;
