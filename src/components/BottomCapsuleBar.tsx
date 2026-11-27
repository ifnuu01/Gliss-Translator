import { For, Show, type Component } from "solid-js";

export interface BottomCapsuleBarProps {
  compactMode?: boolean;
  onToggleCompactMode?: () => void;
  onOpenSettings?: () => void;
  onMinimizeToDock?: () => void;
  onBack?: () => void;
  backLabel?: string;
  loading?: boolean;
  onCancel?: () => void;
  onCopy?: () => void;
  copyDisabled?: boolean;
  copied?: boolean;
  copyLabel?: string;
  showSave?: boolean;
  onSave?: () => void;
  saveDisabled?: boolean;
  saved?: boolean;
  primaryActionLabel?: string;
  primaryActionKeycaps?: readonly string[];
  primaryActionDisabled?: boolean;
  onPrimaryAction?: () => void;
}

export const BottomCapsuleBar: Component<BottomCapsuleBarProps> = (props) => {
  const compactTooltip = (): string =>
    props.compactMode ? "Show Quick Actions" : "Compact Mode";

  const resolvedCopyLabel = (): string => {
    if (props.copied) {
      return "Copied";
    }
    return props.copyLabel ?? "Copy Translation";
  };

  const resolvedSaveLabel = (): string => (props.saved ? "Saved" : "Save");

  return (
    <div
      class="flex items-center justify-between px-4 py-3 border-t shrink-0"
      style={{ "border-color": "var(--divider)" }}
    >
      <div class="flex items-center gap-1.5">
        <Show when={props.onBack}>
          <button
            type="button"
            data-testid="bottom-back-btn"
            aria-label={props.backLabel ?? "Back to Translate"}
            class="circle-btn-wrap hit-44 hit-center hit-compact-y -ml-0.5 relative"
            onClick={() => props.onBack?.()}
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
            <span class="rc-tooltip z-20" aria-hidden="true">
              {props.backLabel ?? "Back to Translate"}
            </span>
          </button>
        </Show>

        <Show when={!props.onBack && props.onToggleCompactMode}>
          <button
            type="button"
            data-testid="compact-mode-btn"
            aria-pressed={Boolean(props.compactMode)}
            aria-label={compactTooltip()}
            class="circle-btn-wrap hit-44 hit-center hit-compact-y -ml-0.5 relative"
            onClick={() => props.onToggleCompactMode?.()}
          >
            <span class="raycast-circle-btn">
              <svg
                aria-hidden="true"
                width="13"
                height="13"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                stroke-width="1.55"
                stroke-linecap="round"
              >
                <path d="M3.5 6.25h9" />
                <path d="M3.5 9.75h5.5" />
              </svg>
            </span>
            <span class="rc-tooltip z-20" aria-hidden="true">
              {compactTooltip()}
            </span>
          </button>
        </Show>

        <Show when={props.onOpenSettings}>
          <button
            type="button"
            data-testid="bottom-settings-btn"
            aria-label="Open Settings"
            class="circle-btn-wrap hit-44 hit-center hit-compact-y relative"
            onClick={() => props.onOpenSettings?.()}
          >
            <span class="raycast-circle-btn">
              <svg
                aria-hidden="true"
                width="13"
                height="13"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                stroke-width="1.45"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <circle cx="8" cy="8" r="2.2" />
                <path d="M8 2.2v1.3M8 12.5v1.3M2.2 8h1.3M12.5 8h1.3M3.9 3.9l.95.95M11.15 11.15l.95.95M12.1 3.9l-.95.95M4.85 11.15l-.95.95" />
              </svg>
            </span>
            <span class="rc-tooltip z-20" aria-hidden="true">
              Settings
            </span>
          </button>
        </Show>

        <Show when={props.onMinimizeToDock}>
          <button
            type="button"
            data-testid="bottom-dock-btn"
            aria-label="Minimize to Edge Dock"
            class="circle-btn-wrap hit-44 hit-center hit-compact-y relative"
            onClick={() => props.onMinimizeToDock?.()}
          >
            <span class="raycast-circle-btn">
              <svg
                aria-hidden="true"
                width="13"
                height="13"
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <rect x="2.5" y="3" width="11" height="10" rx="2" />
                <path d="M10.5 3v10" />
              </svg>
            </span>
            <span class="rc-tooltip z-20" aria-hidden="true">
              Edge Dock
            </span>
          </button>
        </Show>
      </div>

      <div class="raycast-bottom-capsule">
        <Show
          when={props.loading}
          fallback={
            <Show
              when={props.primaryActionLabel !== undefined && props.onPrimaryAction !== undefined}
              fallback={
                <>
                  <button
                    type="button"
                    data-testid="capsule-copy-btn"
                    disabled={props.copyDisabled}
                    aria-label="Copy Translation"
                    class="hit-44 hit-center hit-compact-y px-2.5"
                    onClick={() => props.onCopy?.()}
                  >
                    <span
                      class="inline-flex items-center gap-2 text-[12.5px] font-medium"
                      style={{ color: "var(--text-primary)" }}
                    >
                      <span data-testid="capsule-copy-label">{resolvedCopyLabel()}</span>
                      <span class="raycast-keycap" aria-hidden="true">
                        ↵
                      </span>
                    </span>
                  </button>

                  <Show when={props.showSave !== false}>
                    <span
                      aria-hidden="true"
                      class="h-3.5 w-[1px]"
                      style={{ "background-color": "var(--divider)" }}
                    />
                    <button
                      type="button"
                      data-testid="capsule-save-btn"
                      disabled={props.saveDisabled}
                      aria-label="Save to Wordbook"
                      class="hit-44 hit-center hit-compact-y px-2.5"
                      onClick={() => props.onSave?.()}
                    >
                      <span
                        class="inline-flex items-center gap-1.5 text-[12.5px]"
                        style={{
                          color: props.saved ? "var(--text-primary)" : "var(--text-muted)",
                        }}
                      >
                        <span data-testid="capsule-save-label">{resolvedSaveLabel()}</span>
                        <span class="raycast-keycap" aria-hidden="true">
                          Ctrl
                        </span>
                        <span class="raycast-keycap" aria-hidden="true">
                          S
                        </span>
                      </span>
                    </button>
                  </Show>
                </>
              }
            >
              <button
                type="button"
                data-testid="capsule-primary-btn"
                disabled={props.primaryActionDisabled}
                class="hit-44 hit-center hit-compact-y px-2.5"
                onClick={() => props.onPrimaryAction?.()}
              >
                <span
                  class="inline-flex items-center gap-2 text-[12.5px] font-medium"
                  style={{ color: "var(--text-primary)" }}
                >
                  <span>{props.primaryActionLabel}</span>
                  <For each={props.primaryActionKeycaps ?? []}>
                    {(keycap) => (
                      <span class="raycast-keycap" aria-hidden="true">
                        {keycap}
                      </span>
                    )}
                  </For>
                </span>
              </button>
            </Show>
          }
        >
          <button
            type="button"
            data-testid="capsule-cancel-btn"
            aria-label="Cancel translation"
            class="hit-44 hit-center hit-compact-y px-2.5"
            onClick={() => props.onCancel?.()}
          >
            <span
              class="inline-flex items-center gap-2 text-[12.5px] font-medium"
              style={{ color: "var(--text-muted)" }}
            >
              <span>Cancel</span>
              <span class="raycast-keycap" aria-hidden="true">
                Esc
              </span>
            </span>
          </button>
        </Show>
      </div>
    </div>
  );
};
