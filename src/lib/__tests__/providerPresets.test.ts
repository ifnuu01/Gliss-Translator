import { describe, expect, it } from "vitest";
import {
  PROVIDER_PRESETS,
  detectActivePresetId,
  resolveProviderLabel,
} from "../providerPresets";
import { createDefaultConfig } from "../types";

describe("providerPresets", () => {
  it("defines all 8 presets with exact provider, endpoint, model, and badge metadata", () => {
    expect(PROVIDER_PRESETS).toEqual([
      {
        id: "deepl",
        name: "DeepL",
        provider: "deepl",
        endpoint: "https://api-free.deepl.com/v2/translate",
        model: "",
        badge: "Free 500k/mo",
      },
      {
        id: "groq",
        name: "Groq",
        provider: "openai-compatible",
        endpoint: "https://api.groq.com/openai/v1",
        model: "llama-3.3-70b-versatile",
        badge: "Ultra-Fast",
      },
      {
        id: "gemini",
        name: "Gemini",
        provider: "gemini",
        endpoint: "https://generativelanguage.googleapis.com",
        model: "gemini-2.5-flash",
        badge: "Free Tier",
      },
      {
        id: "deepseek",
        name: "DeepSeek",
        provider: "openai-compatible",
        endpoint: "https://api.deepseek.com/v1",
        model: "deepseek-chat",
        badge: "Sharp",
      },
      {
        id: "openrouter",
        name: "OpenRouter",
        provider: "openai-compatible",
        endpoint: "https://openrouter.ai/api/v1",
        model: "google/gemini-2.5-flash",
        badge: "Multi-Model",
      },
      {
        id: "openai",
        name: "OpenAI",
        provider: "openai-compatible",
        endpoint: "https://api.openai.com/v1",
        model: "gpt-4o-mini",
        badge: "Standard",
      },
      {
        id: "ollama",
        name: "Ollama",
        provider: "ollama",
        endpoint: "http://localhost:11434",
        model: "qwen2.5:7b",
        badge: "Offline",
      },
      {
        id: "gtx",
        name: "Google GTX",
        provider: "gtx",
        endpoint: "",
        model: "",
        badge: "No Key",
      },
    ]);
  });

  it("detects every preset accurately including trailing slashes and official alternate endpoints", () => {
    const base = createDefaultConfig().aiProvider;
    expect(detectActivePresetId(base)).toBe("gtx");

    for (const preset of PROVIDER_PRESETS) {
      expect(
        detectActivePresetId({
          ...base,
          provider: preset.provider,
          endpoint: preset.endpoint,
          model: preset.model,
        }),
      ).toBe(preset.id);

      if (preset.endpoint !== "") {
        expect(
          detectActivePresetId({
            ...base,
            provider: preset.provider,
            endpoint: `${preset.endpoint}///`,
            model: preset.model,
          }),
        ).toBe(preset.id);
      }
    }

    expect(
      detectActivePresetId({
        ...base,
        provider: "deepl",
        endpoint: "https://api.deepl.com/v2/translate",
      }),
    ).toBe("deepl");
    expect(
      detectActivePresetId({
        ...base,
        provider: "deepl",
        endpoint: "",
      }),
    ).toBe("deepl");
    expect(
      detectActivePresetId({
        ...base,
        provider: "gemini",
        endpoint: "https://generativelanguage.googleapis.com/v1beta",
      }),
    ).toBe("gemini");
    expect(
      detectActivePresetId({
        ...base,
        provider: "ollama",
        endpoint: "http://127.0.0.1:11434",
      }),
    ).toBe("ollama");
  });

  it("returns null safely for custom endpoints and provides sensible fallback labels", () => {
    const base = createDefaultConfig().aiProvider;

    const customOpenAi = {
      ...base,
      provider: "openai-compatible" as const,
      endpoint: "https://llm.internal.example/v1",
    };
    expect(detectActivePresetId(customOpenAi)).toBeNull();
    expect(resolveProviderLabel(customOpenAi)).toBe("OpenAI-Compatible");

    const customDeepL = {
      ...base,
      provider: "deepl" as const,
      endpoint: "https://deepl-proxy.example/v2/translate",
    };
    expect(detectActivePresetId(customDeepL)).toBeNull();
    expect(resolveProviderLabel(customDeepL)).toBe("DeepL");

    const customGemini = {
      ...base,
      provider: "gemini" as const,
      endpoint: "https://gemini-proxy.example",
    };
    expect(detectActivePresetId(customGemini)).toBeNull();
    expect(resolveProviderLabel(customGemini)).toBe("Gemini");

    const customOllama = {
      ...base,
      provider: "ollama" as const,
      endpoint: "http://192.168.1.25:11434",
    };
    expect(detectActivePresetId(customOllama)).toBeNull();
    expect(resolveProviderLabel(customOllama)).toBe("Ollama");
  });
});
