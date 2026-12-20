import type { AiProviderConfig, TranslationProvider } from "./types";

export interface ProviderPreset {
  id: string;
  name: string;
  provider: TranslationProvider;
  endpoint: string;
  badge: string;
}

export const PROVIDER_PRESETS: readonly ProviderPreset[] = [
  {
    id: "deepl",
    name: "DeepL",
    provider: "deepl",
    endpoint: "",
    badge: "Free 500k/mo",
  },
  {
    id: "groq",
    name: "Groq",
    provider: "openai-compatible",
    endpoint: "https://api.groq.com/openai/v1",
    badge: "Ultra-Fast",
  },
  {
    id: "gemini",
    name: "Gemini",
    provider: "gemini",
    endpoint: "https://generativelanguage.googleapis.com",
    badge: "Free Tier",
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    provider: "openai-compatible",
    endpoint: "https://api.deepseek.com/v1",
    badge: "Sharp",
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    provider: "openai-compatible",
    endpoint: "https://openrouter.ai/api/v1",
    badge: "Multi-Model",
  },
  {
    id: "openai",
    name: "OpenAI",
    provider: "openai-compatible",
    endpoint: "https://api.openai.com/v1",
    badge: "Standard",
  },
  {
    id: "ollama",
    name: "Ollama",
    provider: "ollama",
    endpoint: "http://localhost:11434",
    badge: "Offline",
  },
  {
    id: "gtx",
    name: "Google GTX",
    provider: "gtx",
    endpoint: "",
    badge: "No Key",
  },
] as const;

export function canListModelsWithoutApiKey(cfg: AiProviderConfig): boolean {
  if (cfg.provider === "ollama") {
    return true;
  }
  if (cfg.provider !== "openai-compatible") {
    return false;
  }
  const trimmed = cfg.endpoint.trim();
  if (trimmed.length === 0) {
    return false;
  }
  try {
    const parsed = new URL(trimmed);
    const host = parsed.hostname.toLowerCase();
    return (
      host === "openrouter.ai" ||
      host.endsWith(".openrouter.ai") ||
      host === "localhost" ||
      host === "127.0.0.1"
    );
  } catch {
    return false;
  }
}

function normalizeEndpoint(raw?: string): string {
  return (raw ?? "").trim().replace(/\/+$/, "").toLowerCase();
}

export function detectActivePresetId(cfg: AiProviderConfig): string | null {
  const endpoint = normalizeEndpoint(cfg.endpoint);

  switch (cfg.provider) {
    case "gtx":
      return "gtx";
    case "deepl":
      if (
        endpoint === "" ||
        endpoint === "https://api-free.deepl.com/v2/translate" ||
        endpoint === "https://api.deepl.com/v2/translate"
      ) {
        return "deepl";
      }
      return null;
    case "gemini":
      if (
        endpoint === "" ||
        endpoint === "https://generativelanguage.googleapis.com" ||
        endpoint === "https://generativelanguage.googleapis.com/v1beta"
      ) {
        return "gemini";
      }
      return null;
    case "ollama":
      if (endpoint === "http://localhost:11434" || endpoint === "http://127.0.0.1:11434") {
        return "ollama";
      }
      return null;
    case "openai-compatible": {
      const matched = PROVIDER_PRESETS.find(
        (preset) =>
          preset.provider === "openai-compatible" &&
          normalizeEndpoint(preset.endpoint) === endpoint,
      );
      return matched?.id ?? null;
    }
    default:
      return null;
  }
}

export function resolveProviderLabel(cfg: AiProviderConfig): string {
  const activeId = detectActivePresetId(cfg);
  if (activeId !== null) {
    const matched = PROVIDER_PRESETS.find((preset) => preset.id === activeId);
    if (matched) {
      return matched.name;
    }
  }

  switch (cfg.provider) {
    case "deepl":
      return "DeepL";
    case "gemini":
      return "Gemini";
    case "ollama":
      return "Ollama";
    case "openai-compatible":
      return "OpenAI-Compatible";
    case "gtx":
    default:
      return "Google GTX";
  }
}
