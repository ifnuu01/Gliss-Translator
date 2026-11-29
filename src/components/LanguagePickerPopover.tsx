import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type Component,
  type JSX,
} from "solid-js";
import { ScrollMaskArea } from "./ScrollMaskArea";
import {
  filterLanguages,
  getLanguageName,
  normalizeLanguageCode,
} from "../lib/languages";

export interface LanguagePickerPopoverProps {
  open: boolean;
  mode: "source" | "target";
  selectedCode: string;
  recentCodes: readonly string[];
  anchorEl?: () => HTMLElement | undefined;
  onSelect: (code: string) => void;
  onClose: () => void;
}

const POPOVER_WIDTH = 248;
const POPOVER_EDGE_PAD = 8;
const POPOVER_GAP = 6;
const POPOVER_MAX_HEIGHT = 280;
const POPOVER_MIN_HEIGHT = 150;

export const LanguagePickerPopover: Component<LanguagePickerPopoverProps> = (props) => {
  const [search, setSearch] = createSignal("");
  const [highlightedIdx, setHighlightedIdx] = createSignal(0);
  const [floatingStyle, setFloatingStyle] = createSignal<JSX.CSSProperties | undefined>(
    undefined,
  );

  let popoverRef: HTMLDivElement | undefined;
  let searchInputRef: HTMLInputElement | undefined;

  const updatePosition = (): void => {
    if (typeof window === "undefined") {
      setFloatingStyle(undefined);
      return;
    }
    const anchor = props.anchorEl?.();
    const rect = anchor?.getBoundingClientRect();
    if (!rect || (rect.width <= 0 && rect.height <= 0) || window.innerHeight <= 0) {
      setFloatingStyle(undefined);
      return;
    }

    const spaceAbove = rect.top - POPOVER_EDGE_PAD - POPOVER_GAP;
    const spaceBelow = window.innerHeight - rect.bottom - POPOVER_EDGE_PAD - POPOVER_GAP;
    const placeAbove = spaceAbove >= spaceBelow || spaceAbove >= 170;
    const availableSpace = placeAbove ? spaceAbove : spaceBelow;
    const maxH = Math.max(POPOVER_MIN_HEIGHT, Math.min(POPOVER_MAX_HEIGHT, availableSpace));
    const rawLeft = rect.left + rect.width / 2 - POPOVER_WIDTH / 2;
    const maxLeft = Math.max(POPOVER_EDGE_PAD, window.innerWidth - POPOVER_WIDTH - POPOVER_EDGE_PAD);
    const clampedLeft = Math.max(POPOVER_EDGE_PAD, Math.min(rawLeft, maxLeft));

    if (placeAbove) {
      setFloatingStyle({
        position: "fixed",
        left: `${Math.round(clampedLeft)}px`,
        bottom: `${Math.round(window.innerHeight - rect.top + POPOVER_GAP)}px`,
        "max-height": `${Math.round(maxH)}px`,
      });
    } else {
      setFloatingStyle({
        position: "fixed",
        left: `${Math.round(clampedLeft)}px`,
        top: `${Math.round(rect.bottom + POPOVER_GAP)}px`,
        "max-height": `${Math.round(maxH)}px`,
      });
    }
  };

  const options = createMemo(() =>
    filterLanguages(search(), props.mode === "source"),
  );

  const recentChips = createMemo(() => {
    const chips: string[] = [];
    for (const raw of props.recentCodes) {
      const code = normalizeLanguageCode(raw, false);
      if (code && !chips.includes(code)) {
        chips.push(code);
        if (chips.length >= 3) {
          break;
        }
      }
    }
    return chips;
  });

  createEffect(() => {
    const isOpen = props.open;
    if (isOpen) {
      setSearch("");
      const currentList = filterLanguages("", props.mode === "source");
      const currentIdx = currentList.findIndex((opt) => opt.code === props.selectedCode);
      setHighlightedIdx(currentIdx >= 0 ? currentIdx : 0);
      updatePosition();
      if (typeof queueMicrotask === "function") {
        queueMicrotask(() => {
          updatePosition();
          searchInputRef?.focus();
        });
      } else {
        searchInputRef?.focus();
      }
    } else {
      setFloatingStyle(undefined);
    }
  });

  createEffect(() => {
    const listLen = options().length;
    if (listLen === 0) {
      setHighlightedIdx(0);
    } else if (highlightedIdx() >= listLen) {
      setHighlightedIdx(listLen - 1);
    }
  });

  createEffect(() => {
    if (!props.open || typeof window === "undefined") {
      return;
    }

    const handlePointerDown = (event: MouseEvent): void => {
      const target = event.target;
      if (!(target instanceof Node)) {
        return;
      }
      if (popoverRef && popoverRef.contains(target)) {
        return;
      }
      const anchor = props.anchorEl?.();
      if (anchor && anchor.contains(target)) {
        return;
      }
      props.onClose();
    };

    const handleViewportResize = (): void => {
      updatePosition();
    };

    const timer = window.setTimeout(() => {
      window.addEventListener("mousedown", handlePointerDown);
      window.addEventListener("resize", handleViewportResize);
    }, 0);

    onCleanup(() => {
      window.clearTimeout(timer);
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("resize", handleViewportResize);
    });
  });

  const handleKeyDown = (event: KeyboardEvent): void => {
    const list = options();
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      props.onClose();
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (list.length > 0) {
        setHighlightedIdx((idx) => (idx + 1) % list.length);
      }
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      if (list.length > 0) {
        setHighlightedIdx((idx) => (idx - 1 + list.length) % list.length);
      }
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      const chosen = list[highlightedIdx()];
      if (chosen) {
        props.onSelect(chosen.code);
      }
    }
  };

  return (
    <Show when={props.open}>
      <div
        ref={(el) => {
          popoverRef = el;
        }}
        data-testid={`lang-picker-popover-${props.mode}`}
        role="dialog"
        aria-label={props.mode === "source" ? "Select source language" : "Select target language"}
        style={floatingStyle()}
        class={
          floatingStyle()
            ? "rc-lang-popover"
            : [
                "rc-lang-popover absolute bottom-10 z-60",
                props.mode === "source" ? "left-2" : "right-2",
              ].join(" ")
        }
        onKeyDown={handleKeyDown}
      >
        <div
          class="px-2.5 py-2 border-b shrink-0"
          style={{ "border-color": "var(--divider)" }}
        >
          <input
            ref={(el) => {
              searchInputRef = el;
            }}
            type="text"
            data-testid="lang-picker-search"
            aria-label="Search language"
            placeholder="Search language..."
            value={search()}
            onInput={(event) => {
              setSearch(event.currentTarget.value);
              setHighlightedIdx(0);
            }}
            class="rc-clean-input w-full bg-transparent text-[12.5px]"
            style={{ color: "var(--text-primary)" }}
          />
        </div>

        <Show when={recentChips().length > 0 && search().trim().length === 0}>
          <div
            class="px-2.5 py-1.5 flex items-center gap-1.5 flex-wrap border-b shrink-0"
            style={{ "border-color": "var(--divider)" }}
          >
            <span class="text-[10.5px] font-medium" style={{ color: "var(--text-muted)" }}>
              Recent
            </span>
            <For each={recentChips()}>
              {(code) => (
                <button
                  type="button"
                  data-testid={`lang-recent-chip-${code}`}
                  data-selected={String(props.selectedCode === code)}
                  onClick={() => props.onSelect(code)}
                  class="rc-lang-chip"
                >
                  {getLanguageName(code)}
                </button>
              )}
            </For>
          </div>
        </Show>

        <ScrollMaskArea
          role="listbox"
          ariaLabel={props.mode === "source" ? "Source languages" : "Target languages"}
          class="p-1.5 flex-1 min-h-0 space-y-0.5"
        >
          <Show
            when={options().length > 0}
            fallback={
              <div
                class="px-2.5 py-3 text-center text-xs"
                style={{ color: "var(--text-muted)" }}
              >
                No matching language
              </div>
            }
          >
            <For each={options()}>
              {(opt, index) => {
                const isSelected = () => opt.code === props.selectedCode;
                const isHighlighted = () => index() === highlightedIdx();
                return (
                  <button
                    type="button"
                    role="option"
                    aria-selected={isSelected()}
                    data-testid={`lang-option-${opt.code}`}
                    data-highlighted={String(isHighlighted())}
                    onMouseEnter={() => setHighlightedIdx(index())}
                    onClick={() => props.onSelect(opt.code)}
                    class="rc-lang-option"
                  >
                    <span class="flex items-center gap-2 min-w-0">
                      <span class="truncate font-medium">{opt.name}</span>
                      <Show when={opt.nativeName !== opt.name}>
                        <span
                          class="text-[11px] truncate"
                          style={{ color: "var(--text-muted)" }}
                        >
                          {opt.nativeName}
                        </span>
                      </Show>
                    </span>
                    <Show when={isSelected()}>
                      <span
                        class="text-[11px] font-mono shrink-0"
                        style={{ color: "var(--text-muted)" }}
                      >
                        Selected
                      </span>
                    </Show>
                  </button>
                );
              }}
            </For>
          </Show>
        </ScrollMaskArea>
      </div>
    </Show>
  );
};
