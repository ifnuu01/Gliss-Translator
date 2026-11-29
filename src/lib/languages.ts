import type { Direction } from "./types";

export interface LanguageOption {
  code: string;
  name: string;
  nativeName: string;
  shortCode: string;
  ttsLang: string;
  rtl: boolean;
  allowAsTarget: boolean;
}

export const DEFAULT_RECENT_LANGUAGES: readonly string[] = ["en", "id", "ja"] as const;
export const MAX_RECENT_LANGUAGES = 6;

export const SUPPORTED_LANGUAGES: readonly LanguageOption[] = [
  {
    code: "auto",
    name: "Auto Detect",
    nativeName: "Detect language",
    shortCode: "AUTO",
    ttsLang: "en-US",
    rtl: false,
    allowAsTarget: false,
  },
  {
    code: "en",
    name: "English",
    nativeName: "English",
    shortCode: "EN",
    ttsLang: "en-US",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "id",
    name: "Indonesian",
    nativeName: "Bahasa Indonesia",
    shortCode: "ID",
    ttsLang: "id-ID",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "ja",
    name: "Japanese",
    nativeName: "日本語",
    shortCode: "JA",
    ttsLang: "ja-JP",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "ko",
    name: "Korean",
    nativeName: "한국어",
    shortCode: "KO",
    ttsLang: "ko-KR",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "zh-CN",
    name: "Chinese (Simplified)",
    nativeName: "简体中文",
    shortCode: "ZH",
    ttsLang: "zh-CN",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "zh-TW",
    name: "Chinese (Traditional)",
    nativeName: "繁體中文",
    shortCode: "ZH-TW",
    ttsLang: "zh-TW",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "es",
    name: "Spanish",
    nativeName: "Espanol",
    shortCode: "ES",
    ttsLang: "es-ES",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "fr",
    name: "French",
    nativeName: "Francais",
    shortCode: "FR",
    ttsLang: "fr-FR",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "de",
    name: "German",
    nativeName: "Deutsch",
    shortCode: "DE",
    ttsLang: "de-DE",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "ar",
    name: "Arabic",
    nativeName: "العربية",
    shortCode: "AR",
    ttsLang: "ar-SA",
    rtl: true,
    allowAsTarget: true,
  },
  {
    code: "ru",
    name: "Russian",
    nativeName: "Русский",
    shortCode: "RU",
    ttsLang: "ru-RU",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "pt",
    name: "Portuguese",
    nativeName: "Portugues",
    shortCode: "PT",
    ttsLang: "pt-BR",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "th",
    name: "Thai",
    nativeName: "ไทย",
    shortCode: "TH",
    ttsLang: "th-TH",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "vi",
    name: "Vietnamese",
    nativeName: "Tieng Viet",
    shortCode: "VI",
    ttsLang: "vi-VN",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "nl",
    name: "Dutch",
    nativeName: "Nederlands",
    shortCode: "NL",
    ttsLang: "nl-NL",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "it",
    name: "Italian",
    nativeName: "Italiano",
    shortCode: "IT",
    ttsLang: "it-IT",
    rtl: false,
    allowAsTarget: true,
  },
  {
    code: "hi",
    name: "Hindi",
    nativeName: "हिन्दी",
    shortCode: "HI",
    ttsLang: "hi-IN",
    rtl: false,
    allowAsTarget: true,
  },
] as const;

export const TARGET_LANGUAGES: readonly LanguageOption[] = SUPPORTED_LANGUAGES.filter(
  (lang) => lang.allowAsTarget,
);

const LANGUAGE_MAP: ReadonlyMap<string, LanguageOption> = new Map(
  SUPPORTED_LANGUAGES.map((lang) => [lang.code, lang]),
);

export function normalizeLanguageCode(raw: string | undefined, allowAuto = true): string | null {
  if (!raw) {
    return null;
  }
  const trimmed = raw.trim().replace(/_/g, "-");
  if (trimmed.length === 0) {
    return null;
  }
  const lower = trimmed.toLowerCase();
  if (lower === "auto") {
    return allowAuto ? "auto" : null;
  }
  if (lower === "in") {
    return "id";
  }
  if (lower === "zh" || lower === "zh-cn" || lower === "zh-hans" || lower === "zh-sg") {
    return "zh-CN";
  }
  if (lower === "zh-tw" || lower === "zh-hant" || lower === "zh-hk" || lower === "zh-mo") {
    return "zh-TW";
  }

  const base = lower.split("-")[0] === "in" ? "id" : lower.split("-")[0];
  const candidate = base === "zh" ? "zh-CN" : base;
  const opt = LANGUAGE_MAP.get(candidate);
  if (!opt) {
    return null;
  }
  if (!allowAuto && !opt.allowAsTarget) {
    return null;
  }
  return opt.code;
}

export function getLanguageOption(code: string | undefined): LanguageOption | undefined {
  const normalized = normalizeLanguageCode(code, true);
  return normalized ? LANGUAGE_MAP.get(normalized) : undefined;
}

export function getLanguageName(code: string | undefined): string {
  return getLanguageOption(code)?.name ?? (code?.trim().toUpperCase() || "Unknown");
}

export function getLanguageShortCode(code: string | undefined): string {
  return getLanguageOption(code)?.shortCode ?? (code?.trim().toUpperCase() || "EN");
}

export function getTtsLangTag(code: string | undefined): string {
  return getLanguageOption(code)?.ttsLang ?? "en-US";
}

export function isRtlLanguage(code: string | undefined): boolean {
  return getLanguageOption(code)?.rtl ?? false;
}

export function filterLanguages(query: string, includeAuto: boolean): LanguageOption[] {
  const pool = includeAuto ? SUPPORTED_LANGUAGES : TARGET_LANGUAGES;
  const q = query.trim().toLowerCase();
  if (q.length === 0) {
    return [...pool];
  }
  return pool.filter(
    (lang) =>
      lang.name.toLowerCase().includes(q) ||
      lang.nativeName.toLowerCase().includes(q) ||
      lang.code.toLowerCase().includes(q) ||
      lang.shortCode.toLowerCase().includes(q),
  );
}

export function pushRecentLanguage(recent: readonly string[], code: string): string[] {
  const normalized = normalizeLanguageCode(code, false);
  if (!normalized) {
    return [...recent];
  }
  const deduped = [normalized];
  for (const existing of recent) {
    const item = normalizeLanguageCode(existing, false);
    if (item && !deduped.includes(item)) {
      deduped.push(item);
      if (deduped.length >= MAX_RECENT_LANGUAGES) {
        break;
      }
    }
  }
  return deduped;
}

export function formatHeaderLanguageTitle(params: {
  sourceLang: string;
  targetLang: string;
  detectedSourceLang?: string;
  effectiveTargetLang?: string;
  fallbackDirection: Direction;
}): string {
  const effTarget = normalizeLanguageCode(params.effectiveTargetLang, false) ?? params.targetLang;
  if (params.sourceLang === "auto") {
    if (params.detectedSourceLang && params.detectedSourceLang !== "auto") {
      return `${getLanguageName(params.detectedSourceLang)} to ${getLanguageName(effTarget)}`;
    }
    if (effTarget === "id") {
      return params.fallbackDirection === "id-en"
        ? "Indonesian to English"
        : "English to Indonesian";
    }
    return `Auto Detect to ${getLanguageName(effTarget)}`;
  }
  return `${getLanguageName(params.sourceLang)} to ${getLanguageName(effTarget)}`;
}
