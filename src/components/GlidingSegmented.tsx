import type { JSX } from "solid-js";

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  id?: string;
}

export interface GlidingSegmentedProps<T extends string> {
  options: readonly [SegmentedOption<T>, SegmentedOption<T>];
  value: T;
  onChange: (next: T) => void;
  ariaLabel: string;
  id?: string;
  class?: string;
}

export function GlidingSegmented<T extends string>(
  props: GlidingSegmentedProps<T>,
): JSX.Element {
  let firstBtnRef: HTMLButtonElement | undefined;
  let secondBtnRef: HTMLButtonElement | undefined;

  const activeIndex = (): 0 | 1 => (props.value === props.options[1].value ? 1 : 0);

  const selectByIndex = (index: 0 | 1): void => {
    const targetOption = props.options[index];
    if (props.value !== targetOption.value) {
      props.onChange(targetOption.value);
    }
    const targetBtn = index === 0 ? firstBtnRef : secondBtnRef;
    targetBtn?.focus();
  };

  const handleKeyDown = (currentIndex: 0 | 1, event: KeyboardEvent): void => {
    if (
      event.key !== "ArrowRight" &&
      event.key !== "ArrowLeft" &&
      event.key !== "ArrowDown" &&
      event.key !== "ArrowUp"
    ) {
      return;
    }
    event.preventDefault();
    const nextIndex: 0 | 1 = currentIndex === 0 ? 1 : 0;
    selectByIndex(nextIndex);
  };

  return (
    <div
      id={props.id}
      role="radiogroup"
      aria-label={props.ariaLabel}
      data-active-index={String(activeIndex())}
      class={props.class ? `rc-segmented ${props.class}` : "rc-segmented"}
    >
      <span class="rc-seg-glider" aria-hidden="true" />
      <button
        ref={(el) => {
          firstBtnRef = el;
        }}
        type="button"
        role="radio"
        id={props.options[0].id}
        aria-checked={activeIndex() === 0}
        class="hit-44 hit-center hit-compact-y"
        onClick={() => selectByIndex(0)}
        onKeyDown={(e) => handleKeyDown(0, e)}
      >
        <span class="rc-seg-item" aria-checked={activeIndex() === 0}>
          {props.options[0].label}
        </span>
      </button>
      <button
        ref={(el) => {
          secondBtnRef = el;
        }}
        type="button"
        role="radio"
        id={props.options[1].id}
        aria-checked={activeIndex() === 1}
        class="hit-44 hit-center hit-compact-y"
        onClick={() => selectByIndex(1)}
        onKeyDown={(e) => handleKeyDown(1, e)}
      >
        <span class="rc-seg-item" aria-checked={activeIndex() === 1}>
          {props.options[1].label}
        </span>
      </button>
    </div>
  );
}
