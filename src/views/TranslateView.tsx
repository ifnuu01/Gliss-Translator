import {
  For,
  Show,
  createEffect,
  createSignal,
  onCleanup,
  onMount,
  type Component,
  type JSX,
} from "solid-js";
import { BottomCapsuleBar } from "../components/BottomCapsuleBar";
import { HeaderBar } from "../components/HeaderBar";
import { LanguagePickerPopover } from "../components/LanguagePickerPopover";
import { ScrollMaskArea } from "../components/ScrollMaskArea";
import {
  cancelTranslation,
  copyCleanText,
  inspectWord,
  minimizeToEdgeDock,
  normalizeGlissError,
  saveWord,
  translateText,
} from "../lib/ipc";
import {
  DEFAULT_RECENT_LANGUAGES,
  formatHeaderLanguageTitle,
  getLanguageName,
  getTtsLangTag,
  normalizeLanguageCode,
  pushRecentLanguage,
} from "../lib/languages";
import { matchesShortcutEvent } from "../lib/shortcuts";
import type {
  AppConfig,
  Direction,
  InspectWordResponse,
  LexiconInfo,
  ReplyTone,
  TranslatePreferencePatch,
} from "../lib/types";

const DEBOUNCE_MS = 300;
const SWAP_CROSSFADE_MS = 135;
const FEEDBACK_FLASH_MS = 1000;
const MAX_SAVE_TERM_CHARS = 240;

const INDONESIAN_MARKERS: ReadonlySet<string> = new Set([
  "yang",
  "dan",
  "di",
  "ke",
  "dari",
  "ini",
  "itu",
  "untuk",
  "dengan",
  "tidak",
  "bisa",
  "sudah",
  "belum",
  "saya",
  "aku",
  "kamu",
  "anda",
  "kita",
  "kami",
  "mereka",
  "mas",
  "mbak",
  "pak",
  "bu",
  "ya",
  "dong",
  "sih",
  "aja",
  "banget",
  "akan",
  "sedang",
  "telah",
  "pada",
  "juga",
  "atau",
  "karena",
  "kalau",
  "jika",
  "tetapi",
  "tapi",
  "hanya",
  "lebih",
  "sangat",
  "lagi",
  "baru",
  "semua",
  "setiap",
  "harus",
  "mau",
  "ingin",
  "perlu",
  "tolong",
  "terima",
  "kasih",
  "mohon",
  "maaf",
  "selamat",
  "perbaiki",
  "masalah",
  "isu",
  "hari",
  "besok",
  "kemarin",
  "sekarang",
  "nanti",
  "gimana",
  "kenapa",
  "apa",
  "siapa",
  "dimana",
  "kapan",
  "bagaimana",
  "ada",
  "bukan",
  "jangan",
  "boleh",
  "pernah",
  "masih",
  "sampai",
  "seperti",
  "oleh",
  "tentang",
  "antara",
  "dalam",
  "sebelum",
  "sesudah",
  "setelah",
  "supaya",
  "agar",
  "meski",
  "meskipun",
  "walaupun",
  "namun",
  "sehingga",
  "ketika",
  "saat",
  "buat",
  "bikin",
  "kirim",
  "balas",
  "lihat",
  "tanya",
  "jawab",
  "bantu",
  "punya",
  "pakai",
  "jadi",
  "sama",
  "lain",
  "dulu",
  "terus",
  "mungkin",
  "pasti",
  "baik",
  "bagus",
  "cepat",
  "selesai",
  "mulai",
  "tunggu",
  "coba",
  "simpan",
  "buka",
  "tutup",
  "pastikan",
  "periksa",
  "gagal",
  "berhasil",
  "aman",
  "jelas",
  "tetap",
  "selalu",
  "segera",
  "butuh",
]);

const ENGLISH_MARKERS: ReadonlySet<string> = new Set([
  "the",
  "and",
  "is",
  "are",
  "was",
  "were",
  "be",
  "been",
  "being",
  "have",
  "has",
  "had",
  "do",
  "does",
  "did",
  "will",
  "would",
  "shall",
  "should",
  "can",
  "could",
  "may",
  "might",
  "must",
  "to",
  "of",
  "in",
  "for",
  "on",
  "with",
  "at",
  "by",
  "from",
  "about",
  "as",
  "into",
  "through",
  "during",
  "before",
  "after",
  "between",
  "under",
  "again",
  "then",
  "once",
  "here",
  "there",
  "when",
  "where",
  "why",
  "how",
  "all",
  "any",
  "both",
  "each",
  "few",
  "more",
  "most",
  "other",
  "some",
  "such",
  "no",
  "not",
  "only",
  "own",
  "same",
  "so",
  "than",
  "too",
  "very",
  "just",
  "but",
  "if",
  "or",
  "because",
  "until",
  "while",
  "that",
  "this",
  "these",
  "those",
  "what",
  "which",
  "who",
  "your",
  "our",
  "their",
  "his",
  "her",
  "its",
  "my",
  "we",
  "they",
  "you",
  "she",
  "he",
  "it",
  "please",
  "thanks",
  "thank",
  "hello",
  "sorry",
  "ensure",
  "every",
  "remains",
  "never",
  "always",
  "without",
  "within",
  "whether",
  "however",
  "therefore",
  "although",
  "since",
  "unless",
  "none",
  "existing",
  "remain",
  "fully",
  "changes",
  "breaking",
  "support",
  "supports",
  "default",
  "enable",
  "enabled",
  "disable",
  "disabled",
  "update",
  "updated",
  "remove",
  "removed",
  "return",
  "returns",
  "compatible",
  "backwards",
  "backward",
  "layout",
  "schema",
  "contracts",
]);

function stripTechTokensForDetection(text: string): string {
  return text
    .replace(/`[^`\n]+`/g, " ")
    .replace(/\b(?:https?|wss?|ftp|file):\/\/\S+/gi, " ")
    .replace(/(^|\s)(?:--[a-z0-9_-]+(?:=\S+)?|-[a-z]{1,6}(?=\s|$))/gi, " ")
    .replace(/(^|\s)[A-Za-z0-9_.-]*[\\/][A-Za-z0-9_.\-\\/]+/g, " ")
    .replace(/\b[A-Za-z]+::[A-Za-z0-9_:]+\b/g, " ")
    .replace(/\b[a-z0-9]+(?:_[a-z0-9]+)+\b/gi, " ")
    .replace(/\b[a-z]+[A-Z][A-Za-z0-9]*\b/g, " ");
}

export function detectDirectionFromText(text: string): Direction | null {
  const words = stripTechTokensForDetection(text)
    .toLowerCase()
    .split(/[^a-z]+/)
    .filter((token) => token.length >= 2);

  if (words.length < 2) {
    return null;
  }

  let idScore = 0;
  let enScore = 0;

  for (const word of words) {
    if (INDONESIAN_MARKERS.has(word)) {
      idScore += 2;
    } else if (word.length >= 6 && /(nya|kan|lah|kah)$/.test(word)) {
      idScore += 1;
    }

    if (ENGLISH_MARKERS.has(word)) {
      enScore += 2;
    }
  }

  if (idScore > enScore && idScore > 0) {
    return "id-en";
  }
  if (enScore > idScore && enScore > 0) {
    return "en-id";
  }
  return null;
}

function truncateCodepoints(input: string, maxChars: number): string {
  const chars = Array.from(input);
  if (chars.length <= maxChars) {
    return input;
  }
  return chars.slice(0, maxChars).join("");
}

function extractWordFromTargetEvent(
  container: HTMLElement | undefined,
  event: MouseEvent,
): string {
  const sel = typeof window !== "undefined" ? window.getSelection() : null;
  if (sel && sel.rangeCount > 0 && container) {
    const selectedText = sel.toString().trim();
    const anchor = sel.anchorNode;
    if (
      selectedText.length > 0 &&
      !/\s/.test(selectedText) &&
      anchor !== null &&
      container.contains(anchor)
    ) {
      return selectedText.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
    }
  }

  if (
    typeof document !== "undefined" &&
    typeof document.caretRangeFromPoint === "function" &&
    container
  ) {
    const range = document.caretRangeFromPoint(event.clientX, event.clientY);
    const node = range?.startContainer;
    if (node && node.nodeType === Node.TEXT_NODE && container.contains(node)) {
      const content = node.textContent ?? "";
      let start = Math.max(0, Math.min(range.startOffset, content.length));
      let end = start;
      const isWordChar = (ch: string): boolean => /[\p{L}\p{N}'-]/u.test(ch);
      while (start > 0 && isWordChar(content[start - 1] ?? "")) {
        start -= 1;
      }
      while (end < content.length && isWordChar(content[end] ?? "")) {
        end += 1;
      }
      return content
        .slice(start, end)
        .replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
    }
  }
  return "";
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function isInteractiveElement(node: EventTarget | null): boolean {
  if (!(node instanceof Element)) {
    return false;
  }
  return (
    node.closest(
      'button, select, a[href], [role="button"], [role="radio"], [role="switch"], [role="tab"]',
    ) !== null
  );
}

function isInteractiveElementFocused(target: EventTarget | null): boolean {
  const active = typeof document !== "undefined" ? document.activeElement : null;
  return isInteractiveElement(active) || isInteractiveElement(target);
}

export interface TranslateViewProps {
  config?: AppConfig;
  initialText?: string;
  incomingTextSeq?: number;
  initialDirection?: Direction;
  savedWordCount?: number;
  pinned?: boolean;
  onPinnedChange?: (next: boolean) => void;
  compactMode?: boolean;
  onCompactModeChange?: (next: boolean) => void;
  onClearText?: () => void;
  onOpenWordbook?: () => void;
  onOpenSettings?: () => void;
  onMinimizeToDock?: () => void;
  onWordSaved?: () => void;
  onElevatedRestricted?: () => void;
  onConfigChange?: (partial: TranslatePreferencePatch) => void;
}

export const TranslateView: Component<TranslateViewProps> = (props) => {
  const initialDirectionValue: Direction =
    props.initialDirection ?? props.config?.defaultDirection ?? "en-id";
  const [direction, setDirection] = createSignal<Direction>(initialDirectionValue);
  const [sourceLang, setSourceLang] = createSignal<string>(
    props.initialDirection !== undefined
      ? props.initialDirection === "id-en"
        ? "id"
        : "en"
      : normalizeLanguageCode(props.config?.sourceLang, true) ?? "auto",
  );
  const [targetLang, setTargetLang] = createSignal<string>(
    props.initialDirection !== undefined
      ? props.initialDirection === "id-en"
        ? "en"
        : "id"
      : normalizeLanguageCode(props.config?.targetLang, false) ??
          (initialDirectionValue === "id-en" ? "en" : "id"),
  );
  const [secondaryTargetLang, setSecondaryTargetLang] = createSignal<string>(
    normalizeLanguageCode(props.config?.secondaryTargetLang, false) ?? "en",
  );
  const [recentLanguages, setRecentLanguages] = createSignal<string[]>(
    props.config?.recentLanguages && props.config.recentLanguages.length > 0
      ? [...props.config.recentLanguages]
      : [...DEFAULT_RECENT_LANGUAGES],
  );
  const [detectedSourceLang, setDetectedSourceLang] = createSignal<string | undefined>(
    undefined,
  );
  const [effectiveTargetLang, setEffectiveTargetLang] = createSignal<string | undefined>(
    undefined,
  );
  const [openPicker, setOpenPicker] = createSignal<"source" | "target" | null>(null);
  const [directionLockedByUser, setDirectionLockedByUser] = createSignal<boolean>(false);
  const [techSafe, setTechSafe] = createSignal<boolean>(props.config?.techSafe ?? true);
  const [tone, setTone] = createSignal<ReplyTone>(props.config?.defaultTone ?? "casual");
  const [localPinned, setLocalPinned] = createSignal<boolean>(props.pinned ?? false);

  const isPinned = (): boolean => props.pinned ?? localPinned();

  const handlePinnedChange = (next: boolean): void => {
    setLocalPinned(next);
    props.onPinnedChange?.(next);
  };

  const [sourceText, setSourceText] = createSignal<string>(props.initialText ?? "");
  const [translatedText, setTranslatedText] = createSignal<string>("");
  const [lastPhonetic, setLastPhonetic] = createSignal<string | undefined>(undefined);
  const [lastPos, setLastPos] = createSignal<string | undefined>(undefined);
  const [lastLexicon, setLastLexicon] = createSignal<LexiconInfo | undefined>(undefined);
  const [providerUsed, setProviderUsed] = createSignal<string | undefined>(undefined);
  const [usedFallback, setUsedFallback] = createSignal<boolean>(false);

  const providerBadgeLabel = (): string | null => {
    if (usedFallback()) {
      return "GTX (fallback)";
    }
    const used = providerUsed()?.trim();
    return used && used.length > 0 ? used : null;
  };
  const [inspectState, setInspectState] = createSignal<{
    word: string;
    loading: boolean;
    result?: InspectWordResponse;
    error?: string;
    saved?: boolean;
  } | null>(null);

  const [isLoading, setIsLoading] = createSignal<boolean>(false);
  const [activeReqId, setActiveReqId] = createSignal<number | null>(null);
  const [errorMessage, setErrorMessage] = createSignal<string | null>(null);

  const [swapAngle, setSwapAngle] = createSignal<number>(0);
  const [swapPhase, setSwapPhase] = createSignal<"idle" | "out" | "in">("idle");
  const [copiedFeedback, setCopiedFeedback] = createSignal<boolean>(false);
  const [copiedSourceFeedback, setCopiedSourceFeedback] = createSignal<boolean>(false);
  const [savedFeedback, setSavedFeedback] = createSignal<boolean>(false);
  const [liveStatus, setLiveStatus] = createSignal<string>("");
  const [localSavedDelta, setLocalSavedDelta] = createSignal<number>(0);

  let textareaRef: HTMLTextAreaElement | undefined;
  let srcPillBtnRef: HTMLButtonElement | undefined;
  let tgtPillBtnRef: HTMLButtonElement | undefined;
  let currentReqId = 0;
  let inspectReqSeq = 0;
  let debounceTimer: ReturnType<typeof setTimeout> | undefined;
  let swapTimer: ReturnType<typeof setTimeout> | undefined;
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  let copySourceTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  let lastSyncedSeq = props.incomingTextSeq ?? 0;
  let lastSyncedInitialText = props.initialText;
  let lastSyncedInitialDirection = props.initialDirection;

  const resolvedEffectiveTarget = (): string =>
    normalizeLanguageCode(effectiveTargetLang(), false) ?? targetLang();

  const resolvedSourceForSave = (): string => {
    const src = sourceLang();
    if (src !== "auto") {
      return src;
    }
    const det = detectedSourceLang();
    if (det && det !== "auto") {
      return det;
    }
    return direction() === "id-en" ? "id" : "en";
  };

  const srcLangLabel = (): string => {
    const src = sourceLang();
    if (src === "auto") {
      const det = detectedSourceLang();
      if (det && det !== "auto") {
        return `${getLanguageName(det)} (Auto)`;
      }
      return "Auto Detect";
    }
    return getLanguageName(src);
  };

  const tgtLangLabel = (): string => getLanguageName(resolvedEffectiveTarget());

  const headerDirectionTitle = (): string => {
    if (isLoading()) {
      return "Translating...";
    }
    return formatHeaderLanguageTitle({
      sourceLang: sourceLang(),
      targetLang: targetLang(),
      detectedSourceLang: detectedSourceLang(),
      effectiveTargetLang: effectiveTargetLang(),
      fallbackDirection: direction(),
    });
  };

  const announce = (message: string): void => {
    if (statusTimer !== undefined) {
      clearTimeout(statusTimer);
    }
    setLiveStatus(message);
    statusTimer = setTimeout(() => {
      setLiveStatus("");
    }, 1800);
  };

  const syncTextareaHeight = (): void => {
    if (!textareaRef) {
      return;
    }
    const supportsFieldSizing =
      typeof CSS !== "undefined" &&
      typeof CSS.supports === "function" &&
      CSS.supports("field-sizing", "content");
    if (!supportsFieldSizing) {
      textareaRef.style.height = "auto";
      textareaRef.style.height = `${Math.max(98, textareaRef.scrollHeight)}px`;
    }
  };

  const clearDebounce = (): void => {
    if (debounceTimer !== undefined) {
      clearTimeout(debounceTimer);
      debounceTimer = undefined;
    }
  };

  const executeTranslation = async (
    rawText: string,
    overrides?: {
      direction?: Direction;
      sourceLang?: string;
      targetLang?: string;
      techSafe?: boolean;
      tone?: ReplyTone;
    },
  ): Promise<void> => {
    const trimmed = rawText.trim();
    if (trimmed.length === 0) {
      currentReqId += 1;
      setIsLoading(false);
      setActiveReqId(null);
      setTranslatedText("");
      setLastPhonetic(undefined);
      setLastPos(undefined);
      setLastLexicon(undefined);
      setProviderUsed(undefined);
      setUsedFallback(false);
      setDetectedSourceLang(undefined);
      setEffectiveTargetLang(undefined);
      setErrorMessage(null);
      return;
    }

    currentReqId += 1;
    const reqId = currentReqId;
    const reqDirection = overrides?.direction ?? direction();
    const reqSourceLang = overrides?.sourceLang ?? sourceLang();
    const reqTargetLang = overrides?.targetLang ?? targetLang();
    const reqTechSafe = overrides?.techSafe ?? techSafe();
    const reqTone = overrides?.tone ?? tone();

    setActiveReqId(reqId);
    setIsLoading(true);
    setErrorMessage(null);

    try {
      const response = await translateText({
        reqId,
        text: trimmed,
        direction: reqDirection,
        sourceLang: reqSourceLang,
        targetLang: reqTargetLang,
        techSafe: reqTechSafe,
        tone: reqTone,
        directionLocked: directionLockedByUser(),
      });

      if (reqId !== currentReqId || response.reqId !== currentReqId) {
        return;
      }

      setIsLoading(false);
      setActiveReqId(null);
      setTranslatedText(response.translatedText);
      setLastPhonetic(response.phonetic);
      setLastPos(response.partOfSpeech);
      setLastLexicon(response.lexicon);
      setProviderUsed(response.providerUsed?.trim() || undefined);
      setUsedFallback(Boolean(response.usedFallback));

      const detSrc = normalizeLanguageCode(response.detectedSourceLang, false);
      if (detSrc) {
        setDetectedSourceLang(detSrc);
      } else if (response.detectedDirection === "id-en") {
        setDetectedSourceLang("id");
      } else if (response.detectedDirection === "en-id") {
        setDetectedSourceLang("en");
      } else if (reqSourceLang !== "auto") {
        setDetectedSourceLang(reqSourceLang);
      }

      const effTgt = normalizeLanguageCode(response.effectiveTargetLang, false);
      if (effTgt) {
        setEffectiveTargetLang(effTgt);
      } else if (response.detectedDirection === "id-en") {
        setEffectiveTargetLang("en");
      } else if (response.detectedDirection === "en-id") {
        setEffectiveTargetLang("id");
      } else {
        setEffectiveTargetLang(reqTargetLang);
      }

      if (
        response.detectedDirection !== undefined &&
        !directionLockedByUser() &&
        response.detectedDirection !== direction()
      ) {
        setDirection(response.detectedDirection);
      }
    } catch (err: unknown) {
      if (reqId !== currentReqId) {
        return;
      }
      setIsLoading(false);
      setActiveReqId(null);
      const normalized = normalizeGlissError(err);
      if (normalized.code === "CANCELLED") {
        return;
      }
      if (normalized.code === "ELEVATED_WINDOW_RESTRICTED") {
        props.onElevatedRestricted?.();
      }
      setLastLexicon(undefined);
      setProviderUsed(undefined);
      setUsedFallback(false);
      setErrorMessage(normalized.message);
    }
  };

  const handleCancelTranslation = (): void => {
    clearDebounce();
    const reqToCancel = activeReqId();
    currentReqId += 1;
    setIsLoading(false);
    setActiveReqId(null);
    if (reqToCancel !== null) {
      void cancelTranslation(reqToCancel).catch((err: unknown) => {
        console.warn("Cancel translation IPC returned an error:", err);
      });
    }
    announce("Translation cancelled");
  };

  const handleClearText = (): void => {
    clearDebounce();
    const pendingId = activeReqId();
    currentReqId += 1;
    setIsLoading(false);
    setActiveReqId(null);
    setSourceText("");
    setTranslatedText("");
    setLastPhonetic(undefined);
    setLastPos(undefined);
    setLastLexicon(undefined);
    setProviderUsed(undefined);
    setUsedFallback(false);
    inspectReqSeq += 1;
    setInspectState(null);
    setDetectedSourceLang(undefined);
    setEffectiveTargetLang(undefined);
    setErrorMessage(null);
    setDirectionLockedByUser(false);
    props.onClearText?.();
    if (pendingId !== null) {
      void cancelTranslation(pendingId).catch((err: unknown) => {
        console.warn("Cancel translation on clear returned an error:", err);
      });
    }
    syncTextareaHeight();
    textareaRef?.focus();
    announce("Cleared");
  };

  const applyDetectedDirectionIfAuto = (text: string): {
    nextDir: Direction;
    nextSource: string;
    nextTarget: string;
  } => {
    const curSrc = sourceLang();
    const curTgt = targetLang();
    let nextDir = direction();
    if (
      !directionLockedByUser() &&
      (curSrc === "auto" || curSrc === "en" || curSrc === "id") &&
      (curTgt === "en" || curTgt === "id")
    ) {
      const detected = detectDirectionFromText(text);
      if (detected !== null) {
        nextDir = detected;
        if (detected !== direction()) {
          setDirection(detected);
        }
        if (curSrc === "auto") {
          const detCode = detected === "id-en" ? "id" : "en";
          const sec = secondaryTargetLang() === curTgt ? "en" : secondaryTargetLang();
          const autoTarget = detected === "id-en" && curTgt === "id" ? sec : detected === "id-en" ? "en" : "id";
          setDetectedSourceLang(detCode);
          setEffectiveTargetLang(autoTarget);
          return { nextDir, nextSource: curSrc, nextTarget: autoTarget };
        }
        const autoSrc = detected === "id-en" ? "id" : "en";
        const autoTgt = detected === "id-en" ? "en" : "id";
        setSourceLang(autoSrc);
        setTargetLang(autoTgt);
        return { nextDir, nextSource: autoSrc, nextTarget: autoTgt };
      }
    }
    return { nextDir, nextSource: curSrc, nextTarget: curTgt };
  };

  const handleSourceInput = (nextValue: string): void => {
    setSourceText(nextValue);
    syncTextareaHeight();
    clearDebounce();

    const trimmed = nextValue.trim();
    if (trimmed.length === 0) {
      const pendingId = activeReqId();
      currentReqId += 1;
      setIsLoading(false);
      setActiveReqId(null);
      setTranslatedText("");
      setLastPhonetic(undefined);
      setLastPos(undefined);
      setLastLexicon(undefined);
      setProviderUsed(undefined);
      setUsedFallback(false);
      inspectReqSeq += 1;
      setInspectState(null);
      setDetectedSourceLang(undefined);
      setEffectiveTargetLang(undefined);
      setErrorMessage(null);
      props.onClearText?.();
      if (pendingId !== null) {
        void cancelTranslation(pendingId).catch((err: unknown) => {
          console.warn("Cancel translation on clear returned an error:", err);
        });
      }
      return;
    }

    const { nextDir, nextSource, nextTarget } = applyDetectedDirectionIfAuto(nextValue);

    debounceTimer = setTimeout(() => {
      debounceTimer = undefined;
      void executeTranslation(nextValue, {
        direction: nextDir,
        sourceLang: nextSource,
        targetLang: nextTarget,
      });
    }, DEBOUNCE_MS);
  };

  const deriveDirectionPair = (src: string, tgt: string, fallback: Direction): Direction => {
    if (src === "id" && tgt === "en") {
      return "id-en";
    }
    if (src === "en" && tgt === "id") {
      return "en-id";
    }
    return fallback;
  };

  const handleSelectSourceLang = (code: string): void => {
    const normalized = normalizeLanguageCode(code, true) ?? "auto";
    const prevSource =
      sourceLang() === "auto"
        ? detectedSourceLang() ?? (direction() === "id-en" ? "id" : "en")
        : sourceLang();
    let nextTarget = targetLang();
    if (normalized !== "auto" && normalized === nextTarget) {
      nextTarget =
        prevSource !== normalized
          ? prevSource
          : normalized === "en"
            ? "id"
            : secondaryTargetLang() !== normalized
              ? secondaryTargetLang()
              : "en";
    }
    const nextRecent =
      normalized !== "auto"
        ? pushRecentLanguage(recentLanguages(), normalized)
        : recentLanguages();
    const nextDir = deriveDirectionPair(normalized, nextTarget, direction());

    setSourceLang(normalized);
    setTargetLang(nextTarget);
    setDetectedSourceLang(undefined);
    setEffectiveTargetLang(undefined);
    setRecentLanguages(nextRecent);
    setDirection(nextDir);
    setDirectionLockedByUser(normalized !== "auto");
    setOpenPicker(null);

    props.onConfigChange?.({
      sourceLang: normalized,
      targetLang: nextTarget,
      defaultDirection: nextDir,
      recentLanguages: nextRecent,
    });
    announce(`Source language ${getLanguageName(normalized)}`);

    if (sourceText().trim().length > 0) {
      clearDebounce();
      void executeTranslation(sourceText(), {
        direction: nextDir,
        sourceLang: normalized,
        targetLang: nextTarget,
      });
    }
  };

  const handleSelectTargetLang = (code: string): void => {
    const normalized = normalizeLanguageCode(code, false) ?? "id";
    const prevTarget = resolvedEffectiveTarget();
    let nextSource = sourceLang();
    if (nextSource !== "auto" && nextSource === normalized) {
      nextSource =
        prevTarget !== normalized
          ? prevTarget
          : normalized === "en"
            ? "id"
            : "en";
    }
    const nextRecent = pushRecentLanguage(recentLanguages(), normalized);
    const nextDir = deriveDirectionPair(nextSource, normalized, direction());

    setSourceLang(nextSource);
    setTargetLang(normalized);
    setEffectiveTargetLang(undefined);
    setRecentLanguages(nextRecent);
    setDirection(nextDir);
    if (nextSource !== "auto") {
      setDirectionLockedByUser(true);
    }
    setOpenPicker(null);

    props.onConfigChange?.({
      sourceLang: nextSource,
      targetLang: normalized,
      defaultDirection: nextDir,
      recentLanguages: nextRecent,
    });
    announce(`Target language ${getLanguageName(normalized)}`);

    if (sourceText().trim().length > 0) {
      clearDebounce();
      void executeTranslation(sourceText(), {
        direction: nextDir,
        sourceLang: nextSource,
        targetLang: normalized,
      });
    }
  };

  const handleSwapDirection = (): void => {
    if (swapPhase() === "out") {
      return;
    }
    clearDebounce();
    setOpenPicker(null);

    const concreteCurrentSrc =
      sourceLang() === "auto"
        ? detectedSourceLang() ?? (direction() === "id-en" ? "id" : secondaryTargetLang())
        : sourceLang();
    const concreteCurrentTgt = resolvedEffectiveTarget();
    const nextSrc = concreteCurrentTgt;
    const nextTgt = concreteCurrentSrc === nextSrc ? (nextSrc === "en" ? "id" : "en") : concreteCurrentSrc;
    const nextDir: Direction =
      nextSrc === "id" && nextTgt === "en"
        ? "id-en"
        : nextSrc === "en" && nextTgt === "id"
          ? "en-id"
          : direction() === "en-id"
            ? "id-en"
            : "en-id";

    setDirectionLockedByUser(true);
    setSwapAngle((angle) => angle + 180);

    const commitSwap = (): void => {
      const prevSource = sourceText();
      const prevTranslated = translatedText();
      const shouldSwapContent = prevTranslated.trim().length > 0 && !isLoading();

      setSourceLang(nextSrc);
      setTargetLang(nextTgt);
      setDetectedSourceLang(undefined);
      setEffectiveTargetLang(undefined);
      setDirection(nextDir);
      props.onConfigChange?.({
        defaultDirection: nextDir,
        sourceLang: nextSrc,
        targetLang: nextTgt,
      });
      announce(`${getLanguageName(nextSrc)} to ${getLanguageName(nextTgt)}`);

      if (shouldSwapContent) {
        setSourceText(prevTranslated);
        setTranslatedText(prevSource);
        syncTextareaHeight();
        void executeTranslation(prevTranslated, {
          direction: nextDir,
          sourceLang: nextSrc,
          targetLang: nextTgt,
        });
      } else if (prevSource.trim().length > 0) {
        void executeTranslation(prevSource, {
          direction: nextDir,
          sourceLang: nextSrc,
          targetLang: nextTgt,
        });
      }
    };

    if (prefersReducedMotion()) {
      commitSwap();
      return;
    }

    setSwapPhase("out");
    swapTimer = setTimeout(() => {
      swapTimer = undefined;
      commitSwap();
      setSwapPhase("in");
      if (typeof requestAnimationFrame === "function") {
        requestAnimationFrame(() => {
          setSwapPhase("idle");
        });
      } else {
        setSwapPhase("idle");
      }
    }, SWAP_CROSSFADE_MS);
  };

  const handleTechSafeChange = (next: boolean): void => {
    setTechSafe(next);
    props.onConfigChange?.({ techSafe: next });
    clearDebounce();
    if (sourceText().trim().length > 0) {
      void executeTranslation(sourceText(), { techSafe: next });
    }
  };

  const handleToneChange = (next: ReplyTone): void => {
    if (tone() === next) {
      return;
    }
    setTone(next);
    props.onConfigChange?.({ defaultTone: next });
    clearDebounce();
    if (sourceText().trim().length > 0) {
      void executeTranslation(sourceText(), { tone: next });
    }
  };

  const handleCopySource = async (): Promise<void> => {
    const textToCopy = sourceText().trim();
    if (textToCopy.length === 0) {
      return;
    }
    try {
      await copyCleanText(textToCopy);
      setCopiedSourceFeedback(true);
      announce("Source text copied to clipboard");
      if (copySourceTimer !== undefined) {
        clearTimeout(copySourceTimer);
      }
      copySourceTimer = setTimeout(() => {
        copySourceTimer = undefined;
        setCopiedSourceFeedback(false);
      }, FEEDBACK_FLASH_MS);
    } catch (err: unknown) {
      const normalized = normalizeGlissError(err);
      announce(normalized.message);
    }
  };

  const handleCopyTranslation = async (): Promise<void> => {
    const textToCopy = translatedText().trim();
    if (textToCopy.length === 0) {
      return;
    }
    try {
      await copyCleanText(textToCopy);
      setCopiedFeedback(true);
      announce("Copied to clipboard");
      if (copyTimer !== undefined) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        copyTimer = undefined;
        setCopiedFeedback(false);
      }, FEEDBACK_FLASH_MS);
    } catch (err: unknown) {
      const normalized = normalizeGlissError(err);
      announce(normalized.message);
    }
  };

  const handleSaveWord = async (): Promise<void> => {
    let rawTerm = sourceText().trim();
    let usedSubSelection = false;
    if (
      textareaRef !== undefined &&
      textareaRef.selectionStart !== textareaRef.selectionEnd
    ) {
      const selected = textareaRef.value
        .slice(textareaRef.selectionStart, textareaRef.selectionEnd)
        .trim();
      if (selected.length > 0) {
        rawTerm = selected;
        usedSubSelection = true;
      }
    }

    const term = truncateCodepoints(rawTerm, MAX_SAVE_TERM_CHARS);
    const meaning = translatedText().trim();
    if (term.length === 0 || meaning.length === 0) {
      announce("Enter text to translate before saving");
      return;
    }

    const exampleSentence = usedSubSelection ? undefined : lastLexicon()?.example;

    try {
      await (exampleSentence !== undefined
        ? saveWord(
            term,
            meaning,
            lastPhonetic(),
            lastPos(),
            resolvedSourceForSave(),
            resolvedEffectiveTarget(),
            exampleSentence,
          )
        : saveWord(
            term,
            meaning,
            lastPhonetic(),
            lastPos(),
            resolvedSourceForSave(),
            resolvedEffectiveTarget(),
          ));
      if (props.onWordSaved) {
        props.onWordSaved();
      } else {
        setLocalSavedDelta((count) => count + 1);
      }
      setSavedFeedback(true);
      announce(`Saved "${term}" to Wordbook`);
      if (saveTimer !== undefined) {
        clearTimeout(saveTimer);
      }
      saveTimer = setTimeout(() => {
        saveTimer = undefined;
        setSavedFeedback(false);
      }, FEEDBACK_FLASH_MS);
    } catch (err: unknown) {
      const normalized = normalizeGlissError(err);
      announce(normalized.message);
    }
  };

  const closeInspectPopover = (): void => {
    inspectReqSeq += 1;
    setInspectState(null);
  };

  const handleInspectWord = async (rawWord: string): Promise<void> => {
    const cleanWord = rawWord.trim();
    if (cleanWord.length === 0) {
      return;
    }
    const reqSeq = ++inspectReqSeq;
    const inspectSrc = resolvedEffectiveTarget();
    const fallbackTarget = resolvedSourceForSave();
    const inspectTgt =
      fallbackTarget === inspectSrc
        ? inspectSrc === "en"
          ? "id"
          : "en"
        : fallbackTarget;

    setInspectState({ word: cleanWord, loading: true });

    try {
      const result = await inspectWord(cleanWord, inspectSrc, inspectTgt);
      if (reqSeq !== inspectReqSeq) {
        return;
      }
      setInspectState({ word: cleanWord, loading: false, result });
    } catch (err: unknown) {
      if (reqSeq !== inspectReqSeq) {
        return;
      }
      setInspectState({
        word: cleanWord,
        loading: false,
        error: normalizeGlissError(err).message,
      });
    }
  };

  const handleSaveInspectedWord = async (): Promise<void> => {
    const cur = inspectState();
    if (!cur || !cur.result) {
      return;
    }
    const inspectSrc = resolvedEffectiveTarget();
    const fallbackTarget = resolvedSourceForSave();
    const inspectTgt =
      fallbackTarget === inspectSrc
        ? inspectSrc === "en"
          ? "id"
          : "en"
        : fallbackTarget;

    try {
      await saveWord(
        cur.word,
        cur.result.translatedText,
        cur.result.phonetic,
        cur.result.partOfSpeech,
        cur.result.detectedSourceLang ?? inspectSrc,
        cur.result.effectiveTargetLang ?? inspectTgt,
      );
      if (props.onWordSaved) {
        props.onWordSaved();
      } else {
        setLocalSavedDelta((count) => count + 1);
      }
      setInspectState((prev) => (prev ? { ...prev, saved: true } : prev));
      announce(`Saved "${cur.word}" to Wordbook`);
    } catch (err: unknown) {
      announce(normalizeGlissError(err).message);
    }
  };

  const handleSpeakTarget = (): void => {
    const text = translatedText().trim();
    if (text.length === 0) {
      return;
    }
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      window.speechSynthesis.cancel();
      const utterance = new SpeechSynthesisUtterance(text);
      utterance.lang = getTtsLangTag(resolvedEffectiveTarget());
      window.speechSynthesis.speak(utterance);
      announce("Playing audio");
    }
  };

  const handleMinimizeToDock = (): void => {
    if (props.onMinimizeToDock) {
      props.onMinimizeToDock();
      return;
    }
    void minimizeToEdgeDock().catch((err: unknown) => {
      console.warn("Failed to minimize to Edge Dock:", err);
    });
  };

  const resolvedWordbookCount = (): number | undefined =>
    props.savedWordCount !== undefined ? props.savedWordCount + localSavedDelta() : undefined;

  const fadeStyle = (axis: "left" | "right" | "header"): JSX.CSSProperties => {
    const phase = swapPhase();
    if (phase === "idle") {
      return { opacity: 1, transform: "translate3d(0, 0, 0)" };
    }
    if (axis === "header") {
      return phase === "out"
        ? { opacity: 0, transform: "translate3d(0, -2px, 0)" }
        : { opacity: 0, transform: "translate3d(0, 2px, 0)" };
    }
    if (axis === "left") {
      return phase === "out"
        ? { opacity: 0, transform: "translate3d(6px, 0, 0)" }
        : { opacity: 0, transform: "translate3d(-5px, 0, 0)" };
    }
    return phase === "out"
      ? { opacity: 0, transform: "translate3d(-6px, 0, 0)" }
      : { opacity: 0, transform: "translate3d(5px, 0, 0)" };
  };

  createEffect(() => {
    if (!props.config) {
      return;
    }
    const nextSec = normalizeLanguageCode(props.config.secondaryTargetLang, false);
    if (nextSec) {
      setSecondaryTargetLang(nextSec);
    }
    if (props.config.recentLanguages && props.config.recentLanguages.length > 0) {
      setRecentLanguages([...props.config.recentLanguages]);
    }
  });

  createEffect(() => {
    const nextInitialDir = props.initialDirection;
    if (nextInitialDir !== undefined && nextInitialDir !== lastSyncedInitialDirection) {
      lastSyncedInitialDirection = nextInitialDir;
      setDirection(nextInitialDir);
      setSourceLang(nextInitialDir === "id-en" ? "id" : "en");
      setTargetLang(nextInitialDir === "id-en" ? "en" : "id");
      setDetectedSourceLang(undefined);
      setEffectiveTargetLang(undefined);
    }
  });

  createEffect(() => {
    const nextInitial = props.initialText;
    const nextSeq = props.incomingTextSeq ?? 0;
    if (
      nextInitial !== undefined &&
      (nextSeq !== lastSyncedSeq || nextInitial !== lastSyncedInitialText)
    ) {
      lastSyncedSeq = nextSeq;
      lastSyncedInitialText = nextInitial;
      setDirectionLockedByUser(false);
      setSourceText(nextInitial);
      syncTextareaHeight();
      clearDebounce();
      if (nextInitial.trim().length > 0) {
        if (props.initialDirection !== undefined) {
          const fixedSrc = props.initialDirection === "id-en" ? "id" : "en";
          const fixedTgt = props.initialDirection === "id-en" ? "en" : "id";
          setDirection(props.initialDirection);
          setSourceLang(fixedSrc);
          setTargetLang(fixedTgt);
          void executeTranslation(nextInitial, {
            direction: props.initialDirection,
            sourceLang: fixedSrc,
            targetLang: fixedTgt,
          });
        } else {
          const { nextDir, nextSource, nextTarget } = applyDetectedDirectionIfAuto(nextInitial);
          void executeTranslation(nextInitial, {
            direction: nextDir,
            sourceLang: nextSource,
            targetLang: nextTarget,
          });
        }
      } else {
        setTranslatedText("");
        setProviderUsed(undefined);
        setUsedFallback(false);
        setErrorMessage(null);
      }
    }
  });

  onMount(() => {
    syncTextareaHeight();

    const initial = sourceText().trim();
    if (initial.length > 0) {
      if (props.initialDirection === undefined) {
        const { nextDir, nextSource, nextTarget } = applyDetectedDirectionIfAuto(initial);
        void executeTranslation(initial, {
          direction: nextDir,
          sourceLang: nextSource,
          targetLang: nextTarget,
        });
      } else {
        void executeTranslation(initial, {
          direction: direction(),
          sourceLang: sourceLang(),
          targetLang: targetLang(),
        });
      }
    }

    const handleGlobalKeyDown = (event: KeyboardEvent): void => {
      const lowerKey = event.key.toLowerCase();

      if (openPicker() !== null) {
        if (event.key === "Escape") {
          event.preventDefault();
          setOpenPicker(null);
        }
        return;
      }

      if (inspectState() !== null && event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closeInspectPopover();
        return;
      }

      if ((event.ctrlKey || event.metaKey) && lowerKey === "s") {
        event.preventDefault();
        void handleSaveWord();
        return;
      }

      if (event.altKey && !event.ctrlKey && !event.metaKey && lowerKey === "s") {
        event.preventDefault();
        handleSwapDirection();
        return;
      }

      if (matchesShortcutEvent(event, props.config?.shortcuts.openWordbook ?? "Alt+W")) {
        event.preventDefault();
        props.onOpenWordbook?.();
        return;
      }

      if (event.key === "Escape" && isLoading()) {
        event.preventDefault();
        handleCancelTranslation();
        return;
      }

      if (
        event.key === "Enter" &&
        !event.shiftKey &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey
      ) {
        if (isInteractiveElementFocused(event.target)) {
          return;
        }
        if (translatedText().trim().length > 0) {
          event.preventDefault();
          void handleCopyTranslation();
        }
      }
    };

    window.addEventListener("keydown", handleGlobalKeyDown);
    onCleanup(() => {
      window.removeEventListener("keydown", handleGlobalKeyDown);
      clearDebounce();
      if (swapTimer !== undefined) {
        clearTimeout(swapTimer);
      }
      if (copyTimer !== undefined) {
        clearTimeout(copyTimer);
      }
      if (copySourceTimer !== undefined) {
        clearTimeout(copySourceTimer);
      }
      if (saveTimer !== undefined) {
        clearTimeout(saveTimer);
      }
      if (statusTimer !== undefined) {
        clearTimeout(statusTimer);
      }
    });
  });

  return (
    <div
      onMouseDown={(event) => {
        if (inspectState() === null) {
          return;
        }
        const target = event.target instanceof Element ? event.target : null;
        if (
          target?.closest('[data-testid="word-inspect-popover"]') ||
          target?.closest('[data-testid="translate-target-text"]')
        ) {
          return;
        }
        closeInspectPopover();
      }}
      class="raycast-window w-full h-full flex flex-col overflow-hidden text-left"
    >
      <HeaderBar
        direction={direction()}
        title={headerDirectionTitle()}
        titleStyle={fadeStyle("header")}
        tone={tone()}
        onToneChange={handleToneChange}
        showToneDrawer={true}
        showToneControls={resolvedEffectiveTarget() === "en"}
        techSafe={techSafe()}
        onTechSafeChange={handleTechSafeChange}
        pinned={isPinned()}
        onPinnedChange={handlePinnedChange}
        syncWindowPin={props.onPinnedChange === undefined}
        onBrandClick={props.onMinimizeToDock ? handleMinimizeToDock : undefined}
      />

      <span class="sr-only" role="status" aria-live="polite" data-testid="translate-live-status">
        {liveStatus()}
      </span>

      <div class="p-4 flex-1 min-h-0 flex flex-col">
        <div class="raycast-split-pane flex-1 min-h-[168px] flex flex-col">
          <div class="grid grid-cols-2 relative flex-1 min-h-0">
            <span
              aria-hidden="true"
              class="block absolute left-1/2 top-3.5 bottom-[59%] w-[1px] -translate-x-1/2"
              style={{ "background-color": "var(--divider)" }}
            />
            <span
              aria-hidden="true"
              class="block absolute left-1/2 top-[59%] bottom-3.5 w-[1px] -translate-x-1/2"
              style={{ "background-color": "var(--divider)" }}
            />

            <button
              type="button"
              data-testid="center-swap-btn"
              aria-label="Swap languages"
              title="Swap languages (Alt+S)"
              class="hit-44 hit-center absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-10"
              onClick={handleSwapDirection}
            >
              <span
                data-testid="center-swap-disc"
                class="rc-swap-btn"
                style={{ transform: `rotate(${swapAngle()}deg)` }}
              >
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
                  <path d="M3.5 6h9M9.5 3.5L12.5 6l-3 2.5" />
                  <path d="M12.5 10.5h-9M6.5 8L3.5 10.5 6.5 13" />
                </svg>
              </span>
            </button>

            <div class="rc-pane-pad rc-pane-left px-5 pt-[18px] pb-[16px] pr-7 min-w-0 min-h-0 flex flex-col justify-between h-full relative">
              <Show when={sourceText().trim().length > 0 || sourceText().length > 0 || translatedText().length > 0 || errorMessage() !== null}>
                <div class="absolute top-1.5 right-2.5 z-10 flex items-center gap-0.5">
                  <Show when={sourceText().trim().length > 0}>
                    <button
                      type="button"
                      data-testid="copy-source-btn"
                      aria-label="Copy source text"
                      class="circle-btn-wrap hit-44 hit-center relative"
                      onClick={() => {
                        void handleCopySource();
                      }}
                    >
                      <span
                        class="inline-flex items-center justify-center w-7 h-7 rounded-full transition-colors hover:bg-[var(--row-hover)]"
                        style={{ color: copiedSourceFeedback() ? "var(--text-primary)" : "var(--text-muted)" }}
                      >
                        <Show
                          when={copiedSourceFeedback()}
                          fallback={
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
                              <rect x="5" y="5" width="8.5" height="8.5" rx="1.5" />
                              <path d="M11 3H4a1.5 1.5 0 0 0-1.5 1.5V11" />
                            </svg>
                          }
                        >
                          <svg
                            aria-hidden="true"
                            width="13"
                            height="13"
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
                      </span>
                      <span class="rc-tooltip rc-tooltip-below rc-tooltip-end z-20" aria-hidden="true">
                        {copiedSourceFeedback() ? "Copied" : "Copy Source"}
                      </span>
                    </button>
                  </Show>

                  <Show when={sourceText().length > 0 || translatedText().length > 0 || errorMessage() !== null}>
                    <button
                      type="button"
                      data-testid="clear-source-btn"
                      aria-label="Clear text"
                      class="circle-btn-wrap hit-44 hit-center relative"
                      onClick={handleClearText}
                    >
                      <span
                        class="inline-flex items-center justify-center w-7 h-7 rounded-full transition-colors hover:bg-[var(--row-hover)]"
                        style={{ color: "var(--text-muted)" }}
                      >
                        <svg
                          aria-hidden="true"
                          width="13"
                          height="13"
                          viewBox="0 0 16 16"
                          fill="none"
                          stroke="currentColor"
                          stroke-width="1.6"
                          stroke-linecap="round"
                        >
                          <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
                        </svg>
                      </span>
                      <span class="rc-tooltip rc-tooltip-below rc-tooltip-end z-20" aria-hidden="true">
                        Clear
                      </span>
                    </button>
                  </Show>
                </div>
              </Show>

              <label for="gliss-source-input" class="sr-only">
                Source text
              </label>
              <ScrollMaskArea class="flex-1 min-h-0 pr-14">
                <textarea
                  ref={(el) => {
                    textareaRef = el;
                  }}
                  id="gliss-source-input"
                  data-testid="source-textarea"
                  dir="auto"
                  rows={4}
                  spellcheck={false}
                  value={sourceText()}
                  placeholder="Select text anywhere or type here..."
                  class="rc-clean-input rc-source-textarea rc-swap-fade w-full bg-transparent border-0 p-0 text-left text-[15px] leading-[1.62] font-normal tracking-[-0.008em] focus:outline-none"
                  style={{
                    color: "var(--text-source)",
                    ...fadeStyle("left"),
                  }}
                  onInput={(event) => handleSourceInput(event.currentTarget.value)}
                />
              </ScrollMaskArea>

              <div class="mt-3 flex justify-center shrink-0 relative">
                <button
                  ref={(el) => {
                    srcPillBtnRef = el;
                  }}
                  type="button"
                  data-testid="src-lang-pill-btn"
                  aria-haspopup="dialog"
                  aria-expanded={openPicker() === "source"}
                  title="Choose source language"
                  class="hit-44 hit-center hit-compact-y"
                  onClick={() =>
                    setOpenPicker((cur) => (cur === "source" ? null : "source"))
                  }
                >
                  <span
                    class="rc-swap-fade raycast-lang-pill inline-flex items-center gap-1"
                    style={fadeStyle("left")}
                  >
                    <span>{srcLangLabel()}</span>
                    <svg
                      aria-hidden="true"
                      width="10"
                      height="10"
                      viewBox="0 0 12 12"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="1.5"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    >
                      <path d="M3 4.5L6 7.5L9 4.5" />
                    </svg>
                  </span>
                </button>
                <LanguagePickerPopover
                  open={openPicker() === "source"}
                  mode="source"
                  selectedCode={sourceLang()}
                  recentCodes={recentLanguages()}
                  anchorEl={() => srcPillBtnRef}
                  onSelect={handleSelectSourceLang}
                  onClose={() => setOpenPicker(null)}
                />
              </div>
            </div>

            <div class="rc-pane-pad rc-pane-right px-5 pt-[18px] pb-[16px] pl-7 min-w-0 min-h-0 flex flex-col justify-between h-full relative">
              <Show when={!isLoading() && translatedText().trim().length > 0}>
                <div class="absolute top-1.5 right-1.5 z-10 flex items-center gap-0.5">
                  <button
                    type="button"
                    data-testid="copy-target-btn"
                    aria-label="Copy translation"
                    class="circle-btn-wrap hit-44 hit-center relative"
                    onClick={() => {
                      void handleCopyTranslation();
                    }}
                  >
                    <span
                      class="inline-flex items-center justify-center w-7 h-7 rounded-full transition-colors hover:bg-[var(--row-hover)]"
                      style={{ color: copiedFeedback() ? "var(--text-primary)" : "var(--text-muted)" }}
                    >
                      <Show
                        when={copiedFeedback()}
                        fallback={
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
                            <rect x="5" y="5" width="8.5" height="8.5" rx="1.5" />
                            <path d="M11 3H4a1.5 1.5 0 0 0-1.5 1.5V11" />
                          </svg>
                        }
                      >
                        <svg
                          aria-hidden="true"
                          width="13"
                          height="13"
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
                    </span>
                    <span class="rc-tooltip rc-tooltip-below rc-tooltip-end z-20" aria-hidden="true">
                      {copiedFeedback() ? "Copied" : "Copy · ↵"}
                    </span>
                  </button>

                  <button
                    type="button"
                    data-testid="speak-target-btn"
                    aria-label="Listen to translation"
                    class="circle-btn-wrap hit-44 hit-center relative"
                    onClick={handleSpeakTarget}
                  >
                    <span
                      class="inline-flex items-center justify-center w-7 h-7 rounded-full transition-colors hover:bg-[var(--row-hover)]"
                      style={{ color: "var(--text-muted)" }}
                    >
                      <svg
                        aria-hidden="true"
                        width="15"
                        height="15"
                        viewBox="0 0 16 16"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.5"
                      >
                        <path d="M2.5 6v4h2.8L9 13V3L5.3 6H2.5z" stroke-linejoin="round" />
                        <path d="M11.5 5.5a3.5 3.5 0 010 5M13.2 3.8a6 6 0 010 8.4" stroke-linecap="round" />
                      </svg>
                    </span>
                    <span class="rc-tooltip rc-tooltip-below rc-tooltip-end z-20" aria-hidden="true">
                      Listen
                    </span>
                  </button>
                </div>
              </Show>

              <ScrollMaskArea
                role="region"
                tabIndex={0}
                ariaLabel="Translation output"
                class="flex-1 min-h-0 pr-14"
              >
                <Show
                  when={isLoading()}
                  fallback={
                    <Show
                      when={errorMessage()}
                      fallback={
                        <>
                          <p
                            data-testid="translate-target-text"
                            dir="auto"
                            title="Double-click or Alt+Click any word to inspect"
                            onDblClick={(event) => {
                              if (translatedText().length === 0) {
                                return;
                              }
                              const picked = extractWordFromTargetEvent(
                                event.currentTarget,
                                event,
                              );
                              if (picked.length > 0) {
                                void handleInspectWord(picked);
                              }
                            }}
                            onClick={(event) => {
                              if (!event.altKey || translatedText().length === 0) {
                                return;
                              }
                              const picked = extractWordFromTargetEvent(
                                event.currentTarget,
                                event,
                              );
                              if (picked.length > 0) {
                                event.preventDefault();
                                void handleInspectWord(picked);
                              }
                            }}
                            class="rc-swap-fade whitespace-pre-wrap text-left text-[15px] leading-[1.62] font-normal tracking-[-0.008em] cursor-text"
                            style={{
                              color: translatedText()
                                ? "var(--text-primary)"
                                : "var(--text-muted)",
                              ...fadeStyle("right"),
                            }}
                          >
                            {translatedText() || "Type on the left to translate."}
                          </p>

                          <Show
                            when={
                              !isLoading() &&
                              translatedText().trim().length > 0 &&
                              lastLexicon()
                            }
                          >
                            {(lex) => (
                              <div
                                data-testid="lexicon-strip"
                                class="mt-3 pt-2.5 border-t space-y-2 text-[11.5px]"
                                style={{ "border-color": "var(--divider)" }}
                              >
                                <Show
                                  when={
                                    (lastPos() ?? "").trim().length > 0 ||
                                    (lex().romanization ?? "").trim().length > 0
                                  }
                                >
                                  <div class="flex items-center gap-1.5 flex-wrap">
                                    <Show when={(lastPos() ?? "").trim().length > 0}>
                                      <span class="raycast-lang-pill">{lastPos()}</span>
                                    </Show>
                                    <Show when={(lex().romanization ?? "").trim().length > 0}>
                                      <span
                                        data-testid="lexicon-romanization"
                                        class="text-[11px] font-mono"
                                        style={{ color: "var(--text-muted)" }}
                                      >
                                        {lex().romanization}
                                      </span>
                                    </Show>
                                  </div>
                                </Show>

                                <div data-testid="lexicon-body" class="space-y-1.5">
                                  <Show when={(lex().synonyms ?? []).length > 0}>
                                    <div class="flex items-center gap-1.5 flex-wrap">
                                      <span
                                        class="text-[11px] font-medium mr-0.5"
                                        style={{ color: "var(--text-muted)" }}
                                      >
                                        Synonyms
                                      </span>
                                      <For each={lex().synonyms ?? []}>
                                        {(syn) => (
                                          <button
                                            type="button"
                                            data-testid="lexicon-synonym-chip"
                                            title={`Copy synonym: ${syn}`}
                                            onClick={() => {
                                              void copyCleanText(syn)
                                                .then(() => announce(`Copied "${syn}"`))
                                                .catch((err: unknown) => {
                                                  announce(normalizeGlissError(err).message);
                                                });
                                            }}
                                            class="rc-lang-chip"
                                          >
                                            {syn}
                                          </button>
                                        )}
                                      </For>
                                    </div>
                                  </Show>

                                  <Show when={(lex().definition ?? "").trim().length > 0}>
                                    <p
                                      data-testid="lexicon-definition"
                                      dir="auto"
                                      class="leading-relaxed break-words"
                                      style={{ color: "var(--text-primary)" }}
                                    >
                                      {lex().definition}
                                    </p>
                                  </Show>

                                  <Show when={(lex().example ?? "").trim().length > 0}>
                                    <p
                                      data-testid="lexicon-example"
                                      dir="auto"
                                      class="italic leading-relaxed break-words"
                                      style={{ color: "var(--text-muted)" }}
                                    >
                                      {lex().example}
                                    </p>
                                  </Show>
                                </div>
                              </div>
                            )}
                          </Show>
                        </>
                      }
                    >
                      {(message) => (
                        <div
                          role="alert"
                          data-testid="translate-inline-error"
                          class="text-[13.5px] leading-[1.62] text-left"
                          style={{ color: "var(--error-text)" }}
                        >
                          <p>{message()}</p>
                          <Show when={sourceText().trim().length > 0}>
                            <button
                              type="button"
                              data-testid="translate-retry-btn"
                              class="rc-pill-btn mt-3"
                              onClick={() => {
                                void executeTranslation(sourceText());
                              }}
                            >
                              Retry
                            </button>
                          </Show>
                        </div>
                      )}
                    </Show>
                  }
                >
                  <div
                    role="status"
                    aria-live="polite"
                    data-testid="translate-loading-shimmer"
                    class="space-y-3 pt-0.5"
                  >
                    <div
                      class="rc-pulse-label text-xs font-medium"
                      style={{ color: "var(--text-muted)" }}
                    >
                      Translating text...
                    </div>
                    <div class="rc-skeleton-bar w-full" />
                    <div class="rc-skeleton-bar rc-skeleton-delay-1 w-11/12" />
                    <div class="rc-skeleton-bar rc-skeleton-delay-2 w-3/5" />
                  </div>
                </Show>
              </ScrollMaskArea>

              <div class="mt-3 flex items-center justify-center gap-2 flex-wrap shrink-0 relative">
                <button
                  ref={(el) => {
                    tgtPillBtnRef = el;
                  }}
                  type="button"
                  data-testid="tgt-lang-pill-btn"
                  aria-haspopup="dialog"
                  aria-expanded={openPicker() === "target"}
                  title="Choose target language"
                  class="hit-44 hit-center hit-compact-y"
                  onClick={() =>
                    setOpenPicker((cur) => (cur === "target" ? null : "target"))
                  }
                >
                  <span
                    class="rc-swap-fade raycast-lang-pill inline-flex items-center gap-1"
                    style={fadeStyle("right")}
                  >
                    <span>{tgtLangLabel()}</span>
                    <svg
                      aria-hidden="true"
                      width="10"
                      height="10"
                      viewBox="0 0 12 12"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="1.5"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    >
                      <path d="M3 4.5L6 7.5L9 4.5" />
                    </svg>
                  </span>
                </button>
                <Show when={!isLoading() && translatedText().trim().length > 0 && providerBadgeLabel()}>
                  {(label) => (
                    <span
                      data-testid="translate-provider-badge"
                      data-fallback={String(usedFallback())}
                      title={usedFallback() ? "Fell back to Google GTX" : `Translated by ${label()}`}
                      class="inline-flex items-center h-[21px] px-2 rounded-[6px] text-[10.5px] font-medium border max-w-[130px] truncate"
                      style={{
                        "background-color": "var(--capsule-bg)",
                        "border-color": "var(--pane-border)",
                        color: "var(--text-muted)",
                      }}
                    >
                      {label()}
                    </span>
                  )}
                </Show>
                <LanguagePickerPopover
                  open={openPicker() === "target"}
                  mode="target"
                  selectedCode={targetLang()}
                  recentCodes={recentLanguages()}
                  anchorEl={() => tgtPillBtnRef}
                  onSelect={handleSelectTargetLang}
                  onClose={() => setOpenPicker(null)}
                />
              </div>
            </div>
          </div>
        </div>

        <Show when={inspectState()}>
          {(inspected) => (
            <div
              data-testid="word-inspect-popover"
              role="dialog"
              aria-label={`Inspect ${inspected().word}`}
              class="raycast-split-pane px-3.5 py-2.5 mt-2.5 shrink-0 flex items-center justify-between gap-3"
            >
              <div class="min-w-0 flex-1 space-y-0.5">
                <div class="flex items-center gap-1.5 flex-wrap">
                  <span
                    data-testid="inspect-word-term"
                    class="text-[12.5px] font-medium"
                    style={{ color: "var(--text-primary)" }}
                  >
                    {inspected().word}
                  </span>
                  <Show when={(inspected().result?.phonetic ?? "").trim().length > 0}>
                    <span
                      class="text-[11px] font-mono"
                      style={{ color: "var(--text-muted)" }}
                    >
                      {inspected().result?.phonetic}
                    </span>
                  </Show>
                  <Show when={(inspected().result?.partOfSpeech ?? "").trim().length > 0}>
                    <span class="raycast-lang-pill">
                      {inspected().result?.partOfSpeech}
                    </span>
                  </Show>
                </div>
                <Show when={!inspected().loading} fallback={<p class="text-xs" style={{ color: "var(--text-muted)" }}>Inspecting word...</p>}>
                  <Show
                    when={inspected().error}
                    fallback={
                      <p
                        data-testid="inspect-word-meaning"
                        dir="auto"
                        class="text-xs leading-relaxed break-words"
                        style={{ color: "var(--text-muted)" }}
                      >
                        {inspected().result?.translatedText}
                      </p>
                    }
                  >
                    {(errMsg) => (
                      <p class="text-xs" style={{ color: "var(--error-text)" }}>
                        {errMsg()}
                      </p>
                    )}
                  </Show>
                </Show>
              </div>

              <div class="flex items-center gap-1.5 shrink-0">
                <Show when={inspected().result}>
                  <button
                    type="button"
                    data-testid="inspect-save-word-btn"
                    onClick={() => {
                      void handleSaveInspectedWord();
                    }}
                    class="rc-pill-btn"
                    data-active={String(Boolean(inspected().saved))}
                  >
                    {inspected().saved ? "Saved" : "Save Word"}
                  </button>
                </Show>
                <button
                  type="button"
                  data-testid="inspect-close-btn"
                  aria-label="Close word inspect"
                  onClick={closeInspectPopover}
                  class="rc-pill-btn"
                >
                  Close
                </button>
              </div>
            </div>
          )}
        </Show>
      </div>

      <BottomCapsuleBar
        onOpenWordbook={props.onOpenWordbook}
        wordbookCount={resolvedWordbookCount()}
        onOpenSettings={props.onOpenSettings}
        onMinimizeToDock={props.onMinimizeToDock ? handleMinimizeToDock : undefined}
        loading={isLoading()}
        onCancel={handleCancelTranslation}
        onCopy={() => {
          void handleCopyTranslation();
        }}
        copyDisabled={translatedText().trim().length === 0}
        copied={copiedFeedback()}
        showSave={true}
        onSave={() => {
          void handleSaveWord();
        }}
        saveDisabled={sourceText().trim().length === 0 || translatedText().trim().length === 0}
        saved={savedFeedback()}
      />
    </div>
  );
};
