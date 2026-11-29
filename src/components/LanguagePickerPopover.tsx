import {
  For,
  Show,
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  type Component,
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
  onSelect: (code: string) => void;
  onClose: () => void;
}

export const LanguagePickerPopover: Component<LanguagePickerPopoverProps> = (props) => {
  const [search, setSearch] = createSignal("");
  const [highlightedIdx, setHighlightedIdx] = createSignal(0);

  let popoverRef: HTMLDivElement | undefined;
  let searchInputRef: HTMLInputElement | undefined;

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
      if (typeof queueMicrotask === "function") {
        queueMicrotask(() => searchInputRef?.focus());
      } else {
        searchInputRef?.focus();
      }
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
      if (popoverRef && target instanceof Node && !popoverRef.contains(target)) {
        props.onClose();
      }
    };

    const timer = window.setTimeout(() => {
      window.addEventListener("mousedown", handlePointerDown);
    }, 0);

    onCleanup(() => {
      window.clearTimeout(timer);
      window.removeEventListener("mousedown", handlePointerDown);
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
        class={[
          "rc-lang-popover absolute bottom-10 z-40",
          props.mode === "source" ? "left-2" : "right-2",
        ].join(" ")}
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
          class="p-1.5 max-h-[196px] space-y-0.5"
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
