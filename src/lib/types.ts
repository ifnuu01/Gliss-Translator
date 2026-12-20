export type Direction = "en-id" | "id-en";

export type ReplyTone = "casual" | "formal";

export type DockSide = "left" | "right";

export type WordbookFilter = "all" | "today";
export type MasteryFilter = "all" | "learning" | "mastered" | "due";
export type EntryKindFilter = "all" | "words" | "sentences";

/** Mirrors `gliss_core::wordbook::is_word_term` for consistent client-side classification. */
export function isWordTerm(term: string): boolean {
  const t = term.trim();
  if (t.length === 0 || t.includes("\n") || /[.!?。！？]$/.test(t) || Array.from(t).length > 40) {
    return false;
  }
  const words = t.split(/\s+/).filter(Boolean);
  if (words.length === 0 || words.length > 3) {
    return false;
  }
  if (words.length === 1 && /[\u3040-\u30FF\u4E00-\u9FFF\uAC00-\uD7AF]/.test(t)) {
    return Array.from(t).length <= 12;
  }
  return true;
}

export type DateBucket = "Today" | "Yesterday" | "Earlier";

export type ReviewRating = "again" | "good" | "easy";

export type ThemeMode = "dark" | "light";

export type TranslationProvider =
  | "gtx"
  | "openai-compatible"
  | "gemini"
  | "ollama"
  | "deepl";

export interface TranslateRequest {
  reqId: number;
  text: string;
  direction: Direction;
  techSafe: boolean;
  tone: ReplyTone;
  directionLocked?: boolean;
  sourceLang?: string;
  targetLang?: string;
}

export interface LexiconInfo {
  romanization?: string;
  definition?: string;
  synonyms: string[];
  example?: string;
}

export interface TranslateResponse {
  reqId: number;
  translatedText: string;
  detectedDirection?: Direction;
  detectedSourceLang?: string;
  effectiveTargetLang?: string;
  phonetic?: string;
  partOfSpeech?: string;
  lexicon?: LexiconInfo;
  providerUsed?: string;
  usedFallback?: boolean;
}

export interface WordEntry {
  id: number;
  term: string;
  phonetic: string;
  pos: string;
  meaning: string;
  group: DateBucket;
  dateLabel: string;
  sourceLang?: string;
  targetLang?: string;
  reviewCount?: number;
  easeLevel?: number;
  nextReviewDate?: string;
  lastReviewedEpoch?: number;
  exampleSentence?: string;
  notes?: string;
  tags?: string;
}

export interface StudyPulse {
  savedToday: number;
  streakDays: number;
}

export interface ImportWordbookResult {
  imported: number;
  updated: number;
}

export interface DueReviewPayload {
  items: WordEntry[];
  dueCount: number;
}

export interface OcrLanguageInfo {
  tag: string;
  displayName: string;
}

export interface TranslatePreferencePatch {
  techSafe?: boolean;
  defaultDirection?: Direction;
  defaultTone?: ReplyTone;
  sourceLang?: string;
  targetLang?: string;
  secondaryTargetLang?: string;
  recentLanguages?: string[];
}

export interface WordbookPayload {
  items: WordEntry[];
  totalCount: number;
  hasMore?: boolean;
}

export interface EdgeDockConfig {
  enabled: boolean;
  side: DockSide;
  yRatio: number;
  idleEdgePeek: boolean;
}

export interface ShortcutConfig {
  translateSelection: string;
  openWordbook: string;
  snapOcr: string;
}

export interface AiProviderConfig {
  provider: TranslationProvider;
  endpoint: string;
  model: string;
  apiKey: string;
  hasApiKey?: boolean;
  fallbackToGtx?: boolean;
}

export interface ProviderTestResult {
  providerLabel: string;
  model: string;
  latencyMs: number;
  sampleOutput: string;
}

export interface ProviderModelInfo {
  id: string;
  label: string;
  ownedBy?: string;
}

export interface ProviderModelsResult {
  providerLabel: string;
  models: ProviderModelInfo[];
}

export interface GlossaryRule {
  term: string;
  replacement: string;
}

export interface InspectWordResponse {
  word: string;
  translatedText: string;
  phonetic?: string;
  partOfSpeech?: string;
  detectedSourceLang?: string;
  effectiveTargetLang?: string;
}

export interface AppConfig {
  openAtLogin: boolean;
  theme: ThemeMode;
  techSafe: boolean;
  defaultDirection: Direction;
  defaultTone: ReplyTone;
  sourceLang?: string;
  targetLang?: string;
  secondaryTargetLang?: string;
  recentLanguages?: string[];
  ocrLanguage?: string;
  selectionPillEnabled: boolean;
  edgeDock: EdgeDockConfig;
  shortcuts: ShortcutConfig;
  aiProvider: AiProviderConfig;
  customGlossary?: GlossaryRule[];
}

export type GlissErrorCode =
  | "EMPTY_INPUT"
  | "INVALID_INPUT"
  | "CANCELLED"
  | "ELEVATED_WINDOW_RESTRICTED"
  | "NOT_FOUND"
  | "NETWORK"
  | "DATABASE"
  | "CONFIG"
  | "PLATFORM"
  | "OCR_CANCELLED"
  | "INTERNAL";

export interface GlissError {
  code: GlissErrorCode;
  message: string;
}

export function createDefaultConfig(): AppConfig {
  return {
    openAtLogin: false,
    theme: "dark",
    techSafe: true,
    defaultDirection: "en-id",
    defaultTone: "casual",
    sourceLang: "auto",
    targetLang: "id",
    secondaryTargetLang: "en",
    recentLanguages: ["en", "id", "ja"],
    ocrLanguage: "auto",
    selectionPillEnabled: true,
    edgeDock: {
      enabled: true,
      side: "right",
      yRatio: 0.56,
      idleEdgePeek: false,
    },
    shortcuts: {
      translateSelection: "Alt+Q",
      openWordbook: "Alt+W",
      snapOcr: "Alt+Shift+Q",
    },
    aiProvider: {
      provider: "gtx",
      endpoint: "",
      model: "",
      apiKey: "",
      hasApiKey: false,
      fallbackToGtx: true,
    },
    customGlossary: [],
  };
}

export const DEFAULT_APP_CONFIG: AppConfig = createDefaultConfig();
