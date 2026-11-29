import type { ShortcutConfig } from "./types";

export interface ParsedShortcutSpec {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  win: boolean;
  key: string;
  canonical: string;
}

const IGNORED_MODIFIER_KEYS = new Set([
  "control",
  "ctrl",
  "alt",
  "shift",
  "meta",
  "os",
  "win",
  "altgraph",
  "process",
  "dead",
]);

function normalizePrimaryKeyToken(raw: string): string | null {
  const lower = raw.trim().toLowerCase();
  if (lower === "space" || lower === " ") {
    return "Space";
  }
  if (/^[a-z0-9]$/.test(lower)) {
    return lower.toUpperCase();
  }
  const fnMatch = /^f([1-9]|1[0-2])$/.exec(lower);
  if (fnMatch) {
    return `F${fnMatch[1]}`;
  }
  return null;
}

function eventPrimaryKeyToken(event: KeyboardEvent): string | null {
  const lowerKey = event.key.toLowerCase();
  if (IGNORED_MODIFIER_KEYS.has(lowerKey)) {
    return null;
  }
  if (event.code === "Space" || event.key === " ") {
    return "Space";
  }
  if (/^Key([A-Z])$/.test(event.code)) {
    return event.code.slice(3);
  }
  if (/^Digit([0-9])$/.test(event.code)) {
    return event.code.slice(5);
  }
  return normalizePrimaryKeyToken(event.key);
}

export function parseShortcutSpec(spec: string): ParsedShortcutSpec | null {
  const trimmed = spec.trim();
  if (trimmed.length === 0) {
    return null;
  }

  let ctrl = false;
  let alt = false;
  let shift = false;
  let win = false;
  let primary: string | null = null;

  for (const part of trimmed.split("+")) {
    const token = part.trim();
    if (token.length === 0) {
      return null;
    }
    const lower = token.toLowerCase();
    if (lower === "ctrl" || lower === "control") {
      ctrl = true;
    } else if (lower === "alt") {
      alt = true;
    } else if (lower === "shift") {
      shift = true;
    } else if (lower === "win" || lower === "meta" || lower === "super") {
      win = true;
    } else {
      if (primary !== null) {
        return null;
      }
      primary = normalizePrimaryKeyToken(token);
      if (primary === null) {
        return null;
      }
    }
  }

  if ((!ctrl && !alt && !shift && !win) || primary === null) {
    return null;
  }

  const parts: string[] = [];
  if (ctrl) parts.push("Ctrl");
  if (alt) parts.push("Alt");
  if (shift) parts.push("Shift");
  if (win) parts.push("Win");
  parts.push(primary);

  return {
    ctrl,
    alt,
    shift,
    win,
    key: primary,
    canonical: parts.join("+"),
  };
}

export function matchesShortcutEvent(event: KeyboardEvent, spec: string): boolean {
  const parsed = parseShortcutSpec(spec);
  if (parsed === null) {
    return false;
  }
  if (
    event.ctrlKey !== parsed.ctrl ||
    event.altKey !== parsed.alt ||
    event.shiftKey !== parsed.shift ||
    event.metaKey !== parsed.win
  ) {
    return false;
  }
  const actualKey = eventPrimaryKeyToken(event);
  return actualKey !== null && actualKey === parsed.key;
}

export function formatKeyboardEventToShortcut(event: KeyboardEvent): string | null {
  if (!event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey) {
    return null;
  }
  const key = eventPrimaryKeyToken(event);
  if (key === null) {
    return null;
  }
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push("Win");
  parts.push(key);
  return parts.join("+");
}

export function validateShortcuts(shortcuts: ShortcutConfig): string | null {
  const ts = parseShortcutSpec(shortcuts.translateSelection);
  if (ts === null) {
    return "Translate Selection shortcut must combine Ctrl/Alt/Shift/Win with A-Z, 0-9, F1-F12, or Space.";
  }
  const ow = parseShortcutSpec(shortcuts.openWordbook);
  if (ow === null) {
    return "Open Wordbook shortcut must combine Ctrl/Alt/Shift/Win with A-Z, 0-9, F1-F12, or Space.";
  }
  const ocr = parseShortcutSpec(shortcuts.snapOcr);
  if (ocr === null) {
    return "Snap OCR shortcut must combine Ctrl/Alt/Shift/Win with A-Z, 0-9, F1-F12, or Space.";
  }
  if (
    ts.canonical === ow.canonical ||
    ts.canonical === ocr.canonical ||
    ow.canonical === ocr.canonical
  ) {
    return "Global shortcuts must use distinct key combinations.";
  }
  return null;
}
