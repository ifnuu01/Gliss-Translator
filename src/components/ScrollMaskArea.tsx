import { onCleanup, onMount, type Component, type JSX } from "solid-js";

export interface ScrollMaskAreaProps {
  id?: string;
  class?: string;
  role?: JSX.AriaAttributes["role"] | "region";
  tabIndex?: number;
  ariaLabel?: string;
  ref?: (el: HTMLDivElement) => void;
  onScroll?: (event: Event) => void;
  onKeyDown?: (event: KeyboardEvent) => void;
  children: JSX.Element;
}

function supportsScrollTimeline(): boolean {
  return (
    typeof CSS !== "undefined" &&
    typeof CSS.supports === "function" &&
    CSS.supports("animation-timeline", "scroll()")
  );
}

export function syncScrollFadeClasses(el: HTMLElement): void {
  const canScrollUp = el.scrollTop > 2;
  const canScrollDown = el.scrollHeight - el.clientHeight - el.scrollTop > 2;
  el.classList.toggle("more-start", canScrollUp);
  el.classList.toggle("more-end", canScrollDown);
}

export const ScrollMaskArea: Component<ScrollMaskAreaProps> = (props) => {
  let containerRef: HTMLDivElement | undefined;

  const updateClasses = (): void => {
    if (!containerRef || supportsScrollTimeline()) {
      return;
    }
    syncScrollFadeClasses(containerRef);
  };

  onMount(() => {
    if (!containerRef || supportsScrollTimeline()) {
      return;
    }
    const el = containerRef;
    syncScrollFadeClasses(el);

    const resizeObserver =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            syncScrollFadeClasses(el);
          })
        : null;
    resizeObserver?.observe(el);

    const mutationObserver =
      typeof MutationObserver !== "undefined"
        ? new MutationObserver(() => {
            syncScrollFadeClasses(el);
          })
        : null;
    mutationObserver?.observe(el, {
      childList: true,
      subtree: true,
      characterData: true,
    });

    onCleanup(() => {
      resizeObserver?.disconnect();
      mutationObserver?.disconnect();
    });
  });

  const handleRef = (el: HTMLDivElement): void => {
    containerRef = el;
    props.ref?.(el);
  };

  return (
    <div
      ref={handleRef}
      id={props.id}
      role={props.role}
      tabindex={props.tabIndex}
      aria-label={props.ariaLabel}
      class={props.class ? `rc-scroll-area ${props.class}` : "rc-scroll-area"}
      onScroll={(event) => {
        updateClasses();
        props.onScroll?.(event);
      }}
      onKeyDown={(event) => props.onKeyDown?.(event)}
    >
      {props.children}
    </div>
  );
};
