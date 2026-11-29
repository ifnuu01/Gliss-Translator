import { describe, expect, it } from "vitest";
import {
  formatKeyboardEventToShortcut,
  matchesShortcutEvent,
  parseShortcutSpec,
  validateShortcuts,
} from "../shortcuts";
import { createDefaultConfig } from "../types";

describe("shortcuts utilities", () => {
  it("parses and canonicalizes valid shortcuts and rejects bare or invalid specs", () => {
    const parsed = parseShortcutSpec(" ctrl + alt + s ");
    expect(parsed).toEqual({
      ctrl: true,
      alt: true,
      shift: false,
      win: false,
      key: "S",
      canonical: "Ctrl+Alt+S",
    });

    expect(parseShortcutSpec("Q")).toBeNull();
    expect(parseShortcutSpec("Alt+UnknownKey")).toBeNull();
    expect(parseShortcutSpec("Alt+Q+W")).toBeNull();
  });

  it("matches KeyboardEvents and formats modifier combinations cleanly", () => {
    const evt = new KeyboardEvent("keydown", {
      key: "w",
      code: "KeyW",
      ctrlKey: true,
      shiftKey: true,
    });
    expect(matchesShortcutEvent(evt, "Ctrl+Shift+W")).toBe(true);
    expect(matchesShortcutEvent(evt, "Alt+W")).toBe(false);
    expect(formatKeyboardEventToShortcut(evt)).toBe("Ctrl+Shift+W");

    const modifierOnly = new KeyboardEvent("keydown", { key: "Alt", altKey: true });
    expect(formatKeyboardEventToShortcut(modifierOnly)).toBeNull();
  });

  it("rejects duplicate shortcut bindings across slots", () => {
    const cfg = createDefaultConfig().shortcuts;
    expect(validateShortcuts(cfg)).toBeNull();

    expect(
      validateShortcuts({
        ...cfg,
        openWordbook: "alt+q",
      }),
    ).toContain("distinct");
  });
});
