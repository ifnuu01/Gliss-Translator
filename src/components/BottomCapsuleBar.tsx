import { For, Show, type Component } from "solid-js";

export interface BottomCapsuleBarProps {
  compactMode?: boolean;
  onToggleCompactMode?: () => void;
  onOpenWordbook?: () => void;
  wordbookCount?: number;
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

  const wordbookTooltip = (): string =>
    props.wordbookCount !== undefined
      ? `Wordbook (${props.wordbookCount}) · Alt+W`
      : "Wordbook · Alt+W";

  const resolvedCopyLabel = (): string => {
    if (props.copied) {
      return "Copied";
    }
    return props.copyLabel ?? "Copy";
  };

  const resolvedSaveLabel = (): string => (props.saved ? "Saved" : "Save");

  return (
    <div
      class="rc-footer-pad flex items-center justify-between gap-2 px-4 pt-3 pb-3.5 border-t shrink-0"
      style={{ "border-color": "var(--divider)" }}
    >
      <div class="flex items-center gap-1.5 shrink-0">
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
            <span class="rc-tooltip rc-tooltip-start z-20" aria-hidden="true">
              {props.backLabel ?? "Back to Translate"}
            </span>
          </button>
        </Show>

        <Show when={!props.onBack && props.onOpenWordbook}>
          <button
            type="button"
            data-testid="bottom-wordbook-btn"
            aria-label="Open Wordbook"
            class="circle-btn-wrap hit-44 hit-center hit-compact-y -ml-0.5 relative"
            onClick={() => props.onOpenWordbook?.()}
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
                stroke-linejoin="round"
              >
                <path d="M4 2.5h8a1 1 0 0 1 1 1v10l-5-3-5 3v-10a1 1 0 0 1 1-1z" />
              </svg>
            </span>
            <span class="rc-tooltip rc-tooltip-start z-20" aria-hidden="true">
              {wordbookTooltip()}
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
            <span class="rc-tooltip rc-tooltip-start z-20" aria-hidden="true">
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
                width="14"
                height="14"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
              >
                <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2Z" />
                <path d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z" />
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
            aria-label="Hide window to Edge Dock"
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
                stroke-width="1.55"
                stroke-linecap="round"
              >
                <path d="M3.25 8h9.5" />
              </svg>
            </span>
            <span class="rc-tooltip z-20" aria-hidden="true">
              Hide Window · Esc
            </span>
          </button>
        </Show>
      </div>

      <div class="raycast-bottom-capsule shrink-0">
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
                    aria-label="Copy translation"
                    class="hit-44 hit-center hit-compact-y px-2"
                    onClick={() => props.onCopy?.()}
                  >
                    <span
                      class="inline-flex items-center gap-1.5 text-[12.5px] font-medium whitespace-nowrap"
                      style={{ color: "var(--text-primary)" }}
                    >
                      <Show
                        when={props.copied}
                        fallback={
                          <svg
                            aria-hidden="true"
                            width="12"
                            height="12"
                            viewBox="0 0 16 16"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="1.55"
                            stroke-linecap="round"
                            stroke-linejoin="round"
                          >
                            <rect x="5" y="5" width="8.5" height="8.5" rx="1.5" />
                            <path d="M11 3H4a1.5 1.5 0 0 0-1.5 1.5V11" />
                          </svg>
                        }
                      >
                        <svg
                          aria-hidden="true"
                          width="12"
                          height="12"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          stroke-width="1.7"
                          stroke-linecap="round"
                          stroke-linejoin="round"
                        >
                          <path d="M3.5 8.5l3 3 6-6.5" />
                        </svg>
                      </Show>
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
                      class="hit-44 hit-center hit-compact-y px-2"
                      onClick={() => props.onSave?.()}
                    >
                      <span
                        class="inline-flex items-center gap-1.5 text-[12.5px] whitespace-nowrap"
                        style={{
                          color: props.saved ? "var(--text-primary)" : "var(--text-muted)",
                        }}
                      >
                        <Show
                          when={props.saved}
                          fallback={
                            <svg
                              aria-hidden="true"
                              width="12"
                              height="12"
                              viewBox="0 0 16 16"
                              fill="none"
                              stroke="currentColor"
                              stroke-width="1.55"
                              stroke-linejoin="round"
                            >
                              <path d="M4 2.5h8a1 1 0 0 1 1 1v10l-5-3-5 3v-10a1 1 0 0 1 1-1z" />
                            </svg>
                          }
                        >
                          <svg
                            aria-hidden="true"
                            width="12"
                            height="12"
                            viewBox="0 0 16 16"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="1.7"
                            stroke-linecap="round"
                            stroke-linejoin="round"
                          >
                            <path d="M3.5 8.5l3 3 6-6.5" />
                          </svg>
                        </Show>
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
                  class="inline-flex items-center gap-2 text-[12.5px] font-medium whitespace-nowrap"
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
              class="inline-flex items-center gap-2 text-[12.5px] font-medium whitespace-nowrap"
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
