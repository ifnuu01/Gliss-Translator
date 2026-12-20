import { invoke } from "@tauri-apps/api/core";
import { normalizeLanguageCode } from "./languages";
import { detectActivePresetId, resolveProviderLabel } from "./providerPresets";
import {
  createDefaultConfig,
  isWordTerm,
  type AppConfig,
  type DueReviewPayload,
  type EdgeDockConfig,
  type EntryKindFilter,
  type GlissError,
  type GlissErrorCode,
  type ImportWordbookResult,
  type InspectWordResponse,
  type MasteryFilter,
  type OcrLanguageInfo,
  type ProviderModelInfo,
  type ProviderModelsResult,
  type ProviderTestResult,
  type ReviewRating,
  type StudyPulse,
  type TranslatePreferencePatch,
  type TranslateRequest,
  type TranslateResponse,
  type WordbookFilter,
  type WordbookPayload,
  type WordEntry,
} from "./types";

const MAX_WORDBOOK_TERM_CHARS = 240;
const DEFAULT_WORDBOOK_PAGE_SIZE = 25;
const MAX_WORDBOOK_PAGE_SIZE = 300;

const VALID_ERROR_CODES: ReadonlySet<GlissErrorCode> = new Set([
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

function isGlissErrorCode(value: unknown): value is GlissErrorCode {
  return typeof value === "string" && VALID_ERROR_CODES.has(value as GlissErrorCode);
}

export function normalizeGlissError(err: unknown): GlissError {
  if (isRecord(err) && isGlissErrorCode(err.code) && typeof err.message === "string") {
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
      sourceLang: "en",
      targetLang: "id",
    },
    {
      id: 102,
      term: "ephemeral",
      phonetic: "/ɪˈfem.ər.əl/",
      pos: "adjective",
      meaning: "Bersifat sementara dan tidak disimpan secara permanen saat sesi berakhir.",
      group: "Today",
      dateLabel: "Today",
      sourceLang: "en",
      targetLang: "id",
    },
    {
      id: 103,
      term: "caveat",
      phonetic: "/ˈkæv.i.æt/",
      pos: "noun",
      meaning: "Catatan peringatan atau batasan khusus yang perlu diperhatikan.",
      group: "Yesterday",
      dateLabel: "Yesterday",
      sourceLang: "en",
      targetLang: "id",
    },
    {
      id: 104,
      term: "throughput",
      phonetic: "/ˈθruː.pʊt/",
      pos: "noun",
      meaning: "Jumlah unit pekerjaan atau data yang berhasil diproses dalam rentang waktu tertentu.",
      group: "Yesterday",
      dateLabel: "Yesterday",
      sourceLang: "en",
      targetLang: "id",
    },
    {
      id: 105,
      term: "deprecated",
      phonetic: "/ˈdep.rə.keɪ.tɪd/",
      pos: "adjective",
      meaning: "Masih tersedia namun tidak lagi disarankan karena akan digantikan versi baru.",
      group: "Earlier",
      dateLabel: "Nov 19",
      sourceLang: "en",
      targetLang: "id",
    },
    {
      id: 106,
      term: "concurrency",
      phonetic: "/kənˈkʌr.ən.si/",
      pos: "noun",
      meaning: "Kemampuan sistem mengeksekusi beberapa tugas secara tumpang-tindih tanpa saling memblokir.",
      group: "Earlier",
      dateLabel: "Nov 14",
      sourceLang: "en",
      targetLang: "id",
    },
  ];
}

interface MockBridgeState {
  config: AppConfig;
  apiKeys: Record<string, string>;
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
    apiKeys: {},
    pinned: false,
    minimized: false,
    nextWordId: 107,
    words: createInitialMockWords(),
    cancelledReqIds: new Set<number>(),
    lastCopiedText: "",
  };
}

function resolveMockProviderKeyId(ai: AppConfig["aiProvider"]): string {
  const activePreset = detectActivePresetId(ai);
  if (activePreset !== null) {
    return activePreset;
  }
  const cleanEndpoint = ai.endpoint.trim().replace(/\/+$/, "").toLowerCase();
  return cleanEndpoint.length > 0 ? `${ai.provider}:${cleanEndpoint}` : ai.provider;
}

function buildMockProviderModels(ai: AppConfig["aiProvider"]): ProviderModelsResult {
  const providerLabel = resolveProviderLabel(ai);
  if (ai.provider === "gtx" || ai.provider === "deepl") {
    return { providerLabel, models: [] };
  }

  const presetId = detectActivePresetId(ai);
  let models: ProviderModelInfo[];
  switch (presetId) {
    case "groq":
      models = [
        { id: "llama-3.3-70b-versatile", label: "Llama 3.3 70B Versatile", ownedBy: "Meta" },
        { id: "llama-3.1-8b-instant", label: "Llama 3.1 8B Instant", ownedBy: "Meta" },
        { id: "qwen/qwen3-32b", label: "Qwen3 32B", ownedBy: "Alibaba" },
      ];
      break;
    case "gemini":
      models = [
        { id: "gemini-2.5-flash", label: "Gemini 2.5 Flash", ownedBy: "Google" },
        { id: "gemini-2.5-flash-lite", label: "Gemini 2.5 Flash Lite", ownedBy: "Google" },
        { id: "gemini-2.5-pro", label: "Gemini 2.5 Pro", ownedBy: "Google" },
      ];
      break;
    case "deepseek":
      models = [
        { id: "deepseek-chat", label: "DeepSeek Chat", ownedBy: "DeepSeek" },
        { id: "deepseek-reasoner", label: "DeepSeek Reasoner", ownedBy: "DeepSeek" },
      ];
      break;
    case "openrouter":
      models = [
        { id: "google/gemini-2.5-flash", label: "Gemini 2.5 Flash", ownedBy: "Google" },
        { id: "anthropic/claude-3.5-haiku", label: "Claude 3.5 Haiku", ownedBy: "Anthropic" },
        { id: "openai/gpt-4.1-mini", label: "GPT-4.1 Mini", ownedBy: "OpenAI" },
      ];
      break;
    case "openai":
      models = [
        { id: "gpt-4.1-mini", label: "GPT-4.1 Mini", ownedBy: "OpenAI" },
        { id: "gpt-4.1-nano", label: "GPT-4.1 Nano", ownedBy: "OpenAI" },
        { id: "gpt-4o-mini", label: "GPT-4o Mini", ownedBy: "OpenAI" },
      ];
      break;
    case "ollama":
      models = [
        { id: "qwen2.5:7b", label: "Qwen 2.5 7B", ownedBy: "local" },
        { id: "llama3.2:3b", label: "Llama 3.2 3B", ownedBy: "local" },
      ];
      break;
    default:
      if (ai.provider === "gemini") {
        models = [
          { id: "gemini-2.5-flash", label: "Gemini 2.5 Flash", ownedBy: "Google" },
          { id: "gemini-2.5-pro", label: "Gemini 2.5 Pro", ownedBy: "Google" },
        ];
      } else if (ai.provider === "ollama") {
        models = [
          { id: "qwen2.5:7b", label: "Qwen 2.5 7B", ownedBy: "local" },
          { id: "llama3.2:3b", label: "Llama 3.2 3B", ownedBy: "local" },
        ];
      } else {
        models = [
          { id: "gpt-4.1-mini", label: "GPT-4.1 Mini", ownedBy: "OpenAI" },
          { id: "gpt-4o-mini", label: "GPT-4o Mini", ownedBy: "OpenAI" },
        ];
      }
      break;
  }

  return { providerLabel, models };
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

function detectMockScriptLang(text: string): string | null {
  if (/[\u3040-\u309F\u30A0-\u30FF]/.test(text)) {
    return "ja";
  }
  if (/[\uAC00-\uD7AF\u1100-\u11FF]/.test(text)) {
    return "ko";
  }
  if (/[\u0600-\u06FF]/.test(text)) {
    return "ar";
  }
  if (/[\u0400-\u04FF]/.test(text)) {
    return "ru";
  }
  if (/[\u0E00-\u0E7F]/.test(text)) {
    return "th";
  }
  if (/[\u4E00-\u9FFF]/.test(text)) {
    return "zh-CN";
  }
  return null;
}

function buildMockTranslation(req: TranslateRequest): TranslateResponse {
  const trimmed = req.text.trim();
  if (trimmed.length === 0) {
    const err: GlissError = {
      code: "EMPTY_INPUT",
      message: "Source text cannot be empty.",
    };
    throw err;
  }
  if (mockState.cancelledReqIds.has(req.reqId)) {
    const err: GlissError = {
      code: "CANCELLED",
      message: "Translation request was cancelled.",
    };
    throw err;
  }

  const reqSource = normalizeLanguageCode(req.sourceLang, true);
  let effectiveTarget =
    normalizeLanguageCode(req.targetLang, false) ??
    (req.direction === "id-en" ? "en" : "id");
  const scriptLang = reqSource === "auto" ? detectMockScriptLang(trimmed) : null;
  const secondary = normalizeLanguageCode(mockState.config.secondaryTargetLang, false) ?? "en";

  if (reqSource === "auto" && scriptLang && scriptLang === effectiveTarget && secondary !== effectiveTarget) {
    effectiveTarget = secondary;
  }

  const providerUsed = resolveProviderLabel(mockState.config.aiProvider);

  if (reqSource !== null && (reqSource !== "en" && reqSource !== "id" && reqSource !== "auto" || effectiveTarget !== "en" && effectiveTarget !== "id")) {
    const resolvedSrc = reqSource === "auto" ? (scriptLang ?? "ja") : reqSource;
    return {
      reqId: req.reqId,
      translatedText:
        effectiveTarget === "en" && req.tone === "formal"
          ? `[Formal EN]: ${trimmed}`
          : `[${effectiveTarget.toUpperCase()} Translation]: ${trimmed}`,
      detectedSourceLang: resolvedSrc,
      effectiveTargetLang: effectiveTarget,
      providerUsed,
      usedFallback: false,
    };
  }

  if (req.direction === "en-id" && effectiveTarget === "id") {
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
        detectedSourceLang: scriptLang ?? "en",
        effectiveTargetLang: "id",
        providerUsed,
        usedFallback: false,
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
        detectedSourceLang: scriptLang ?? "en",
        effectiveTargetLang: "id",
        phonetic: matchedEntry.phonetic,
        partOfSpeech: matchedEntry.pos,
        lexicon: singleWord
          ? {
              romanization: matchedEntry.phonetic || "/mock/",
              definition: `Concise meaning for ${matchedEntry.term}.`,
              synonyms: [matchedEntry.term, "proviso", "caution"],
              example: `Always read every ${matchedEntry.term} before shipping.`,
            }
          : undefined,
        providerUsed,
        usedFallback: false,
      };
    }

    return {
      reqId: req.reqId,
      translatedText: `[ID Translation]: ${trimmed}`,
      detectedDirection: "en-id",
      detectedSourceLang: scriptLang ?? "en",
      effectiveTargetLang: "id",
      phonetic: singleWord ? "/mock/" : undefined,
      partOfSpeech: singleWord ? "noun" : undefined,
      lexicon: singleWord
        ? {
            romanization: "/mock/",
            definition: `Mock lexicon definition for ${trimmed}.`,
            synonyms: ["term", "expression"],
            example: `Example usage of ${trimmed} in a clean sentence.`,
          }
        : undefined,
      providerUsed,
      usedFallback: false,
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
      detectedSourceLang: scriptLang ?? "id",
      effectiveTargetLang: "en",
      providerUsed,
      usedFallback: false,
    };
  }

  return {
    reqId: req.reqId,
    translatedText: req.tone === "formal" ? `[Formal EN]: ${trimmed}` : `[Casual EN]: ${trimmed}`,
    detectedDirection: "id-en",
    detectedSourceLang: scriptLang ?? "id",
    effectiveTargetLang: "en",
    providerUsed,
    usedFallback: false,
  };
}

function mockSaveWord(
  term: string,
  meaning: string,
  phonetic?: string,
  pos?: string,
  sourceLang?: string,
  targetLang?: string,
  exampleSentence?: string,
): WordEntry {
  const cleanedTerm = truncateCodepoints(term.trim(), MAX_WORDBOOK_TERM_CHARS);
  const cleanedMeaning = meaning.trim();
  if (cleanedTerm.length === 0 || cleanedMeaning.length === 0) {
    const err: GlissError = {
      code: "INVALID_INPUT",
      message: "Term and meaning are required.",
    };
    throw err;
  }

  const resolvedSrc = normalizeLanguageCode(sourceLang, false) ?? "en";
  const resolvedTgt = normalizeLanguageCode(targetLang, false) ?? "id";
  const cleanedExample = exampleSentence?.trim() ?? "";
  const lower = cleanedTerm.toLowerCase();
  const existingIdx = mockState.words.findIndex(
    (w) =>
      w.term.toLowerCase() === lower &&
      (w.sourceLang ?? "en") === resolvedSrc &&
      (w.targetLang ?? "id") === resolvedTgt,
  );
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
      sourceLang: resolvedSrc,
      targetLang: resolvedTgt,
      reviewCount: existing.reviewCount ?? 0,
      easeLevel: existing.easeLevel ?? 0,
      nextReviewDate: existing.nextReviewDate ?? "",
      lastReviewedEpoch: existing.lastReviewedEpoch ?? 0,
      exampleSentence: cleanedExample !== "" ? cleanedExample : (existing.exampleSentence ?? ""),
      notes: existing.notes ?? "",
      tags: existing.tags ?? "",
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
    sourceLang: resolvedSrc,
    targetLang: resolvedTgt,
    reviewCount: 0,
    easeLevel: 0,
    nextReviewDate: "",
    lastReviewedEpoch: 0,
    exampleSentence: cleanedExample,
  };
  mockState.words.unshift(created);
  return { ...created };
}

const SRS_INTERVALS_DAYS = [1, 3, 7, 14, 30, 60] as const;

function localIsoDateOffset(daysAhead: number): string {
  const now = new Date();
  const target = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate() + Math.max(0, daysAhead),
  );
  const y = target.getFullYear();
  const m = String(target.getMonth() + 1).padStart(2, "0");
  const d = String(target.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

function mockGetDueReviewCards(limit = 20): DueReviewPayload {
  const today = localIsoDateOffset(0);
  const due = mockState.words.filter((entry) => {
    const nextDate = entry.nextReviewDate ?? "";
    return nextDate === "" || nextDate <= today;
  });
  const clamped = Math.max(1, Math.min(MAX_WORDBOOK_PAGE_SIZE, Math.floor(limit)));
  return {
    items: due.slice(0, clamped).map((entry) => ({ ...entry })),
    dueCount: due.length,
  };
}

function mockSubmitWordReview(id: number, rating: ReviewRating): WordEntry {
  if (!Number.isInteger(id) || id <= 0) {
    const err: GlissError = {
      code: "INVALID_INPUT",
      message: `Word id ${id} is not valid.`,
    };
    throw err;
  }
  const idx = mockState.words.findIndex((entry) => entry.id === id);
  if (idx < 0) {
    const err: GlissError = {
      code: "NOT_FOUND",
      message: `Word entry ${id} was not found.`,
    };
    throw err;
  }
  const current = mockState.words[idx];
  const curEase = Math.max(0, Math.min(5, current.easeLevel ?? 0));
  let nextEase = 0;
  let daysAhead = 0;
  if (rating === "good") {
    nextEase = Math.min(5, curEase + 1);
    daysAhead = curEase >= 5 ? 60 : SRS_INTERVALS_DAYS[curEase];
  } else if (rating === "easy") {
    nextEase = Math.min(5, curEase + 2);
    daysAhead = SRS_INTERVALS_DAYS[nextEase];
  }

  const updated: WordEntry = {
    ...current,
    reviewCount: (current.reviewCount ?? 0) + 1,
    easeLevel: nextEase,
    nextReviewDate: localIsoDateOffset(daysAhead),
    lastReviewedEpoch: Math.floor(Date.now() / 1000),
  };
  mockState.words[idx] = updated;
  return { ...updated };
}

function mockQueryWordbook(
  query: string,
  filter: WordbookFilter,
  limit = DEFAULT_WORDBOOK_PAGE_SIZE,
  offset = 0,
  langFilter?: string,
  masteryFilter: MasteryFilter = "all",
  kindFilter: EntryKindFilter = "all",
): WordbookPayload {
  const q = query.trim().toLowerCase();
  const cleanLang = (langFilter ?? "").trim().toLowerCase();
  const today = localIsoDateOffset(0);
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
      if (cleanLang !== "" && cleanLang !== "all" && (entry.sourceLang ?? "en").toLowerCase() !== cleanLang) {
        return false;
      }
      if (kindFilter === "words" && !isWordTerm(entry.term)) {
        return false;
      }
      if (kindFilter === "sentences" && isWordTerm(entry.term)) {
        return false;
      }
      const ease = entry.easeLevel ?? 0;
      if (masteryFilter === "learning" && ease >= 4) {
        return false;
      }
      if (masteryFilter === "mastered" && ease < 4) {
        return false;
      }
      if (masteryFilter === "due") {
        const nextDate = entry.nextReviewDate ?? "";
        if (nextDate !== "" && nextDate > today) {
          return false;
        }
      }
      if (q.length === 0) {
        return true;
      }
      return (
        entry.term.toLowerCase().includes(q) ||
        entry.meaning.toLowerCase().includes(q) ||
        (entry.notes ?? "").toLowerCase().includes(q) ||
        (entry.tags ?? "").toLowerCase().includes(q)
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

function sanitizeMockTsvField(raw: string): string {
  return raw.replace(/\t/g, " ").replace(/\r\n|\r|\n/g, "<br>").trim();
}

function mockListWordbookLanguages(): string[] {
  return Array.from(
    new Set(mockState.words.map((w) => (w.sourceLang ?? "en").trim()).filter(Boolean)),
  ).sort();
}

function mockUpdateWordNotes(id: number, notes: string, tags: string): WordEntry {
  const idx = mockState.words.findIndex((entry) => entry.id === id);
  if (idx < 0) {
    const err: GlissError = {
      code: "NOT_FOUND",
      message: `Word entry ${id} was not found.`,
    };
    throw err;
  }
  const updated: WordEntry = {
    ...mockState.words[idx],
    notes: notes.trim(),
    tags: tags.trim(),
  };
  mockState.words[idx] = updated;
  return { ...updated };
}

function mockGetStudyPulse(): StudyPulse {
  const savedToday = mockState.words.filter((entry) => entry.group === "Today").length;
  const hasTodayActivity =
    savedToday > 0 || mockState.words.some((entry) => (entry.lastReviewedEpoch ?? 0) > 0);
  const hasYesterdayActivity = mockState.words.some((entry) => entry.group === "Yesterday");
  let streakDays = 0;
  if (hasTodayActivity) {
    streakDays = hasYesterdayActivity ? 2 : 1;
  } else if (hasYesterdayActivity) {
    streakDays = 1;
  }
  return { savedToday, streakDays };
}

function mockExportWordbookTsv(): string {
  return mockState.words
    .map((entry) => {
      const extra: string[] = [entry.meaning];
      if ((entry.exampleSentence ?? "").trim() !== "") {
        extra.push(entry.exampleSentence!.trim());
      }
      if ((entry.notes ?? "").trim() !== "") {
        extra.push(entry.notes!.trim());
      }
      return `${sanitizeMockTsvField(entry.term)}\t${sanitizeMockTsvField(extra.join("\n"))}\t${sanitizeMockTsvField(entry.tags ?? "")}`;
    })
    .join("\n");
}

function mockExportWordbookJson(): string {
  return JSON.stringify(
    {
      version: 1,
      items: mockState.words.map((entry) => ({
        term: entry.term,
        meaning: entry.meaning,
        phonetic: entry.phonetic,
        pos: entry.pos,
        sourceLang: entry.sourceLang ?? "en",
        targetLang: entry.targetLang ?? "id",
        exampleSentence: entry.exampleSentence ?? "",
        notes: entry.notes ?? "",
        tags: entry.tags ?? "",
      })),
    },
    null,
    2,
  );
}

function mockImportWordbookJson(rawJson: string): ImportWordbookResult {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawJson);
  } catch {
    const err: GlissError = {
      code: "INVALID_INPUT",
      message: "Invalid Wordbook JSON payload.",
    };
    throw err;
  }
  const rows = Array.isArray(parsed)
    ? parsed
    : typeof parsed === "object" &&
        parsed !== null &&
        Array.isArray((parsed as { items?: unknown }).items)
      ? (parsed as { items: unknown[] }).items
      : null;
  if (rows === null) {
    const err: GlissError = {
      code: "INVALID_INPUT",
      message: "Wordbook JSON must be an array or an object with items.",
    };
    throw err;
  }

  let imported = 0;
  let updated = 0;
  for (const item of rows) {
    if (typeof item !== "object" || item === null) {
      const err: GlissError = {
        code: "INVALID_INPUT",
        message: "Wordbook import entry must be an object.",
      };
      throw err;
    }
    const rec = item as Record<string, unknown>;
    const term = typeof rec.term === "string" ? rec.term.trim() : "";
    const meaning = typeof rec.meaning === "string" ? rec.meaning.trim() : "";
    if (term === "" || meaning === "") {
      const err: GlissError = {
        code: "INVALID_INPUT",
        message: "Imported words must include non-empty term and meaning.",
      };
      throw err;
    }
    const src =
      typeof rec.sourceLang === "string" && rec.sourceLang.trim() !== ""
        ? rec.sourceLang.trim()
        : "en";
    const tgt =
      typeof rec.targetLang === "string" && rec.targetLang.trim() !== ""
        ? rec.targetLang.trim()
        : "id";
    const existingIdx = mockState.words.findIndex(
      (w) =>
        w.term.toLowerCase() === term.toLowerCase() &&
        (w.sourceLang ?? "en").toLowerCase() === src.toLowerCase() &&
        (w.targetLang ?? "id").toLowerCase() === tgt.toLowerCase(),
    );
    const saved = mockSaveWord(
      term,
      meaning,
      typeof rec.phonetic === "string" ? rec.phonetic : undefined,
      typeof rec.pos === "string" ? rec.pos : undefined,
      src,
      tgt,
      typeof rec.exampleSentence === "string" ? rec.exampleSentence : undefined,
    );
    const notes = typeof rec.notes === "string" ? rec.notes : "";
    const tags = typeof rec.tags === "string" ? rec.tags : "";
    if (notes.trim() !== "" || tags.trim() !== "") {
      mockUpdateWordNotes(saved.id, notes, tags);
    }
    if (existingIdx >= 0) {
      updated += 1;
    } else {
      imported += 1;
    }
  }
  return { imported, updated };
}

function mockDeleteWord(id: number): void {
  const idx = mockState.words.findIndex((entry) => entry.id === id);
  if (idx < 0) {
    const err: GlissError = {
      code: "NOT_FOUND",
      message: `Word entry ${id} was not found.`,
    };
    throw err;
  }
  mockState.words.splice(idx, 1);
}

function mockBulkDeleteWords(ids: number[]): number {
  if (ids.length === 0) {
    const err: GlissError = {
      code: "INVALID_INPUT",
      message: "At least one word id is required for bulk deletion.",
    };
    throw err;
  }
  for (const id of ids) {
    if (!Number.isInteger(id) || id <= 0) {
      const err: GlissError = {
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
    throw normalizeGlissError(err);
  }
}

export async function translateText(req: TranslateRequest): Promise<TranslateResponse> {
  if (!isTauriRuntime()) {
    return buildMockTranslation(req);
  }
  return runIpc<TranslateResponse>("translate_text", { req });
}

export async function inspectWord(
  word: string,
  sourceLang?: string,
  targetLang?: string,
): Promise<InspectWordResponse> {
  if (!isTauriRuntime()) {
    const clean = word.trim();
    if (clean.length === 0) {
      const err: GlissError = {
        code: "EMPTY_INPUT",
        message: "Word cannot be empty.",
      };
      throw err;
    }
    const src = normalizeLanguageCode(sourceLang, true) ?? "auto";
    const tgt = normalizeLanguageCode(targetLang, false) ?? "id";
    const matched = mockState.words.find(
      (entry) => entry.term.toLowerCase() === clean.toLowerCase(),
    );
    return {
      word: clean,
      translatedText: matched ? matched.meaning : `[${tgt.toUpperCase()}]: ${clean}`,
      phonetic: matched?.phonetic,
      partOfSpeech: matched?.pos,
      detectedSourceLang: src === "auto" ? "en" : src,
      effectiveTargetLang: tgt,
    };
  }
  return runIpc<InspectWordResponse>("inspect_word", {
    word,
    sourceLang: sourceLang ?? null,
    targetLang: targetLang ?? null,
  });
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
      const err: GlissError = {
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
  sourceLang?: string,
  targetLang?: string,
  exampleSentence?: string,
): Promise<WordEntry> {
  if (!isTauriRuntime()) {
    return mockSaveWord(
      term,
      meaning,
      phonetic,
      pos,
      sourceLang,
      targetLang,
      exampleSentence,
    );
  }
  return runIpc<WordEntry>("save_word", {
    term,
    meaning,
    phonetic: phonetic ?? null,
    pos: pos ?? null,
    sourceLang: sourceLang ?? null,
    targetLang: targetLang ?? null,
    exampleSentence: exampleSentence ?? null,
  });
}

export async function queryWordbook(
  query: string,
  filter: WordbookFilter,
  limit = DEFAULT_WORDBOOK_PAGE_SIZE,
  offset = 0,
  langFilter?: string,
  masteryFilter: MasteryFilter = "all",
  kindFilter: EntryKindFilter = "all",
): Promise<WordbookPayload> {
  if (!isTauriRuntime()) {
    return mockQueryWordbook(query, filter, limit, offset, langFilter, masteryFilter, kindFilter);
  }
  const args: Record<string, unknown> = { query, filter, limit, offset };
  if (langFilter !== undefined && langFilter !== "") {
    args.langFilter = langFilter;
  }
  if (masteryFilter !== "all") {
    args.masteryFilter = masteryFilter;
  }
  if (kindFilter !== "all") {
    args.kindFilter = kindFilter;
  }
  return runIpc<WordbookPayload>("query_wordbook", args);
}

export async function listWordbookLanguages(): Promise<string[]> {
  if (!isTauriRuntime()) {
    return mockListWordbookLanguages();
  }
  return runIpc<string[]>("list_wordbook_languages");
}

export async function updateWordNotes(
  id: number,
  notes: string,
  tags: string,
): Promise<WordEntry> {
  if (!isTauriRuntime()) {
    return mockUpdateWordNotes(id, notes, tags);
  }
  return runIpc<WordEntry>("update_word_notes", { id, notes, tags });
}

export async function getStudyPulse(): Promise<StudyPulse> {
  if (!isTauriRuntime()) {
    return mockGetStudyPulse();
  }
  return runIpc<StudyPulse>("get_study_pulse");
}

export async function exportWordbookTsv(): Promise<string> {
  if (!isTauriRuntime()) {
    return mockExportWordbookTsv();
  }
  return runIpc<string>("export_wordbook_tsv");
}

export async function exportWordbookJson(): Promise<string> {
  if (!isTauriRuntime()) {
    return mockExportWordbookJson();
  }
  return runIpc<string>("export_wordbook_json");
}

export async function importWordbookJson(json: string): Promise<ImportWordbookResult> {
  if (!isTauriRuntime()) {
    return mockImportWordbookJson(json);
  }
  return runIpc<ImportWordbookResult>("import_wordbook_json", { json });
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

export async function getDueReviewCards(limit = 20): Promise<DueReviewPayload> {
  if (!isTauriRuntime()) {
    return mockGetDueReviewCards(limit);
  }
  return runIpc<DueReviewPayload>("get_due_review_cards", { limit });
}

export async function submitWordReview(
  id: number,
  rating: ReviewRating,
): Promise<WordEntry> {
  if (!isTauriRuntime()) {
    return mockSubmitWordReview(id, rating);
  }
  return runIpc<WordEntry>("submit_word_review", { id, rating });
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

export async function listOcrLanguages(): Promise<OcrLanguageInfo[]> {
  if (!isTauriRuntime()) {
    return [
      { tag: "en-US", displayName: "English (United States)" },
      { tag: "id-ID", displayName: "Indonesian (Indonesia)" },
      { tag: "ja-JP", displayName: "Japanese (Japan)" },
    ];
  }
  return runIpc<OcrLanguageInfo[]>("list_ocr_languages");
}

export async function getConfig(): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    const keyId = resolveMockProviderKeyId(mockState.config.aiProvider);
    mockState.config.aiProvider.hasApiKey = Boolean(mockState.apiKeys[keyId]);
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("get_config");
}

export async function saveConfig(config: AppConfig): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    const cloned = structuredClone(config);
    cloned.edgeDock.yRatio = clampDockYRatio(cloned.edgeDock.yRatio);
    cloned.aiProvider.fallbackToGtx = cloned.aiProvider.fallbackToGtx ?? true;
    const keyId = resolveMockProviderKeyId(cloned.aiProvider);
    const trimmedKey = cloned.aiProvider.apiKey.trim();
    if (trimmedKey.length > 0) {
      mockState.apiKeys[keyId] = trimmedKey;
    }
    cloned.aiProvider.apiKey = "";
    cloned.aiProvider.hasApiKey = Boolean(mockState.apiKeys[keyId]);
    mockState.config = cloned;
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("save_config", { config });
}

export async function listProviderModels(): Promise<ProviderModelsResult> {
  if (!isTauriRuntime()) {
    return buildMockProviderModels(mockState.config.aiProvider);
  }
  return runIpc<ProviderModelsResult>("list_provider_models");
}

export async function testAiProvider(): Promise<ProviderTestResult> {
  if (!isTauriRuntime()) {
    const ai = mockState.config.aiProvider;
    return {
      providerLabel: resolveProviderLabel(ai),
      model: ai.provider === "gtx" || ai.provider === "deepl" ? "" : ai.model,
      latencyMs: 142,
      sampleOutput: "Halo dunia",
    };
  }
  return runIpc<ProviderTestResult>("test_ai_provider");
}

export async function setApiKey(apiKey: string): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    const trimmed = apiKey.trim();
    if (trimmed.length === 0) {
      const err: GlissError = {
        code: "EMPTY_INPUT",
        message: "API key cannot be empty.",
      };
      throw err;
    }
    const keyId = resolveMockProviderKeyId(mockState.config.aiProvider);
    mockState.apiKeys[keyId] = trimmed;
    mockState.config.aiProvider.apiKey = "";
    mockState.config.aiProvider.hasApiKey = true;
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("set_api_key", { apiKey });
}

export async function clearApiKey(): Promise<AppConfig> {
  if (!isTauriRuntime()) {
    const keyId = resolveMockProviderKeyId(mockState.config.aiProvider);
    delete mockState.apiKeys[keyId];
    mockState.config.aiProvider.apiKey = "";
    mockState.config.aiProvider.hasApiKey = false;
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("clear_api_key");
}

export async function patchTranslatePreferences(
  partial: TranslatePreferencePatch,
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
    if (partial.sourceLang !== undefined) {
      mockState.config.sourceLang = partial.sourceLang;
    }
    if (partial.targetLang !== undefined) {
      mockState.config.targetLang = partial.targetLang;
    }
    if (partial.secondaryTargetLang !== undefined) {
      mockState.config.secondaryTargetLang = partial.secondaryTargetLang;
    }
    if (partial.recentLanguages !== undefined) {
      mockState.config.recentLanguages = [...partial.recentLanguages];
    }
    return structuredClone(mockState.config);
  }
  return runIpc<AppConfig>("patch_translate_preferences", {
    techSafe: partial.techSafe ?? null,
    defaultDirection: partial.defaultDirection ?? null,
    defaultTone: partial.defaultTone ?? null,
    sourceLang: partial.sourceLang ?? null,
    targetLang: partial.targetLang ?? null,
    secondaryTargetLang: partial.secondaryTargetLang ?? null,
    recentLanguages: partial.recentLanguages ?? null,
  });
}
