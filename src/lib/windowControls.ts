import { isTauriRuntime } from "./ipc";

export type WindowResizeDirection =
  | "North"
  | "South"
  | "East"
  | "West"
  | "NorthWest"
  | "NorthEast"
  | "SouthWest"
  | "SouthEast";

const INTERACTIVE_DRAG_IGNORE_SELECTOR =
  "button, input, textarea, select, a, [role='switch'], [role='radio'], [data-no-drag]";

export function startWindowDragFromMouseDown(event: MouseEvent): void {
  if (event.button !== 0) {
    return;
  }

  if (
    event.target instanceof Element &&
    event.target.closest(INTERACTIVE_DRAG_IGNORE_SELECTOR) !== null
  ) {
    return;
  }

  if (!isTauriRuntime()) {
    return;
  }

  void import("@tauri-apps/api/window")
    .then(({ getCurrentWindow }) => getCurrentWindow().startDragging())
    .catch((err: unknown) => {
      console.warn("Failed to start native window drag:", err);
    });
}

export function startWindowResize(
  direction: WindowResizeDirection,
  event?: MouseEvent,
): void {
  if (event !== undefined) {
    if (event.button !== 0) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  }

  if (!isTauriRuntime()) {
    return;
  }

  void import("@tauri-apps/api/window")
    .then(({ getCurrentWindow }) => getCurrentWindow().startResizeDragging(direction))
    .catch((err: unknown) => {
      console.warn("Failed to start native window resize:", err);
    });
}
