//! Dynamic live model discovery helpers for OpenAI-compatible, Gemini, and Ollama providers.
//!
//! Third-party response structs intentionally omit `deny_unknown_fields` so newly introduced
//! provider metadata fields never break deserialization.

use std::collections::HashSet;

use serde::Deserialize;

use crate::ipc::GlissError;
use crate::models::ProviderModelInfo;
use crate::translator::llm_client::{
    validate_url, DEFAULT_GEMINI_ENDPOINT, DEFAULT_OLLAMA_ENDPOINT,
};

const DEFAULT_OPENAI_MODELS_BASE: &str = "https://api.openai.com/v1";

const OPENAI_EXCLUDED_SUBSTRINGS: &[&str] = &[
    "whisper",
    "tts",
    "embedding",
    "embed",
    "moderation",
    "dall-e",
    "imagen",
    "veo",
    "sora",
    "transcribe",
    "speech",
    "realtime",
    "audio",
    "rerank",
    "bge-",
    "prompt-guard",
    "llama-guard",
    "safeguard",
    "orpheus",
    "playai",
];

const GEMINI_EXCLUDED_SUBSTRINGS: &[&str] = &[
    "embedding",
    "aqa",
    "imagen",
    "veo",
    "tts",
    "robotics",
    "computer-use",
    "deep-research",
];

const OLLAMA_TRANSLATION_PRIORITY: &[&str] = &["translategemma", "aya", "nllb"];

#[derive(Debug, Deserialize)]
pub(crate) struct OpenAiModelsResponse {
    #[serde(default)]
    data: Vec<OpenAiModelEntry>,
}

#[derive(Debug, Deserialize)]
struct OpenAiModelEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    owned_by: Option<String>,
    #[serde(default)]
    created: Option<i64>,
    #[serde(default)]
    active: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct GeminiModelsResponse {
    #[serde(default)]
    models: Vec<GeminiModelEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiModelEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaModelEntry>,
}

#[derive(Debug, Deserialize)]
struct OllamaModelEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    details: Option<OllamaModelDetails>,
}

#[derive(Debug, Deserialize)]
struct OllamaModelDetails {
    #[serde(default)]
    parameter_size: Option<String>,
    #[serde(default)]
    family: Option<String>,
}

/// Resolves an OpenAI-compatible `{base}/models` endpoint URL.
pub(crate) fn resolve_openai_models_url(endpoint: &str) -> Result<String, GlissError> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    let base = if trimmed.is_empty() {
        DEFAULT_OPENAI_MODELS_BASE
    } else if let Some(without_completions) = trimmed.strip_suffix("/chat/completions") {
        without_completions.trim_end_matches('/')
    } else {
        trimmed
    };
    let candidate = if base.is_empty() {
        format!("{DEFAULT_OPENAI_MODELS_BASE}/models")
    } else if base.ends_with("/models") {
        base.to_owned()
    } else {
        format!("{base}/models")
    };
    validate_url(&candidate)?;
    Ok(candidate)
}

/// Resolves a Gemini `{base}/v1beta/models?pageSize=100` endpoint URL (never carries API key).
pub(crate) fn resolve_gemini_models_url(endpoint: &str) -> Result<String, GlissError> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    let base = if trimmed.is_empty() {
        DEFAULT_GEMINI_ENDPOINT
    } else if let Some(without_v1beta) = trimmed.strip_suffix("/v1beta") {
        without_v1beta.trim_end_matches('/')
    } else if let Some(without_v1) = trimmed.strip_suffix("/v1") {
        without_v1.trim_end_matches('/')
    } else {
        trimmed
    };
    let normalized_base = if base.is_empty() {
        DEFAULT_GEMINI_ENDPOINT
    } else {
        base
    };
    let base_check = format!("{normalized_base}/v1beta/models");
    validate_url(&base_check)?;
    Ok(format!("{base_check}?pageSize=100"))
}

/// Resolves an Ollama `{base}/api/tags` endpoint URL.
pub(crate) fn resolve_ollama_tags_url(endpoint: &str) -> Result<String, GlissError> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    let base = if trimmed.is_empty() {
        DEFAULT_OLLAMA_ENDPOINT
    } else if let Some(without_chat) = trimmed.strip_suffix("/api/chat") {
        without_chat.trim_end_matches('/')
    } else if let Some(without_generate) = trimmed.strip_suffix("/api/generate") {
        without_generate.trim_end_matches('/')
    } else {
        trimmed
    };
    let candidate = if base.is_empty() {
        format!("{DEFAULT_OLLAMA_ENDPOINT}/api/tags")
    } else if base.ends_with("/api/tags") {
        base.to_owned()
    } else {
        format!("{base}/api/tags")
    };
    validate_url(&candidate)?;
    Ok(candidate)
}

fn contains_any_case_insensitive(id: &str, patterns: &[&str]) -> bool {
    let lower = id.to_ascii_lowercase();
    patterns.iter().any(|pattern| lower.contains(pattern))
}

fn clean_non_empty(opt: Option<String>) -> Option<String> {
    opt.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Filters, sorts (`created` desc, then `id` asc), and deduplicates OpenAI-compatible models.
/// If chat filtering removes every active model, falls back to all active entries.
pub(crate) fn parse_openai_models(payload: OpenAiModelsResponse) -> Vec<ProviderModelInfo> {
    let active: Vec<OpenAiModelEntry> = payload
        .data
        .into_iter()
        .filter(|entry| entry.active != Some(false) && !entry.id.trim().is_empty())
        .collect();

    let filtered: Vec<&OpenAiModelEntry> = active
        .iter()
        .filter(|entry| !contains_any_case_insensitive(&entry.id, OPENAI_EXCLUDED_SUBSTRINGS))
        .collect();

    let mut chosen: Vec<&OpenAiModelEntry> = if filtered.is_empty() {
        active.iter().collect()
    } else {
        filtered
    };

    chosen.sort_by(|a, b| match (a.created, b.created) {
        (Some(ac), Some(bc)) => bc.cmp(&ac).then_with(|| a.id.trim().cmp(b.id.trim())),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.id.trim().cmp(b.id.trim()),
    });

    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(chosen.len());
    for entry in chosen {
        let id = entry.id.trim().to_owned();
        if !seen.insert(id.clone()) {
            continue;
        }
        let label = match clean_non_empty(entry.name.clone()) {
            Some(name) if name != id => name,
            _ => id.clone(),
        };
        let owned_by = clean_non_empty(entry.owned_by.clone());
        out.push(ProviderModelInfo {
            id,
            label,
            owned_by,
        });
    }
    out
}

fn gemini_sort_key(id: &str) -> (bool, u32, u32, u8, String) {
    let lower = id.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("gemini-") else {
        return (true, 0, 0, 9, lower);
    };
    let version_token = rest.split('-').next().unwrap_or_default();
    let mut parts = version_token.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let tier = if lower.contains("flash-lite") {
        1
    } else if lower.contains("flash") {
        0
    } else if lower.contains("pro") {
        2
    } else {
        3
    };
    (false, major, minor, tier, lower)
}

/// Filters Gemini models to text `generateContent` entries, strips `"models/"`, sorts newest
/// `gemini-` versions first (with `flash` ahead of `pro`), and deduplicates by `id`.
pub(crate) fn parse_gemini_models(payload: GeminiModelsResponse) -> Vec<ProviderModelInfo> {
    let mut items: Vec<ProviderModelInfo> = Vec::new();
    let mut seen = HashSet::new();

    for entry in payload.models {
        if !entry
            .supported_generation_methods
            .iter()
            .any(|method| method == "generateContent")
        {
            continue;
        }
        let trimmed_name = entry.name.trim();
        let id = trimmed_name
            .strip_prefix("models/")
            .unwrap_or(trimmed_name)
            .trim()
            .to_owned();
        if id.is_empty() || contains_any_case_insensitive(&id, GEMINI_EXCLUDED_SUBSTRINGS) {
            continue;
        }
        if !seen.insert(id.clone()) {
            continue;
        }
        let label = clean_non_empty(entry.display_name).unwrap_or_else(|| id.clone());
        items.push(ProviderModelInfo {
            id,
            label,
            owned_by: None,
        });
    }

    items.sort_by(|a, b| {
        let ka = gemini_sort_key(&a.id);
        let kb = gemini_sort_key(&b.id);
        ka.0.cmp(&kb.0)
            .then_with(|| kb.1.cmp(&ka.1))
            .then_with(|| kb.2.cmp(&ka.2))
            .then_with(|| ka.3.cmp(&kb.3))
            .then_with(|| ka.4.cmp(&kb.4))
    });
    items
}

/// Parses Ollama `/api/tags`, putting translation-specialized models (`translategemma`, `aya`,
/// `nllb`) first and formatting `label` with `details.parameter_size` when available.
pub(crate) fn parse_ollama_models(payload: OllamaTagsResponse) -> Vec<ProviderModelInfo> {
    let mut items: Vec<ProviderModelInfo> = Vec::new();
    let mut seen = HashSet::new();

    for entry in payload.models {
        let id = entry.name.trim().to_owned();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let (param_size, family) = match entry.details {
            Some(details) => (
                clean_non_empty(details.parameter_size),
                clean_non_empty(details.family),
            ),
            None => (None, None),
        };
        let label = match param_size {
            Some(size) => format!("{id} ({size})"),
            None => id.clone(),
        };
        items.push(ProviderModelInfo {
            id,
            label,
            owned_by: family,
        });
    }

    items.sort_by(|a, b| {
        let a_prio = !contains_any_case_insensitive(&a.id, OLLAMA_TRANSLATION_PRIORITY);
        let b_prio = !contains_any_case_insensitive(&b.id, OLLAMA_TRANSLATION_PRIORITY);
        a_prio
            .cmp(&b_prio)
            .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
    });
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::ErrorCode;

    #[test]
    fn resolves_openai_gemini_and_ollama_model_urls() {
        assert_eq!(
            resolve_openai_models_url("").expect("default openai"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            resolve_openai_models_url("https://api.groq.com/openai/v1/chat/completions")
                .expect("strip chat/completions"),
            "https://api.groq.com/openai/v1/models"
        );
        assert_eq!(
            resolve_openai_models_url("https://api.deepseek.com/v1/").expect("trim slash"),
            "https://api.deepseek.com/v1/models"
        );
        assert_eq!(
            resolve_openai_models_url("https://example.com/v1/models").expect("keep models"),
            "https://example.com/v1/models"
        );

        assert_eq!(
            resolve_gemini_models_url("").expect("default gemini"),
            "https://generativelanguage.googleapis.com/v1beta/models?pageSize=100"
        );
        assert_eq!(
            resolve_gemini_models_url("https://generativelanguage.googleapis.com/v1beta/")
                .expect("strip v1beta"),
            "https://generativelanguage.googleapis.com/v1beta/models?pageSize=100"
        );
        assert_eq!(
            resolve_gemini_models_url("https://generativelanguage.googleapis.com/v1")
                .expect("strip v1"),
            "https://generativelanguage.googleapis.com/v1beta/models?pageSize=100"
        );

        assert_eq!(
            resolve_ollama_tags_url("").expect("default ollama"),
            "http://localhost:11434/api/tags"
        );
        assert_eq!(
            resolve_ollama_tags_url("http://127.0.0.1:11434/api/chat").expect("strip chat"),
            "http://127.0.0.1:11434/api/tags"
        );
        assert_eq!(
            resolve_ollama_tags_url("http://127.0.0.1:11434/api/generate/")
                .expect("strip generate"),
            "http://127.0.0.1:11434/api/tags"
        );

        for bad in [
            "ftp://api.openai.com/v1",
            "https://user:pass@api.openai.com/v1",
        ] {
            assert_eq!(
                resolve_openai_models_url(bad).expect_err(bad).code,
                ErrorCode::Config
            );
            assert_eq!(
                resolve_gemini_models_url(bad).expect_err(bad).code,
                ErrorCode::Config
            );
            assert_eq!(
                resolve_ollama_tags_url(bad).expect_err(bad).code,
                ErrorCode::Config
            );
        }
    }

    #[test]
    fn parses_filters_sorts_and_deduplicates_openai_models() {
        let raw: OpenAiModelsResponse = serde_json::from_str(
            r#"{
                "object": "list",
                "extraFieldIgnored": true,
                "data": [
                    { "id": "whisper-large-v3", "created": 999, "active": true },
                    { "id": "llama-3.1-8b-instant", "name": "Llama 3.1 8B", "owned_by": "Meta", "created": 100, "active": true },
                    { "id": "llama-3.3-70b-versatile", "owned_by": "Meta", "created": 200, "active": false },
                    { "id": "gpt-4.1-mini", "owned_by": "openai", "created": 200, "active": true },
                    { "id": "gpt-4.1-mini", "owned_by": "duplicate", "created": 150, "active": true },
                    { "id": "text-embedding-3-small", "created": 500 },
                    { "id": "meta-llama/llama-guard-4", "created": 500 },
                    { "id": "playai-tts", "created": 500 },
                    { "id": "custom-chat-model", "created": 200 }
                ]
            }"#,
        )
        .expect("deserialize openai models");

        let parsed = parse_openai_models(raw);
        let ids: Vec<&str> = parsed.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["custom-chat-model", "gpt-4.1-mini", "llama-3.1-8b-instant"]
        );
        assert_eq!(parsed[2].label, "Llama 3.1 8B");
        assert_eq!(parsed[2].owned_by.as_deref(), Some("Meta"));
        assert_eq!(parsed[1].label, "gpt-4.1-mini");

        // Fallback when filter empties the list: keep all active entries.
        let all_filtered: OpenAiModelsResponse = serde_json::from_str(
            r#"{
                "data": [
                    { "id": "whisper-tiny", "created": 10, "active": true },
                    { "id": "inactive-tts", "created": 20, "active": false }
                ]
            }"#,
        )
        .expect("deserialize fallback");
        let fallback_parsed = parse_openai_models(all_filtered);
        assert_eq!(fallback_parsed.len(), 1);
        assert_eq!(fallback_parsed[0].id, "whisper-tiny");
    }

    #[test]
    fn parses_filters_and_sorts_gemini_models_newest_flash_first() {
        let raw: GeminiModelsResponse = serde_json::from_str(
            r#"{
                "models": [
                    {
                        "name": "models/gemini-2.5-pro",
                        "displayName": "Gemini 2.5 Pro",
                        "supportedGenerationMethods": ["generateContent"],
                        "unknownField": 1
                    },
                    {
                        "name": "models/gemini-2.5-flash",
                        "displayName": "Gemini 2.5 Flash",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/gemini-3-pro-preview",
                        "displayName": "Gemini 3 Pro",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/gemini-3-flash-preview",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/text-embedding-004",
                        "displayName": "Embedding",
                        "supportedGenerationMethods": ["embedContent"]
                    },
                    {
                        "name": "models/imagen-3.0-generate",
                        "displayName": "Imagen",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/gemini-2.5-flash-tts",
                        "displayName": "TTS",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/gemini-2.5-flash",
                        "displayName": "Duplicate",
                        "supportedGenerationMethods": ["generateContent"]
                    },
                    {
                        "name": "models/gemma-3-12b",
                        "displayName": "Gemma 3 12B",
                        "supportedGenerationMethods": ["generateContent"]
                    }
                ]
            }"#,
        )
        .expect("deserialize gemini models");

        let parsed = parse_gemini_models(raw);
        let ids: Vec<&str> = parsed.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "gemini-3-flash-preview",
                "gemini-3-pro-preview",
                "gemini-2.5-flash",
                "gemini-2.5-pro",
                "gemma-3-12b",
            ]
        );
        assert_eq!(parsed[0].label, "gemini-3-flash-preview");
        assert_eq!(parsed[2].label, "Gemini 2.5 Flash");
        assert!(parsed.iter().all(|m| m.owned_by.is_none()));
    }

    #[test]
    fn parses_and_sorts_ollama_models_with_translation_priority() {
        let raw: OllamaTagsResponse = serde_json::from_str(
            r#"{
                "models": [
                    { "name": "qwen2.5:7b", "details": { "parameter_size": "7B", "family": "qwen2" }, "size": 123 },
                    { "name": "translategemma:4b", "details": { "parameter_size": "4B", "family": "gemma3" } },
                    { "name": "llama3.1:8b" },
                    { "name": "aya-expanse:8b", "details": { "parameter_size": "8B", "family": "command-r" } },
                    { "name": "translategemma:4b" }
                ]
            }"#,
        )
        .expect("deserialize ollama tags");

        let parsed = parse_ollama_models(raw);
        let ids: Vec<&str> = parsed.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "aya-expanse:8b",
                "translategemma:4b",
                "llama3.1:8b",
                "qwen2.5:7b"
            ]
        );
        assert_eq!(parsed[0].label, "aya-expanse:8b (8B)");
        assert_eq!(parsed[0].owned_by.as_deref(), Some("command-r"));
        assert_eq!(parsed[1].label, "translategemma:4b (4B)");
        assert_eq!(parsed[2].label, "llama3.1:8b");
        assert!(parsed[2].owned_by.is_none());
    }
}
