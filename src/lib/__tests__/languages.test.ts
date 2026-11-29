import { describe, expect, it } from "vitest";
import {
  SUPPORTED_LANGUAGES,
  filterLanguages,
  formatHeaderLanguageTitle,
  getLanguageName,
  getLanguageShortCode,
  getTtsLangTag,
  isRtlLanguage,
  normalizeLanguageCode,
  pushRecentLanguage,
} from "../languages";

describe("languages catalog helpers", () => {
  it("contains 18 curated languages and normalizes aliases cleanly", () => {
    expect(SUPPORTED_LANGUAGES).toHaveLength(18);
    expect(normalizeLanguageCode("zh_HANS", true)).toBe("zh-CN");
    expect(normalizeLanguageCode("zh-hant", false)).toBe("zh-TW");
    expect(normalizeLanguageCode("en-US", false)).toBe("en");
    expect(normalizeLanguageCode("auto", false)).toBeNull();
    expect(normalizeLanguageCode("auto", true)).toBe("auto");
    expect(getLanguageName("ja")).toBe("Japanese");
    expect(getLanguageShortCode("zh-CN")).toBe("ZH");
    expect(getTtsLangTag("ja")).toBe("ja-JP");
    expect(isRtlLanguage("ar")).toBe(true);
    expect(isRtlLanguage("en")).toBe(false);
  });

  it("filters target vs source languages, caps recent list, and preserves EN/ID titles", () => {
    expect(filterLanguages("japan", false).map((l) => l.code)).toEqual(["ja"]);
    expect(filterLanguages("auto", false)).toEqual([]);
    expect(filterLanguages("auto", true).map((l) => l.code)).toEqual(["auto"]);

    expect(pushRecentLanguage(["en", "id", "ja", "fr", "es", "de"], "ko")).toEqual([
      "ko",
      "en",
      "id",
      "ja",
      "fr",
      "es",
    ]);

    expect(
      formatHeaderLanguageTitle({
        sourceLang: "auto",
        targetLang: "id",
        fallbackDirection: "en-id",
      }),
    ).toBe("English to Indonesian");

    expect(
      formatHeaderLanguageTitle({
        sourceLang: "auto",
        targetLang: "id",
        detectedSourceLang: "ja",
        effectiveTargetLang: "id",
        fallbackDirection: "en-id",
      }),
    ).toBe("Japanese to Indonesian");
  });
});
