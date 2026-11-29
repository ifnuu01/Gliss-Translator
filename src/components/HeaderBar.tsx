import { Show, type Component, type JSX } from "solid-js";
import { BrandMark } from "./BrandMark";
import { GlidingSegmented, type SegmentedOption } from "./GlidingSegmented";
import { setWindowPinned } from "../lib/ipc";
import type { Direction, ReplyTone } from "../lib/types";
import { startWindowDragFromMouseDown } from "../lib/windowControls";

const TONE_OPTIONS: readonly [SegmentedOption<ReplyTone>, SegmentedOption<ReplyTone>] = [
  { value: "casual", label: "Casual" },
  { value: "formal", label: "Formal" },
] as const;

export interface HeaderBarProps {
  direction?: Direction;
  title?: string;
  titleStyle?: JSX.CSSProperties;
  tone?: ReplyTone;
  onToneChange?: (next: ReplyTone) => void;
  showToneDrawer?: boolean;
  showToneControls?: boolean;
  techSafe: boolean;
  onTechSafeChange: (next: boolean) => void;
  pinned: boolean;
  onPinnedChange?: (next: boolean) => void;
  syncWindowPin?: boolean;
  onBrandClick?: () => void;
  brandAriaLabel?: string;
  extraControl?: JSX.Element;
}

const PushpinIcon: Component<{ pinned: boolean }> = (props) => (
  <Show
    when={props.pinned}
    fallback={
      <svg
        aria-hidden="true"
        width="14"
        height="14"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        stroke-width="1.45"
        stroke-linecap="round"
        stroke-linejoin="round"
      >
        <path d="M5.25 2.5h5.5" />
        <path d="M6.25 2.5v3.4L4.25 8v1h7.5V8l-2-2.1V2.5" />
        <path d="M8 9v4.5" />
      </svg>
    }
  >
    <svg aria-hidden="true" width="14" height="14" viewBox="0 0 16 16" fill="currentColor">
      <path d="M5 2a.75.75 0 0 0 0 1.5h.5v2.88L3.72 8.16A.75.75 0 0 0 4.25 9.5h3v4.25a.75.75 0 0 0 1.5 0V9.5h3a.75.75 0 0 0 .53-1.34L10.5 6.38V3.5h.5A.75.75 0 0 0 11 2H5Z" />
    </svg>
  </Show>
);

export const HeaderBar: Component<HeaderBarProps> = (props) => {
  const headerTitle = (): string => {
    if (props.title !== undefined) {
      return props.title;
    }
    return props.direction === "id-en" ? "Indonesian to English" : "English to Indonesian";
  };

  const shouldRenderToneDrawer = (): boolean =>
    props.showToneDrawer !== false && props.onToneChange !== undefined;

  const isToneDrawerOpen = (): boolean =>
    shouldRenderToneDrawer() && (props.showToneControls ?? props.direction === "id-en");

  const handlePinToggle = async (): Promise<void> => {
    const nextPinned = !props.pinned;
    props.onPinnedChange?.(nextPinned);
    if (props.syncWindowPin === false) {
      return;
    }
    try {
      await setWindowPinned(nextPinned);
    } catch (err: unknown) {
      props.onPinnedChange?.(!nextPinned);
      console.warn("Failed to synchronize window pin state:", err);
    }
  };

  return (
    <div
      data-testid="header-drag-region"
      data-tauri-drag-region=""
      onMouseDown={startWindowDragFromMouseDown}
      class="rc-drag-region rc-header-pad flex items-center justify-between gap-2 px-5 py-3 border-b shrink-0 select-none"
      style={{ "border-color": "var(--divider)" }}
    >
      <div class="flex items-center gap-2 min-w-0 flex-1">
        <Show
          when={props.onBrandClick}
          fallback={
            <span
              class="inline-flex items-center justify-center w-6 h-6 rounded-[6px] shrink-0"
              style={{ color: "var(--text-primary)" }}
            >
              <BrandMark size={19} />
            </span>
          }
        >
          <button
            type="button"
            aria-label={props.brandAriaLabel ?? "Minimize to Edge Dock"}
            title={props.brandAriaLabel ?? "Minimize to Edge Dock"}
            class="hit-44 hit-center hit-compact-y -ml-2"
            onClick={() => props.onBrandClick?.()}
          >
            <span
              class="inline-flex items-center justify-center w-6 h-6 rounded-[6px]"
              style={{ color: "var(--text-primary)" }}
            >
              <BrandMark size={19} />
            </span>
          </button>
        </Show>

        <span
          data-testid="header-direction-label"
          class="rc-swap-fade text-[13.5px] font-medium truncate tracking-[-0.005em]"
          style={{
            color: "var(--text-primary)",
            ...props.titleStyle,
          }}
        >
          {headerTitle()}
        </span>
      </div>

      <div class="flex items-center gap-1.5 min-w-0 shrink-0">
        <Show when={shouldRenderToneDrawer()}>
          <div
            data-testid="tone-drawer"
            class="rc-tone-drawer"
            data-open={String(isToneDrawerOpen())}
            aria-hidden={!isToneDrawerOpen()}
            title="Switch between Casual and Formal English tone (works on Google GTX and AI providers)"
          >
            <GlidingSegmented
              options={TONE_OPTIONS}
              value={props.tone ?? "casual"}
              onChange={(next) => props.onToneChange?.(next)}
              ariaLabel="English tone"
            />
          </div>
        </Show>

        {props.extraControl}

        <button
          type="button"
          role="switch"
          data-testid="header-tech-safe-btn"
          aria-checked={props.techSafe}
          title="Preserve technical coding terms without literal translation"
          class="hit-44 hit-center hit-compact-y"
          onClick={() => props.onTechSafeChange(!props.techSafe)}
        >
          <span class="rc-header-capsule">
            <span
              class="rc-anim text-[12px] font-medium leading-none whitespace-nowrap"
              style={{
                color: props.techSafe ? "var(--text-primary)" : "var(--text-muted)",
              }}
            >
              Tech-Safe
            </span>
            <span
              data-testid="header-tech-safe-track"
              class="rc-switch-track"
              data-checked={String(props.techSafe)}
              aria-hidden="true"
            >
              <span class="rc-switch-thumb" />
            </span>
          </span>
        </button>

        <button
          type="button"
          data-testid="header-pin-btn"
          aria-pressed={props.pinned}
          aria-label="Pin window"
          title="Keep window always on top"
          class="hit-44 hit-center hit-compact-y"
          onClick={() => {
            void handlePinToggle();
          }}
        >
          <span
            class="inline-flex items-center justify-center w-[28px] h-[28px] rounded-full border rc-anim"
            style={{
              "border-color": "var(--interactive-rim)",
              "background-color": props.pinned ? "var(--lang-pill-bg)" : "var(--capsule-bg)",
              color: props.pinned ? "var(--text-primary)" : "var(--text-muted)",
            }}
          >
            <PushpinIcon pinned={props.pinned} />
          </span>
        </button>
      </div>
    </div>
  );
};
