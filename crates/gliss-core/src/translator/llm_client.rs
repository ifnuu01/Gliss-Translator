//! Optional BYOK / local LLM translation client supporting OpenAI-compatible, Gemini, and Ollama.
//!
//! Formats strict `casual` (Slack/Discord developer chat) vs `formal` (email/PR/client) system
//! prompts with zero conversational filler and reuses the shared 8-second `native-tls` HTTP client.

use reqwest::{Client, Url};
use serde_json::{json, Value};

use crate::config::{
    language_display_name, AiProviderConfig, Direction, ReplyTone, TranslationProvider,
};
use crate::ipc::{ErrorCode, GlissError};
use crate::translator::gtx_client::{
    build_http_client, map_http_status, map_reqwest_error, split_into_chunks, MAX_CHUNK_CHARS,
};

pub const DEFAULT_OPENAI_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
pub const DEFAULT_GEMINI_ENDPOINT: &str = "https://generativelanguage.googleapis.com";
pub const DEFAULT_OLLAMA_ENDPOINT: &str = "http://localhost:11434";

/// Prepared HTTP request metadata for offline testing and execution.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedLlmRequest {
    pub url: String,
    pub bearer_token: Option<String>,
    pub gemini_api_key: Option<String>,
    pub body: Value,
    pub provider_label: &'static str,
}

#[derive(Debug, Clone)]
pub struct LlmClient {
    client: Client,
}

impl LlmClient {
    pub fn new() -> Result<Self, GlissError> {
        Ok(Self {
            client: build_http_client()?,
        })
    }

    pub async fn translate_with_tone(
        &self,
        text: &str,
        direction: Direction,
        tone: ReplyTone,
        config: &AiProviderConfig,
        preserve_placeholders: bool,
    ) -> Result<String, GlissError> {
        let (source_lang, target_lang) = match direction {
            Direction::EnId => ("en", "id"),
            Direction::IdEn => ("id", "en"),
        };
        self.translate_with_tone_langs(
            text,
            source_lang,
            target_lang,
            tone,
            config,
            preserve_placeholders,
        )
        .await
    }

    pub async fn translate_with_tone_langs(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
        tone: ReplyTone,
        config: &AiProviderConfig,
        preserve_placeholders: bool,
    ) -> Result<String, GlissError> {
        if text.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }

        let chunks = split_into_chunks(text, MAX_CHUNK_CHARS);
        let mut combined = String::with_capacity(text.len());

        for (idx, chunk) in chunks.iter().enumerate() {
            let prepared = prepare_request_langs(
                &chunk.text,
                source_lang,
                target_lang,
                tone,
                config,
                preserve_placeholders,
            )?;
            let mut req = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(ref bearer) = prepared.bearer_token {
                req = req.bearer_auth(bearer);
            }
            if let Some(ref api_key) = prepared.gemini_api_key {
                req = req.header("x-goog-api-key", api_key);
            }

            let response = req
                .send()
                .await
                .map_err(|err| map_reqwest_error(&err, prepared.provider_label))?;

            let status = response.status();
            if !status.is_success() {
                return Err(map_http_status(status, prepared.provider_label));
            }

            let payload: Value = response.json().await.map_err(|err| {
                GlissError::new(
                    ErrorCode::Network,
                    format!("{} returned invalid JSON: {err}", prepared.provider_label),
                )
            })?;

            let piece = parse_llm_response(config.provider, &payload)?;
            if idx > 0 {
                combined.push_str(chunk.separator_before);
            }
            combined.push_str(&piece);
        }

        Ok(combined)
    }
}

/// Convenience wrapper for tone-aware LLM translation.
pub async fn translate_with_tone(
    text: &str,
    direction: Direction,
    tone: ReplyTone,
    config: &AiProviderConfig,
) -> Result<String, GlissError> {
    let client = LlmClient::new()?;
    client
        .translate_with_tone(text, direction, tone, config, true)
        .await
}

/// Builds strict system instructions for `casual` vs `formal` tone without conversational filler.
pub fn build_system_prompt(
    direction: Direction,
    tone: ReplyTone,
    preserve_placeholders: bool,
) -> String {
    let (source_lang, target_lang) = match direction {
        Direction::EnId => ("en", "id"),
        Direction::IdEn => ("id", "en"),
    };
    build_system_prompt_langs(source_lang, target_lang, tone, preserve_placeholders)
}

/// Builds strict tone-aware system instructions for any `source_lang` -> `target_lang` pair.
pub fn build_system_prompt_langs(
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    preserve_placeholders: bool,
) -> String {
    let target_name = language_display_name(target_lang);
    let language_pair = if source_lang.eq_ignore_ascii_case("auto") {
        format!("the detected source language to {target_name}")
    } else {
        let source_name = language_display_name(source_lang);
        format!("{source_name} to {target_name}")
    };

    let tone_rule = match tone {
        ReplyTone::Casual => {
            "Use a natural, concise casual tone suitable for Slack or Discord developer chat."
        }
        ReplyTone::Formal => {
            "Use a polished, courteous formal tone suitable for client emails, pull request reviews, and professional communication."
        }
    };

    let mut prompt = format!(
        "You are a precise software-engineering translator converting {language_pair}. {tone_rule} Output ONLY the translated text with zero preamble, quotes, explanations, or conversational filler. Preserve paragraph breaks."
    );

    if preserve_placeholders {
        prompt.push_str(
            " Keep every placeholder formatted like <__GL_0__> verbatim without changing its characters, casing, or brackets.",
        );
    }

    prompt
}

/// Builds the provider-specific URL, authentication headers, and JSON body without performing I/O.
pub fn prepare_request(
    text: &str,
    direction: Direction,
    tone: ReplyTone,
    config: &AiProviderConfig,
    preserve_placeholders: bool,
) -> Result<PreparedLlmRequest, GlissError> {
    let (source_lang, target_lang) = match direction {
        Direction::EnId => ("en", "id"),
        Direction::IdEn => ("id", "en"),
    };
    prepare_request_langs(
        text,
        source_lang,
        target_lang,
        tone,
        config,
        preserve_placeholders,
    )
}

/// Builds a multi-language LLM request payload for any `source_lang` -> `target_lang` pair.
pub fn prepare_request_langs(
    text: &str,
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    config: &AiProviderConfig,
    preserve_placeholders: bool,
) -> Result<PreparedLlmRequest, GlissError> {
    let model = config.model.trim();
    if model.is_empty() {
        return Err(GlissError::new(
            ErrorCode::Config,
            "AI provider model cannot be empty.",
        ));
    }

    let system_prompt =
        build_system_prompt_langs(source_lang, target_lang, tone, preserve_placeholders);
    let api_key = config.api_key.trim();

    match config.provider {
        TranslationProvider::Gtx => Err(GlissError::new(
            ErrorCode::Config,
            "GTX provider should be handled by gtx_client, not llm_client.",
        )),
        TranslationProvider::OpenaiCompatible => {
            let url = resolve_openai_url(&config.endpoint)?;
            let is_local = is_localhost_url(&url);
            if api_key.is_empty() && !is_local {
                return Err(GlissError::new(
                    ErrorCode::Config,
                    "API key is required for remote OpenAI-compatible endpoints.",
                ));
            }
            let body = json!({
                "model": model,
                "temperature": 0.2,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": text }
                ]
            });
            Ok(PreparedLlmRequest {
                url,
                bearer_token: (!api_key.is_empty()).then(|| api_key.to_owned()),
                gemini_api_key: None,
                body,
                provider_label: "OpenAI-compatible provider",
            })
        }
        TranslationProvider::Gemini => {
            if api_key.is_empty() {
                return Err(GlissError::new(
                    ErrorCode::Config,
                    "API key is required for Gemini.",
                ));
            }
            let url = resolve_gemini_url(&config.endpoint, model)?;
            let body = json!({
                "system_instruction": {
                    "parts": [{ "text": system_prompt }]
                },
                "contents": [
                    {
                        "role": "user",
                        "parts": [{ "text": text }]
                    }
                ],
                "generationConfig": {
                    "temperature": 0.2
                }
            });
            Ok(PreparedLlmRequest {
                url,
                bearer_token: None,
                gemini_api_key: Some(api_key.to_owned()),
                body,
                provider_label: "Gemini",
            })
        }
        TranslationProvider::Ollama => {
            let url = resolve_ollama_url(&config.endpoint)?;
            let body = json!({
                "model": model,
                "stream": false,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": text }
                ],
                "options": {
                    "temperature": 0.2
                }
            });
            Ok(PreparedLlmRequest {
                url,
                bearer_token: (!api_key.is_empty()).then(|| api_key.to_owned()),
                gemini_api_key: None,
                body,
                provider_label: "Ollama",
            })
        }
    }
}

/// Parses provider-specific JSON payloads into the translated text string.
pub fn parse_llm_response(
    provider: TranslationProvider,
    payload: &Value,
) -> Result<String, GlissError> {
    let raw = match provider {
        TranslationProvider::OpenaiCompatible => payload
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .and_then(|first| first.get("message"))
            .and_then(|msg| msg.get("content"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        TranslationProvider::Gemini => payload
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|cands| cands.first())
            .and_then(|first| first.get("content"))
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty()),
        TranslationProvider::Ollama => payload
            .get("message")
            .and_then(|msg| msg.get("content"))
            .and_then(Value::as_str)
            .or_else(|| payload.get("response").and_then(Value::as_str))
            .map(ToOwned::to_owned),
        TranslationProvider::Gtx => None,
    };

    let trimmed = raw.map(|s| s.trim().to_owned()).unwrap_or_default();
    if trimmed.is_empty() {
        return Err(GlissError::new(
            ErrorCode::Network,
            "LLM provider returned an empty translation response.",
        ));
    }
    Ok(trimmed)
}

fn resolve_openai_url(endpoint: &str) -> Result<String, GlissError> {
    let raw = endpoint.trim();
    let candidate = if raw.is_empty() {
        DEFAULT_OPENAI_ENDPOINT.to_owned()
    } else if raw.ends_with("/chat/completions") {
        raw.to_owned()
    } else {
        let trimmed = raw.trim_end_matches('/');
        if trimmed.ends_with("/v1") {
            format!("{trimmed}/chat/completions")
        } else {
            format!("{trimmed}/v1/chat/completions")
        }
    };
    validate_url(&candidate)?;
    Ok(candidate)
}

fn resolve_gemini_url(endpoint: &str, model: &str) -> Result<String, GlissError> {
    let raw = endpoint.trim();
    let candidate = if raw.is_empty() {
        format!("{DEFAULT_GEMINI_ENDPOINT}/v1beta/models/{model}:generateContent")
    } else if raw.contains(":generateContent") {
        raw.to_owned()
    } else {
        let trimmed = raw.trim_end_matches('/');
        if trimmed.ends_with("/v1beta") {
            format!("{trimmed}/models/{model}:generateContent")
        } else {
            format!("{trimmed}/v1beta/models/{model}:generateContent")
        }
    };
    validate_url(&candidate)?;
    Ok(candidate)
}

fn resolve_ollama_url(endpoint: &str) -> Result<String, GlissError> {
    let raw = endpoint.trim();
    let candidate = if raw.is_empty() {
        format!("{DEFAULT_OLLAMA_ENDPOINT}/api/chat")
    } else if raw.ends_with("/api/chat") {
        raw.to_owned()
    } else {
        format!("{}/api/chat", raw.trim_end_matches('/'))
    };
    validate_url(&candidate)?;
    Ok(candidate)
}

fn validate_url(url: &str) -> Result<Url, GlissError> {
    Url::parse(url).map_err(|err| {
        GlissError::new(
            ErrorCode::Config,
            format!("Invalid AI provider endpoint URL '{url}': {err}"),
        )
    })
}

fn is_localhost_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(ToOwned::to_owned))
        .is_some_and(|host| matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_strict_casual_and_formal_prompts_without_filler() {
        let casual = build_system_prompt(Direction::IdEn, ReplyTone::Casual, true);
        assert!(casual.contains("Indonesian to English"));
        assert!(casual.contains("Slack or Discord"));
        assert!(casual.contains("Output ONLY the translated text"));
        assert!(casual.contains("<__GL_0__>"));

        let formal = build_system_prompt(Direction::EnId, ReplyTone::Formal, false);
        assert!(formal.contains("English to Indonesian"));
        assert!(formal.contains("formal tone"));
        assert!(formal.contains("Output ONLY the translated text"));
        assert!(!formal.contains("<__GL_0__>"));
    }

    #[test]
    fn prepares_openai_compatible_request_and_parses_response() {
        let cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: "https://api.openai.com/v1".to_owned(),
            model: "gpt-4o-mini".to_owned(),
            api_key: "sk-test".to_owned(),
        };
        let req = prepare_request("Halo tim", Direction::IdEn, ReplyTone::Casual, &cfg, true)
            .expect("prepare openai");
        assert_eq!(req.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(req.bearer_token.as_deref(), Some("sk-test"));
        assert_eq!(req.body["model"], "gpt-4o-mini");

        let parsed = parse_llm_response(
            TranslationProvider::OpenaiCompatible,
            &json!({
                "choices": [{ "message": { "content": "  Hey team  " } }]
            }),
        )
        .expect("parse openai");
        assert_eq!(parsed, "Hey team");
    }

    #[test]
    fn prepares_gemini_request_and_parses_response() {
        let cfg = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            endpoint: String::new(),
            model: "gemini-2.5-flash".to_owned(),
            api_key: "AIza-test".to_owned(),
        };
        let req = prepare_request(
            "Mohon ditinjau PR ini.",
            Direction::IdEn,
            ReplyTone::Formal,
            &cfg,
            true,
        )
        .expect("prepare gemini");
        assert_eq!(
            req.url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        );
        assert_eq!(req.gemini_api_key.as_deref(), Some("AIza-test"));
        assert!(req.body["system_instruction"]["parts"][0]["text"]
            .as_str()
            .expect("system text")
            .contains("formal tone"));

        let parsed = parse_llm_response(
            TranslationProvider::Gemini,
            &json!({
                "candidates": [{
                    "content": {
                        "parts": [
                            { "text": "Please review " },
                            { "text": "this pull request." }
                        ]
                    }
                }]
            }),
        )
        .expect("parse gemini");
        assert_eq!(parsed, "Please review this pull request.");
    }

    #[test]
    fn prepares_ollama_request_without_api_key_and_parses_response() {
        let cfg = AiProviderConfig {
            provider: TranslationProvider::Ollama,
            endpoint: "http://localhost:11434".to_owned(),
            model: "llama3.2".to_owned(),
            api_key: String::new(),
        };
        let req = prepare_request(
            "Cek log dulu",
            Direction::IdEn,
            ReplyTone::Casual,
            &cfg,
            false,
        )
        .expect("prepare ollama");
        assert_eq!(req.url, "http://localhost:11434/api/chat");
        assert_eq!(req.bearer_token, None);
        assert_eq!(req.body["stream"], false);

        let parsed = parse_llm_response(
            TranslationProvider::Ollama,
            &json!({ "message": { "content": "Check the logs first" } }),
        )
        .expect("parse ollama");
        assert_eq!(parsed, "Check the logs first");
    }

    #[test]
    fn rejects_missing_api_key_for_remote_providers() {
        let remote_openai = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: "https://api.openai.com/v1".to_owned(),
            model: "gpt-4o-mini".to_owned(),
            api_key: String::new(),
        };
        assert_eq!(
            prepare_request(
                "hello",
                Direction::EnId,
                ReplyTone::Casual,
                &remote_openai,
                true
            )
            .expect_err("must require key")
            .code,
            ErrorCode::Config
        );

        let local_openai = AiProviderConfig {
            endpoint: "http://localhost:1234/v1".to_owned(),
            ..remote_openai
        };
        assert!(prepare_request(
            "hello",
            Direction::EnId,
            ReplyTone::Casual,
            &local_openai,
            true
        )
        .is_ok());
    }

    #[test]
    fn multi_language_prompts_use_dynamic_display_names() {
        let ja_id = build_system_prompt_langs("ja", "id", ReplyTone::Casual, true);
        assert!(ja_id.contains("Japanese to Indonesian"));
        let auto_en = build_system_prompt_langs("auto", "en", ReplyTone::Formal, false);
        assert!(auto_en.contains("the detected source language to English"));
    }
}
