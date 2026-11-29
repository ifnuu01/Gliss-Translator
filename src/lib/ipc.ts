import { invoke } from "@tauri-apps/api/core";
import {
  createDefaultConfig,
  type AppConfig,
  type EdgeDockConfig,
  type GlossaError,
  type GlossaErrorCode,
  type TranslateRequest,
  type TranslateResponse,
  type WordbookFilter,
  type WordbookPayload,
  type WordEntry,
} from "./types";

const MAX_WORDBOOK_TERM_CHARS = 240;
const DEFAULT_WORDBOOK_PAGE_SIZE = 25;
const MAX_WORDBOOK_PAGE_SIZE = 300;

const VALID_ERROR_CODES: ReadonlySet<GlossaErrorCode> = new Set([
  "EMPTY_INPUT",
  "INVALID_INPUT",
  "CANCELLED",
  "ELEVATED_WINDOW_RESTRICTED",
  "NOT_FOUND",
  "NETWORK",
  "DATABASE",
  "CONFIG",
  "PLATFORM",
  "OCR_CANCELLED",
  "INTERNAL",
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isGlossaErrorCode(value: unknown): value is GlossaErrorCode {
  return typeof value === "string" && VALID_ERROR_CODES.has(value as GlossaErrorCode);
}

export function normalizeGlossaError(err: unknown): GlossaError {
  if (isRecord(err) && isGlossaErrorCode(err.code) && typeof err.message === "string") {
    return { code: err.code, message: err.message };
  }
  if (err instanceof Error) {
    return { code: "INTERNAL", message: err.message };
  }
  if (typeof err === "string" && err.trim().length > 0) {
    return { code: "INTERNAL", message: err };
  }
  return { code: "INTERNAL", message: "Unexpected IPC error." };
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function clampDockYRatio(ratio: number): number {
  if (!Number.isFinite(ratio)) {
    return 0.56;
  }
  return Math.min(0.92, Math.max(0.05, ratio));
}

function truncateCodepoints(input: string, maxChars: number): string {
  const chars = Array.from(input);
  if (chars.length <= maxChars) {
    return input;
  }
  return chars.slice(0, maxChars).join("");
}

function createInitialMockWords(): WordEntry[] {
  return [
    {
      id: 101,
      term: "idempotent",
      phonetic: "/ˌaɪ.demˈpoʊ.tənt/",
      pos: "adjective",
      meaning: "Menghasilkan efek akhir yang sama meski dieksekusi berulang kali.",
      group: "Today",
      dateLabel: "Today",
    },
    {
      id: 102,
      term: "ephemeral",
      phonetic: "/ɪˈfem.ər.əl/",
      pos: "adjective",
      meaning: "Bersifat sementara dan tidak disimpan secara permanen saat sesi berakhir.",
      group: "Today",
      dateLabel: "Today",
    },
    {
      id: 103,
      term: "caveat",
      phonetic: "/ˈkæv.i.æt/",
      pos: "noun",
      meaning: "Catatan peringatan atau batasan khusus yang perlu diperhatikan.",
      group: "Yesterday",
      dateLabel: "Yesterday",
    },
    {
      id: 104,
      term: "throughput",
      phonetic: "/ˈθruː.pʊt/",
      pos: "noun",
      meaning: "Jumlah unit pekerjaan atau data yang berhasil diproses dalam rentang waktu tertentu.",
      group: "Yesterday",
      dateLabel: "Yesterday",
    },
    {
      id: 105,
      term: "deprecated",
      phonetic: "/ˈdep.rə.keɪ.tɪd/",
      pos: "adjective",
      meaning: "Masih tersedia namun tidak lagi disarankan karena akan digantikan versi baru.",
      group: "Earlier",
      dateLabel: "Nov 19",
    },
    {
      id: 106,
      term: "concurrency",
      phonetic: "/kənˈkʌr.ən.si/",
      pos: "noun",
      meaning: "Kemampuan sistem mengeksekusi beberapa tugas secara tumpang-tindih tanpa saling memblokir.",
      group: "Earlier",
      dateLabel: "Nov 14",
    },
  ];
}

interface MockBridgeState {
  config: AppConfig;
  pinned: boolean;
  minimized: boolean;
  nextWordId: number;
  words: WordEntry[];
  cancelledReqIds: Set<number>;
  lastCopiedText: string;
}

function createMockState(): MockBridgeState {
  return {
    config: createDefaultConfig(),
    pinned: false,
    minimized: false,
    nextWordId: 107,
    words: createInitialMockWords(),
    cancelledReqIds: new Set<number>(),
    lastCopiedText: "",
  };
}

let mockState: MockBridgeState = createMockState();

export function resetMockBridgeState(): void {
  mockState = createMockState();
}

export function getMockRuntimeSnapshot(): {
  pinned: boolean;
  minimized: boolean;
  lastCopiedText: string;
} {
  return {
    pinned: mockState.pinned,
    minimized: mockState.minimized,
    lastCopiedText: mockState.lastCopiedText,
  };
}

function buildMockTranslation(req: TranslateRequest): TranslateResponse {
  const trimmed = req.text.trim();
  if (trimmed.length === 0) {
    const err: GlossaError = {
      code: "EMPTY_INPUT",
      message: "Source text cannot be empty.",
    };
    throw err;
  }
  if (mockState.cancelledReqIds.has(req.reqId)) {
    const err: GlossaError = {
      code: "CANCELLED",
      message: "Translation request was cancelled.",
    };
    throw err;
  }

  if (req.direction === "en-id") {
    const sampleEn =
      /Ensure every retry handler remains idempotent so duplicate webhook payloads never corrupt the account balance\.?/i;
    if (sampleEn.test(trimmed)) {
      const replacement = req.techSafe
        ? "Pastikan setiap retry handler tetap bersifat idempotent sehingga duplikasi payload webhook tidak pernah merusak saldo akun."
        : "Pastikan setiap penangan percobaan ulang tetap idempoten sehingga muatan kait web ganda tidak pernah merusak saldo akun.";
      return {
        reqId: req.reqId,
        translatedText: trimmed.replace(sampleEn, replacement),
        detectedDirection: "en-id",
      };
    }

    const singleWord = !/\s/.test(trimmed);
    const matchedEntry = mockState.words.find(
      (entry) => entry.term.toLowerCase() === trimmed.toLowerCase(),
    );
    if (matchedEntry) {
      return {
        reqId: req.reqId,
        translatedText: matchedEntry.meaning,
        detectedDirection: "en-id",
        phonetic: matchedEntry.phonetic,
        partOfSpeech: matchedEntry.pos,
      };
    }

    return {
      reqId: req.reqId,
      translatedText: `[ID Translation]: ${trimmed}`,
      detectedDirection: "en-id",
      phonetic: singleWord ? "/mock/" : undefined,
      partOfSpeech: singleWord ? "noun" : undefined,
    };
  }

  const sampleId = /mas ini isu race condition di handler webhook sudah saya perbaiki ya\.?/i;
  if (sampleId.test(trimmed)) {
    let enReplacement = "";
    if (!req.techSafe) {
      enReplacement =
        req.tone === "formal"
          ? "Hello, I have resolved the concurrent access issue in the web hook handler."
          : "Hey, I've fixed the concurrent access issue in the web hook handler!";
    } else {
      enReplacement =
        req.tone === "formal"
          ? "Hello, I have resolved the race condition issue in the webhook handler."
          : "Hey, I've fixed the race condition issue in the webhook handler!";
    }
    return {
      reqId: req.reqId,
      translatedText: trimmed.replace(sampleId, enReplacement),
      detectedDirection: "id-en",
    };
  }

  return {
    reqId: req.reqId,
    translatedText: req.tone === "formal" ? `[Formal EN]: ${trimmed}` : `[Casual EN]: ${trimmed}`,
    detectedDirection: "id-en",
  };
}

function mockSaveWord(
  term: string,
  meaning: string,
  phonetic?: string,
  pos?: string,
): WordEntry {
  const cleanedTerm = truncateCodepoints(term.trim(), MAX_WORDBOOK_TERM_CHARS);
  const cleanedMeaning = meaning.trim();
  if (cleanedTerm.length === 0 || cleanedMeaning.length === 0) {
    const err: GlossaError = {
      code: "INVALID_INPUT",
      message: "Term and meaning are required.",
    };
    throw err;
  }

  const lower = cleanedTerm.toLowerCase();
  const existingIdx = mockState.words.findIndex((w) => w.term.toLowerCase() === lower);
  if (existingIdx >= 0) {
    const existing = mockState.words[existingIdx];
    const updated: WordEntry = {
      id: existing.id,
      term: cleanedTerm,
      phonetic: phonetic !== undefined && phonetic.trim() !== "" ? phonetic.trim() : existing.phonetic,
      pos: pos !== undefined && pos.trim() !== "" ? pos.trim() : existing.pos,
      meaning: cleanedMeaning,
      group: "Today",
      dateLabel: "Today",
    };
    mockState.words.splice(existingIdx, 1);
    mockState.words.unshift(updated);
    return { ...updated };
  }

  const created: WordEntry = {
    id: mockState.nextWordId++,
    term: cleanedTerm,
    phonetic: phonetic?.trim() ?? "",
    pos: pos?.trim() ?? "term",
    meaning: cleanedMeaning,
    group: "Today",
    dateLabel: "Today",
  };
  mockState.words.unshift(created);
  return { ...created };
}

function mockQueryWordbook(
  query: string,
  filter: WordbookFilter,
  limit = DEFAULT_WORDBOOK_PAGE_SIZE,
  offset = 0,
): WordbookPayload {
  const q = query.trim().toLowerCase();
  const groupRank: Record<WordEntry["group"], number> = {
    Today: 0,
    Yesterday: 1,
    Earlier: 2,
  };

  const allFiltered = mockState.words
    .filter((entry) => {
      if (filter === "today" && entry.group !== "Today") {
        return false;
      }
      if (q.length === 0) {
        return true;
      }
      return (
        entry.term.toLowerCase().includes(q) || entry.meaning.toLowerCase().includes(q)
      );
    })
    .sort((a, b) => groupRank[a.group] - groupRank[b.group]);

  const clampedLimit = Math.max(1, Math.min(MAX_WORDBOOK_PAGE_SIZE, Math.floor(limit)));
  const safeOffset = Math.max(0, Math.floor(offset));
  const items = allFiltered
    .slice(safeOffset, safeOffset + clampedLimit)
    .map((entry) => ({ ...entry }));
  const totalCount = allFiltered.length;

  return {
    items,
    totalCount,
    hasMore: safeOffset + items.length < totalCount,
  };
}

function mockDeleteWord(id: number): void {
  const idx = mockState.words.findIndex((entry) => entry.id === id);
  if (idx < 0) {
    const err: GlossaError = {
      code: "NOT_FOUND",
      message: `Word entry ${id} was not found.`,
    };
    throw err;
  }
  mockState.words.splice(idx, 1);
}

function mockBulkDeleteWords(ids: number[]): number {
  if (ids.length === 0) {
    const err: GlossaError = {
      code: "INVALID_INPUT",
      message: "At least one word id is required for bulk deletion.",
    };
    throw err;
  }
  for (const id of ids) {
    if (!Number.isInteger(id) || id <= 0) {
      const err: GlossaError = {
        code: "INVALID_INPUT",
        message: `Word id ${id} is not valid.`,
      };
      throw err;
    }
  }
  const idSet = new Set(ids);
  const before = mockState.words.length;
  mockState.words = mockState.words.filter((entry) => !idSet.has(entry.id));
  return before - mockState.words.length;
}

async function runIpc<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw normalizeGlossaError(err);
  }
}

export async function translateText(req: TranslateRequest): Promise<TranslateResponse> {
  if (!isTauriRuntime()) {
    return buildMockTranslation(req);
  }
  return runIpc<TranslateResponse>("translate_text", { req });
}

export async function cancelTranslation(reqId: number): Promise<void> {
  if (!isTauriRuntime()) {
    mockState.cancelledReqIds.add(reqId);
    return;
  }
  await runIpc<void>("cancel_translation", { reqId });
}

export async function copyCleanText(text: string): Promise<void> {
  if (!isTauriRuntime()) {
    const trimmed = text.trim();
    if (trimmed.length === 0) {
      const err: GlossaError = {
        code: "EMPTY_INPUT",
        message: "Cannot copy empty text.",
      };
      throw err;
    }
    mockState.lastCopiedText = text;
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text).catch((clipboardErr: unknown) => {
        console.warn("Clipboard API fallback failed in non-Tauri mode:", clipboardErr);
      });
    }
    return;
  }
  await runIpc<void>("copy_clean_text", { text });
}

export async function saveWord(
  term: string,
  meaning: string,
  phonetic?: string,
  pos?: string,
): Promise<WordEntry> {
  if (!isTauriRuntime()) {
    return mockSaveWord(term, meaning, phonetic, pos);
  }
  return runIpc<WordEntry>("save_word", {
    term,
    meaning,
    phonetic: phonetic ?? null,
    pos: pos ?? null,
  });
}

export async function queryWordbook(
  query: string,
  filter: WordbookFilter,
  limit = DEFAULT_WORDBOOK_PAGE_SIZE,
  offset = 0,
): Promise<WordbookPayload> {
  if (!isTauriRuntime()) {
    return mockQueryWordbook(query, filter, limit, offset);
  }
  return runIpc<WordbookPayload>("query_wordbook", { query, filter, limit, offset });
}

export async function deleteWord(id: number): Promise<void> {
  if (!isTauriRuntime()) {
    mockDeleteWord(id);
    return;
  }
  await runIpc<void>("delete_word", { id });
}

export async function bulkDeleteWords(ids: number[]): Promise<number> {
  if (!isTauriRuntime()) {
    return mockBulkDeleteWords(ids);
  }
  return runIpc<number>("bulk_delete_words", { ids });
}

export async function getEdgeDockState(): Promise<EdgeDockConfig> {
  if (!isTauriRuntime()) {
    return { ...mockState.config.edgeDock };
  }
  return runIpc<EdgeDockConfig>("get_edge_dock_state");
}

export async function setEdgeDockState(cfg: EdgeDockConfig): Promise<void> {
  if (!isTauriRuntime()) {
    mockState.config.edgeDock = {
      enabled: Boolean(cfg.enabled),
      side: cfg.side === "left" ? "left" : "right",
      yRatio: clampDockYRatio(cfg.yRatio),
      idleEdgePeek: Boolean(cfg.idleEdgePeek),
    };
    return;
  }
  await runIpc<void>("set_edge_dock_state", { cfg });
}

export async function setWindowPinned(pinned: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    mockState.pinned = pinned;
    return;
  }
  await runIpc<void>("set_window_pinned", { pinned });
}

export async function setWindowCompactMode(compact: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await runIpc<void>("set_window_compact_mode", { compact });
}

export async function minimizeToEdgeDock(): Promise<void> {
  if (!isTauriRuntime()) {
    mockState.minimized = true;
    return;
  }
  await runIpc<void>("minimize_to_edge_dock");
}

export async function triggerSnapOcr(): Promise<string> {
  if (!isTauriRuntime()) {
    return "Ensure every retry handler remains idempotent.";
  }
  return runIpc<string>("trigger_snap_ocr");
}

export async function getConfig(): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("get_config");
}

export async function saveConfig(config: AppConfig): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    const cloned = structuredClone(config);
    cloned.edgeDock.yRatio = clampDockYRatio(cloned.edgeDock.yRatio);
    mockState.config = cloned;
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("save_config", { config });
}

export async function patchTranslatePreferences(
  partial: Partial<Pick<AppConfig, "techSafe" | "defaultDirection" | "defaultTone">>,
): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    if (partial.techSafe !== undefined) {
      mockState.config.techSafe = partial.techSafe;
    }
    if (partial.defaultDirection !== undefined) {
      mockState.config.defaultDirection = partial.defaultDirection;
    }
    if (partial.defaultTone !== undefined) {
      mockState.config.defaultTone = partial.defaultTone;
    }
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("patch_translate_preferences", {
    techSafe: partial.techSafe ?? null,
    defaultDirection: partial.defaultDirection ?? null,
    defaultTone: partial.defaultTone ?? null,
  });
}
