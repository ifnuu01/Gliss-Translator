//! Optional BYOK / local LLM translation client supporting OpenAI-compatible, Gemini, and Ollama.
//!
//! Formats strict `casual` (Slack/Discord developer chat) vs `formal` (email/PR/client) system
//! prompts with zero conversational filler and reuses the shared 8-second `native-tls` HTTP client.

use std::time::Duration;

use reqwest::{Client, Url};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::{
    language_display_name, normalize_language_code, AiProviderConfig, Direction, GlossaryRule,
    ReplyTone, TranslationProvider,
};
use crate::ipc::{ErrorCode, GlissError, LexiconInfo};
use crate::translator::gtx_client::{
    build_http_client, is_short_lexicon_query, map_http_status, map_reqwest_error,
    read_json_bounded, shared_http_client, split_into_chunks, BoundedReadError, MAX_CHUNK_CHARS,
    MAX_HTTP_RESPONSE_BYTES,
};
use crate::translator::ProviderTranslation;

const MAX_GLOSSARY_PROMPT_RULES: usize = 25;
const MAX_LEXICON_SYNONYMS: usize = 6;

pub const DEFAULT_OPENAI_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
pub const DEFAULT_GEMINI_ENDPOINT: &str = "https://generativelanguage.googleapis.com";
pub const DEFAULT_OLLAMA_ENDPOINT: &str = "http://localhost:11434";
/// Maximum number of attempts for transient LLM request failures (200ms -> 400ms backoff).
pub const LLM_MAX_ATTEMPTS: usize = 3;
/// Base retry backoff delay in milliseconds before the second attempt.
pub const LLM_RETRY_BASE_DELAY_MS: u64 = 200;

/// Returns the exponential backoff delay after transient failure `attempt_index` (0-based).
pub fn retry_backoff_delay(attempt_index: usize) -> Duration {
    let shift = u32::try_from(attempt_index.min(8)).unwrap_or(8);
    let factor = 1_u64.checked_shl(shift).unwrap_or(u64::MAX);
    Duration::from_millis(LLM_RETRY_BASE_DELAY_MS.saturating_mul(factor))
}

/// Prepared HTTP request metadata for offline testing and execution.
///
/// Secrets are wrapped in [`SecretString`] so `Debug` output always prints `[REDACTED]`.
#[derive(Debug, Clone)]
pub struct PreparedLlmRequest {
    pub url: String,
    pub bearer_token: Option<SecretString>,
    pub gemini_api_key: Option<SecretString>,
    pub body: Value,
    pub provider_label: &'static str,
}

/// Parameters for [`LlmClient::translate_rich`].
pub struct LlmTranslateParams<'a> {
    pub text: &'a str,
    pub source_lang: &'a str,
    pub target_lang: &'a str,
    pub tone: ReplyTone,
    pub config: &'a AiProviderConfig,
    pub api_key_override: Option<&'a SecretString>,
    pub preserve_placeholders: bool,
    pub custom_glossary: &'a [GlossaryRule],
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

    /// Creates an `LlmClient` reusing an externally managed shared `reqwest::Client`.
    pub fn with_client(client: Client) -> Self {
        Self { client }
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
        self.translate_with_tone_langs_with_secret(
            text,
            source_lang,
            target_lang,
            tone,
            config,
            None,
            preserve_placeholders,
        )
        .await
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "public provider call carrying distinct language, tone, config, secret override, and placeholder flag arguments"
    )]
    pub async fn translate_with_tone_langs_with_secret(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
        tone: ReplyTone,
        config: &AiProviderConfig,
        api_key_override: Option<&SecretString>,
        preserve_placeholders: bool,
    ) -> Result<String, GlissError> {
        let output = self
            .translate_rich(LlmTranslateParams {
                text,
                source_lang,
                target_lang,
                tone,
                config,
                api_key_override,
                preserve_placeholders,
                custom_glossary: &[],
            })
            .await?;
        Ok(output.translated_text)
    }

    /// Runs LLM translation using structured JSON lexicon mode for short queries (1-4 words)
    /// and idiomatic glossary-aware prompts for sentences or paragraphs.
    pub async fn translate_rich(
        &self,
        params: LlmTranslateParams<'_>,
    ) -> Result<ProviderTranslation, GlissError> {
        if params.text.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }
        crate::translator::validate_text_length(params.text)?;

        let chunks = split_into_chunks(params.text, MAX_CHUNK_CHARS);
        if chunks.len() == 1 && is_short_lexicon_query(params.text) {
            let system_prompt = build_lexicon_system_prompt(
                params.source_lang,
                params.target_lang,
                params.tone,
                params.preserve_placeholders,
                params.custom_glossary,
            );
            let prepared = prepare_request_with_system_prompt(
                &chunks[0].text,
                &system_prompt,
                params.config,
                params.api_key_override,
            )?;
            let payload = self.send_prepared_with_retry(&prepared).await?;
            let raw_text = parse_llm_response(params.config.provider, &payload)?;
            let mut parsed = parse_lexicon_output(&raw_text);
            if parsed.detected_source_lang.is_none() && params.source_lang != "auto" {
                parsed.detected_source_lang = Some(params.source_lang.to_owned());
            }
            return Ok(parsed);
        }

        let system_prompt = build_system_prompt_with_glossary(
            params.source_lang,
            params.target_lang,
            params.tone,
            params.preserve_placeholders,
            params.custom_glossary,
        );
        let mut combined = String::with_capacity(params.text.len());

        for (idx, chunk) in chunks.iter().enumerate() {
            let prepared = prepare_request_with_system_prompt(
                &chunk.text,
                &system_prompt,
                params.config,
                params.api_key_override,
            )?;
            let payload = self.send_prepared_with_retry(&prepared).await?;
            let piece = parse_llm_response(params.config.provider, &payload)?;
            if idx > 0 {
                combined.push_str(chunk.separator_before);
            }
            combined.push_str(&piece);
        }

        Ok(ProviderTranslation {
            translated_text: combined,
            phonetic: None,
            part_of_speech: None,
            detected_source_lang: (params.source_lang != "auto")
                .then(|| params.source_lang.to_owned()),
            lexicon: None,
        })
    }

    async fn send_prepared_with_retry(
        &self,
        prepared: &PreparedLlmRequest,
    ) -> Result<Value, GlissError> {
        for attempt in 0..LLM_MAX_ATTEMPTS {
            let mut req = self.client.post(&prepared.url).json(&prepared.body);
            if let Some(ref bearer) = prepared.bearer_token {
                req = req.bearer_auth(bearer.expose_secret());
            }
            if let Some(ref api_key) = prepared.gemini_api_key {
                req = req.header("x-goog-api-key", api_key.expose_secret());
            }

            let response = match req.send().await {
                Ok(resp) => resp,
                Err(err) => {
                    let is_transient = err.is_timeout() || err.is_connect();
                    if is_transient && attempt + 1 < LLM_MAX_ATTEMPTS {
                        let delay = retry_backoff_delay(attempt);
                        tracing::warn!(
                            provider = prepared.provider_label,
                            attempt = attempt + 1,
                            max_attempts = LLM_MAX_ATTEMPTS,
                            delay_ms = delay.as_millis() as u64,
                            "Transient LLM transport error; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_reqwest_error(&err, prepared.provider_label));
                }
            };

            let status = response.status();
            if status.is_server_error() {
                if attempt + 1 < LLM_MAX_ATTEMPTS {
                    let delay = retry_backoff_delay(attempt);
                    tracing::warn!(
                        provider = prepared.provider_label,
                        status = status.as_u16(),
                        attempt = attempt + 1,
                        max_attempts = LLM_MAX_ATTEMPTS,
                        delay_ms = delay.as_millis() as u64,
                        "Transient LLM 5xx status; retrying"
                    );
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(map_http_status(status, prepared.provider_label));
            }
            if !status.is_success() {
                return Err(map_http_status(status, prepared.provider_label));
            }

            match read_json_bounded::<Value>(response, MAX_HTTP_RESPONSE_BYTES).await {
                Ok(payload) => return Ok(payload),
                Err(BoundedReadError::TooLarge { limit }) => {
                    return Err(GlissError::new(
                        ErrorCode::Network,
                        format!(
                            "{} response exceeded maximum allowed size ({limit} bytes).",
                            prepared.provider_label
                        ),
                    ));
                }
                Err(BoundedReadError::Transport(err)) => {
                    let is_transient = err.is_timeout() || err.is_connect();
                    if is_transient && attempt + 1 < LLM_MAX_ATTEMPTS {
                        let delay = retry_backoff_delay(attempt);
                        tracing::warn!(
                            provider = prepared.provider_label,
                            attempt = attempt + 1,
                            max_attempts = LLM_MAX_ATTEMPTS,
                            delay_ms = delay.as_millis() as u64,
                            "Transient LLM body read error; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_reqwest_error(&err, prepared.provider_label));
                }
                Err(BoundedReadError::InvalidJson(err)) => {
                    return Err(GlissError::new(
                        ErrorCode::Network,
                        format!("{} returned invalid JSON: {err}", prepared.provider_label),
                    ));
                }
            }
        }

        Err(GlissError::new(
            ErrorCode::Network,
            format!("{} request failed after retries.", prepared.provider_label),
        ))
    }
}

/// Convenience wrapper for tone-aware LLM translation reusing the shared HTTP client.
pub async fn translate_with_tone(
    text: &str,
    direction: Direction,
    tone: ReplyTone,
    config: &AiProviderConfig,
) -> Result<String, GlissError> {
    let client = LlmClient::with_client(shared_http_client()?);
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

fn format_glossary_guidance(custom_glossary: &[GlossaryRule]) -> Option<String> {
    let entries: Vec<String> = custom_glossary
        .iter()
        .filter_map(|rule| {
            let term = rule.term.trim();
            if term.is_empty() {
                return None;
            }
            let repl = rule.replacement.trim();
            if repl.is_empty() {
                Some(format!("{term} (keep verbatim)"))
            } else {
                Some(format!("{term} -> {repl}"))
            }
        })
        .take(MAX_GLOSSARY_PROMPT_RULES)
        .collect();

    if entries.is_empty() {
        None
    } else {
        Some(format!(
            " Follow these glossary rules: {}.",
            entries.join("; ")
        ))
    }
}

fn format_language_pair(source_lang: &str, target_lang: &str) -> String {
    let target_name = language_display_name(target_lang);
    if source_lang.eq_ignore_ascii_case("auto") {
        format!("the detected source language to {target_name}")
    } else {
        let source_name = language_display_name(source_lang);
        format!("{source_name} to {target_name}")
    }
}

fn format_tone_rule(tone: ReplyTone) -> &'static str {
    match tone {
        ReplyTone::Casual => {
            "Use a natural, concise casual tone suitable for Slack or Discord developer chat."
        }
        ReplyTone::Formal => {
            "Use a polished, courteous formal tone suitable for client emails, pull request reviews, and professional communication."
        }
    }
}

/// Builds strict tone-aware system instructions for any `source_lang` -> `target_lang` pair.
pub fn build_system_prompt_langs(
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    preserve_placeholders: bool,
) -> String {
    build_system_prompt_with_glossary(source_lang, target_lang, tone, preserve_placeholders, &[])
}

/// Builds idiomatic, tone-aware, and glossary-aware system instructions for sentence/paragraph translation.
pub fn build_system_prompt_with_glossary(
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    preserve_placeholders: bool,
    custom_glossary: &[GlossaryRule],
) -> String {
    let language_pair = format_language_pair(source_lang, target_lang);
    let tone_rule = format_tone_rule(tone);

    let mut prompt = format!(
        "You are a precise software-engineering translator converting {language_pair}. {tone_rule} Translate idiomatically and naturally for native speakers rather than word-for-word literal translation, while keeping technical meaning accurate. Output ONLY the translated text with zero preamble, quotes, explanations, or conversational filler. Preserve paragraph breaks."
    );

    if preserve_placeholders {
        prompt.push_str(
            " Keep every placeholder formatted like <__GL_0__> verbatim without changing its characters, casing, or brackets.",
        );
    }
    if let Some(glossary_note) = format_glossary_guidance(custom_glossary) {
        prompt.push_str(&glossary_note);
    }

    prompt
}

/// Builds structured JSON lexicon system instructions for short word/phrase queries.
pub fn build_lexicon_system_prompt(
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    preserve_placeholders: bool,
    custom_glossary: &[GlossaryRule],
) -> String {
    let language_pair = format_language_pair(source_lang, target_lang);
    let tone_rule = format_tone_rule(tone);

    let mut prompt = format!(
        "You are a bilingual dictionary and software-engineering translator converting {language_pair}. {tone_rule} Respond with ONLY a raw JSON object (no markdown fences, no commentary) using these exact keys: \"translation\" (string), \"phonetic\" (string or null), \"partOfSpeech\" (short lowercase string or null), \"definition\" (concise string or null), \"synonyms\" (array of up to 6 short strings), \"example\" (one short natural sentence or null), \"detectedSourceLang\" (canonical language code string or null)."
    );

    if preserve_placeholders {
        prompt.push_str(
            " Keep every placeholder formatted like <__GL_0__> verbatim without changing its characters, casing, or brackets.",
        );
    }
    if let Some(glossary_note) = format_glossary_guidance(custom_glossary) {
        prompt.push_str(&glossary_note);
    }

    prompt
}

/// Strips optional leading/trailing markdown code fences (such as ```` ```json ... ``` ````).
pub fn strip_markdown_json_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(after_open) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let rest = if let Some(newline_pos) = after_open.find('\n') {
        let lang_tag = after_open[..newline_pos].trim();
        if lang_tag.is_empty() || lang_tag.eq_ignore_ascii_case("json") {
            &after_open[newline_pos + 1..]
        } else {
            after_open
        }
    } else {
        after_open
    };
    rest.trim_end()
        .strip_suffix("```")
        .map(str::trim)
        .unwrap_or_else(|| rest.trim())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LlmLexiconPayload {
    translation: Option<String>,
    phonetic: Option<String>,
    part_of_speech: Option<String>,
    definition: Option<String>,
    synonyms: Option<Vec<String>>,
    example: Option<String>,
    detected_source_lang: Option<String>,
}

fn clean_opt_string(opt: Option<String>) -> Option<String> {
    opt.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Parses structured JSON lexicon output from an LLM, stripping markdown fences when present.
/// Falls back smoothly to plain-text `translated_text` if the model replies with prose.
pub fn parse_lexicon_output(raw_text: &str) -> ProviderTranslation {
    let fallback_text = raw_text.trim();
    let candidate = strip_markdown_json_fence(fallback_text);

    let Ok(parsed) = serde_json::from_str::<LlmLexiconPayload>(candidate) else {
        return ProviderTranslation {
            translated_text: fallback_text.to_owned(),
            ..Default::default()
        };
    };

    let Some(translation) = clean_opt_string(parsed.translation) else {
        return ProviderTranslation {
            translated_text: fallback_text.to_owned(),
            ..Default::default()
        };
    };

    let phonetic = clean_opt_string(parsed.phonetic);
    let part_of_speech = clean_opt_string(parsed.part_of_speech).map(|s| s.to_ascii_lowercase());
    let definition = clean_opt_string(parsed.definition);
    let example = clean_opt_string(parsed.example);
    let detected_source_lang = clean_opt_string(parsed.detected_source_lang).map(|raw| {
        normalize_language_code(&raw, false).unwrap_or_else(|| raw.to_ascii_lowercase())
    });

    let mut synonyms = Vec::new();
    if let Some(raw_syns) = parsed.synonyms {
        for syn in raw_syns {
            let clean = syn.trim();
            if clean.is_empty()
                || clean.eq_ignore_ascii_case(&translation)
                || synonyms
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(clean))
            {
                continue;
            }
            synonyms.push(clean.to_owned());
            if synonyms.len() >= MAX_LEXICON_SYNONYMS {
                break;
            }
        }
    }

    let info = LexiconInfo {
        romanization: phonetic.clone(),
        definition,
        synonyms,
        example,
    };
    let lexicon = (!info.is_empty()).then_some(info);

    ProviderTranslation {
        translated_text: translation,
        phonetic,
        part_of_speech,
        detected_source_lang,
        lexicon,
    }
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
    prepare_request_langs_with_secret(
        text,
        source_lang,
        target_lang,
        tone,
        config,
        None,
        preserve_placeholders,
    )
}

/// Builds a multi-language LLM request payload using an optional runtime [`SecretString`] key
/// (typically resolved from [`crate::secrets::SecretStore`]) without mutating `config`.
pub fn prepare_request_langs_with_secret(
    text: &str,
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    config: &AiProviderConfig,
    api_key_override: Option<&SecretString>,
    preserve_placeholders: bool,
) -> Result<PreparedLlmRequest, GlissError> {
    let system_prompt =
        build_system_prompt_langs(source_lang, target_lang, tone, preserve_placeholders);
    prepare_request_with_system_prompt(text, &system_prompt, config, api_key_override)
}

fn prepare_request_with_system_prompt(
    text: &str,
    system_prompt: &str,
    config: &AiProviderConfig,
    api_key_override: Option<&SecretString>,
) -> Result<PreparedLlmRequest, GlissError> {
    let model = config.model.trim();
    if model.is_empty() {
        return Err(GlissError::new(
            ErrorCode::Config,
            "AI provider model cannot be empty.",
        ));
    }

    let resolved_secret: Option<SecretString> = api_key_override
        .and_then(|s| {
            let trimmed = s.expose_secret().trim();
            (!trimmed.is_empty()).then(|| SecretString::from(trimmed.to_owned()))
        })
        .or_else(|| {
            let trimmed = config.api_key.trim();
            (!trimmed.is_empty()).then(|| SecretString::from(trimmed.to_owned()))
        });

    match config.provider {
        TranslationProvider::Gtx => Err(GlissError::new(
            ErrorCode::Config,
            "GTX provider should be handled by gtx_client, not llm_client.",
        )),
        TranslationProvider::Deepl => Err(GlissError::new(
            ErrorCode::Config,
            "DeepL provider should be handled by deepl_client, not llm_client.",
        )),
        TranslationProvider::OpenaiCompatible => {
            let url = resolve_openai_url(&config.endpoint)?;
            let is_local = is_localhost_url(&url);
            if resolved_secret.is_none() && !is_local {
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
                bearer_token: resolved_secret,
                gemini_api_key: None,
                body,
                provider_label: "OpenAI-compatible provider",
            })
        }
        TranslationProvider::Gemini => {
            let Some(gemini_api_key) = resolved_secret else {
                return Err(GlissError::new(
                    ErrorCode::Config,
                    "API key is required for Gemini.",
                ));
            };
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
                gemini_api_key: Some(gemini_api_key),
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
                bearer_token: resolved_secret,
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
        TranslationProvider::Gtx | TranslationProvider::Deepl => None,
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
    validate_gemini_model(model)?;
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

fn validate_gemini_model(model: &str) -> Result<(), GlissError> {
    if model.is_empty()
        || model.contains("..")
        || model
            .chars()
            .any(|ch| matches!(ch, '/' | '\\' | '?' | '#') || ch.is_whitespace() || ch.is_control())
    {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid Gemini model segment '{model}'."),
        ));
    }
    Ok(())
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
    if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid AI provider endpoint URL '{url}': contains whitespace or control characters."),
        ));
    }
    let parsed = Url::parse(url).map_err(|err| {
        GlissError::new(
            ErrorCode::Config,
            format!("Invalid AI provider endpoint URL '{url}': {err}"),
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!(
                "Invalid AI provider endpoint URL '{url}': only http and https schemes are allowed."
            ),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid AI provider endpoint URL '{url}': host is missing."),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!(
                "Invalid AI provider endpoint URL '{url}': embedded credentials are not allowed."
            ),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid AI provider endpoint URL '{url}': query strings and fragments are not allowed."),
        ));
    }
    Ok(parsed)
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
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let req = prepare_request("Halo tim", Direction::IdEn, ReplyTone::Casual, &cfg, true)
            .expect("prepare openai");
        assert_eq!(req.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(
            req.bearer_token.as_ref().map(ExposeSecret::expose_secret),
            Some("sk-test")
        );
        assert_eq!(req.body["model"], "gpt-4o-mini");

        let debug = format!("{req:?}");
        assert!(!debug.contains("sk-test"));
        assert!(debug.contains("Secret"));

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
            has_api_key: false,
            fallback_to_gtx: true,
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
        assert_eq!(
            req.gemini_api_key.as_ref().map(ExposeSecret::expose_secret),
            Some("AIza-test")
        );
        let debug = format!("{req:?}");
        assert!(!debug.contains("AIza-test"));
        assert!(debug.contains("Secret"));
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
            has_api_key: false,
            fallback_to_gtx: true,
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
        assert!(req.bearer_token.is_none());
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
            has_api_key: false,
            fallback_to_gtx: true,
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

    #[test]
    fn rejects_non_http_schemes_and_url_injection() {
        let bad_urls = [
            "file:///etc/passwd",
            "ftp://example.com/v1",
            "javascript:alert(1)",
            "https://user:pass@api.openai.com/v1",
            "https://api.openai.com/v1?redirect=evil",
            "https://api.openai.com/v1#fragment",
        ];
        for url in bad_urls {
            assert_eq!(
                validate_url(url).expect_err(url).code,
                ErrorCode::Config,
                "validate_url should reject {url}"
            );
            assert_eq!(
                resolve_openai_url(url).expect_err(url).code,
                ErrorCode::Config
            );
            assert_eq!(
                resolve_ollama_url(url).expect_err(url).code,
                ErrorCode::Config
            );
            assert_eq!(
                resolve_gemini_url(url, "gemini-2.5-flash")
                    .expect_err(url)
                    .code,
                ErrorCode::Config
            );
        }
    }

    #[test]
    fn rejects_dangerous_gemini_model_segments() {
        let bad_models = [
            "",
            "../evil",
            "models/gemini-2.5-flash",
            "gemini\\evil",
            "gemini?key=leak",
            "gemini#frag",
            "gemini flash",
            "gemini\tflash",
        ];
        for model in bad_models {
            let err = resolve_gemini_url("", model).expect_err("bad model must fail");
            assert_eq!(err.code, ErrorCode::Config, "model: {model:?}");
        }
        assert!(resolve_gemini_url("", "gemini-2.5-flash").is_ok());
    }

    #[test]
    fn retry_backoff_delays_follow_200ms_then_400ms() {
        assert_eq!(retry_backoff_delay(0), Duration::from_millis(200));
        assert_eq!(retry_backoff_delay(1), Duration::from_millis(400));
    }

    async fn read_http_req(stream: &mut tokio::net::TcpStream) -> String {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 4096];
        let mut raw = Vec::new();
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                        let content_len = header
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if raw.len() >= pos + 4 + content_len {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&raw).into_owned()
    }

    async fn write_http_resp(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
        use tokio::io::AsyncWriteExt;
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes()).await;
        let _ = stream.shutdown().await;
    }

    #[tokio::test]
    async fn retries_transient_5xx_and_does_not_retry_4xx() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        // 1. Two 503s followed by 200 OK -> succeeds on attempt 3.
        let listener_5xx = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_5xx = listener_5xx.local_addr().unwrap();
        let hits_5xx = Arc::new(AtomicUsize::new(0));
        let hits_5xx_srv = Arc::clone(&hits_5xx);
        let server_5xx = tokio::spawn(async move {
            for idx in 0..3 {
                let (mut s, _) = listener_5xx.accept().await.unwrap();
                let _ = read_http_req(&mut s).await;
                hits_5xx_srv.fetch_add(1, Ordering::SeqCst);
                if idx < 2 {
                    write_http_resp(&mut s, "503 Service Unavailable", "").await;
                } else {
                    write_http_resp(
                        &mut s,
                        "200 OK",
                        r#"{"choices":[{"message":{"content":"Recovered"}}]}"#,
                    )
                    .await;
                }
            }
        });

        let client = LlmClient::new().expect("llm client");
        let cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: format!("http://{addr_5xx}/v1"),
            model: "gpt-4o-mini".to_owned(),
            api_key: "sk-local".to_owned(),
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let out = client
            .translate_with_tone("halo", Direction::IdEn, ReplyTone::Casual, &cfg, false)
            .await
            .expect("should recover on attempt 3");
        assert_eq!(out, "Recovered");
        assert_eq!(hits_5xx.load(Ordering::SeqCst), 3);
        server_5xx.await.unwrap();

        // 2. Three consecutive 503s -> fails after exactly 3 attempts.
        let listener_fail = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_fail = listener_fail.local_addr().unwrap();
        let hits_fail = Arc::new(AtomicUsize::new(0));
        let hits_fail_srv = Arc::clone(&hits_fail);
        let server_fail = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut s, _) = listener_fail.accept().await.unwrap();
                let _ = read_http_req(&mut s).await;
                hits_fail_srv.fetch_add(1, Ordering::SeqCst);
                write_http_resp(&mut s, "502 Bad Gateway", "").await;
            }
        });
        let cfg_fail = AiProviderConfig {
            endpoint: format!("http://{addr_fail}/v1"),
            ..cfg.clone()
        };
        let err_fail = client
            .translate_with_tone("halo", Direction::IdEn, ReplyTone::Casual, &cfg_fail, false)
            .await
            .expect_err("must fail after 3 attempts");
        assert_eq!(err_fail.code, ErrorCode::Network);
        assert_eq!(hits_fail.load(Ordering::SeqCst), 3);
        server_fail.await.unwrap();

        // 3. HTTP 400 / 401 / 429 must NOT be retried.
        for status in [
            "400 Bad Request",
            "401 Unauthorized",
            "429 Too Many Requests",
        ] {
            let listener_4xx = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr_4xx = listener_4xx.local_addr().unwrap();
            let hits_4xx = Arc::new(AtomicUsize::new(0));
            let hits_4xx_srv = Arc::clone(&hits_4xx);
            let server_4xx = tokio::spawn(async move {
                let (mut s, _) = listener_4xx.accept().await.unwrap();
                let _ = read_http_req(&mut s).await;
                hits_4xx_srv.fetch_add(1, Ordering::SeqCst);
                write_http_resp(&mut s, status, "").await;
            });
            let cfg_4xx = AiProviderConfig {
                endpoint: format!("http://{addr_4xx}/v1"),
                ..cfg.clone()
            };
            let err_4xx = client
                .translate_with_tone("halo", Direction::IdEn, ReplyTone::Casual, &cfg_4xx, false)
                .await
                .expect_err("4xx must fail");
            assert_eq!(err_4xx.code, ErrorCode::Network);
            assert_eq!(
                hits_4xx.load(Ordering::SeqCst),
                1,
                "status {status} must not be retried"
            );
            server_4xx.await.unwrap();
        }
    }

    #[tokio::test]
    async fn rejects_oversized_llm_response_without_retrying() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let _ = read_http_req(&mut s).await;
            hits_srv.fetch_add(1, Ordering::SeqCst);
            let declared = MAX_HTTP_RESPONSE_BYTES + 1;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
            );
            let _ = s.write_all(header.as_bytes()).await;
            let _ = s.shutdown().await;
        });

        let client = LlmClient::new().expect("llm client");
        let cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: format!("http://{addr}/v1"),
            model: "gpt-4o-mini".to_owned(),
            api_key: "sk-local".to_owned(),
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let err = client
            .translate_with_tone("halo", Direction::IdEn, ReplyTone::Casual, &cfg, false)
            .await
            .expect_err("oversized body must fail");
        assert_eq!(err.code, ErrorCode::Network);
        assert!(err.message.contains("maximum allowed size"));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        server.await.unwrap();
    }

    #[test]
    fn parses_structured_lexicon_json_markdown_fences_and_plain_text_fallback() {
        let raw_json = r#"{
            "translation": "idempoten",
            "phonetic": "/ˌaɪ.demˈpoʊ.tənt/",
            "partOfSpeech": "Adjective",
            "definition": "Producing the same result on repeated calls.",
            "synonyms": ["repeatable", "idempoten", "consistent", "Repeatable"],
            "example": "DELETE requests should be idempotent.",
            "detectedSourceLang": "en-US"
        }"#;
        let parsed = parse_lexicon_output(raw_json);
        assert_eq!(parsed.translated_text, "idempoten");
        assert_eq!(parsed.phonetic.as_deref(), Some("/ˌaɪ.demˈpoʊ.tənt/"));
        assert_eq!(parsed.part_of_speech.as_deref(), Some("adjective"));
        assert_eq!(parsed.detected_source_lang.as_deref(), Some("en"));
        let lex = parsed.lexicon.expect("lexicon must be populated");
        assert_eq!(lex.synonyms, vec!["repeatable", "consistent"]);
        assert_eq!(
            lex.definition.as_deref(),
            Some("Producing the same result on repeated calls.")
        );
        assert_eq!(
            lex.example.as_deref(),
            Some("DELETE requests should be idempotent.")
        );

        let fenced = "```json\n{\"translation\":\"halo\",\"phonetic\":null,\"partOfSpeech\":\"interjection\",\"definition\":null,\"synonyms\":null,\"example\":null,\"detectedSourceLang\":\"en\"}\n```";
        let parsed_fenced = parse_lexicon_output(fenced);
        assert_eq!(parsed_fenced.translated_text, "halo");
        assert_eq!(
            parsed_fenced.part_of_speech.as_deref(),
            Some("interjection")
        );
        assert!(parsed_fenced.lexicon.is_none());

        let plain_fence = "```\n{\"translation\":\"cepat\"}\n```";
        assert_eq!(parse_lexicon_output(plain_fence).translated_text, "cepat");

        let prose = "Here is the translation: cepat dan rapi.";
        let fallback = parse_lexicon_output(prose);
        assert_eq!(fallback.translated_text, prose);
        assert!(fallback.lexicon.is_none());
        assert!(fallback.phonetic.is_none());

        let broken_json = r#"{"translation": "incomplete"#;
        assert_eq!(
            parse_lexicon_output(broken_json).translated_text,
            broken_json
        );
    }

    #[test]
    fn sentence_prompt_includes_idiomatic_instruction_and_glossary() {
        let glossary = vec![
            GlossaryRule {
                term: "Gliss".to_owned(),
                replacement: String::new(),
            },
            GlossaryRule {
                term: "retry handler".to_owned(),
                replacement: "handler ulang".to_owned(),
            },
        ];
        let prompt =
            build_system_prompt_with_glossary("en", "id", ReplyTone::Casual, true, &glossary);
        assert!(prompt.contains("idiomatically and naturally"));
        assert!(prompt.contains("<__GL_0__>"));
        assert!(prompt.contains("Gliss (keep verbatim)"));
        assert!(prompt.contains("retry handler -> handler ulang"));

        let lex_prompt =
            build_lexicon_system_prompt("en", "id", ReplyTone::Formal, false, &glossary);
        assert!(lex_prompt.contains("\"partOfSpeech\""));
        assert!(lex_prompt.contains("\"detectedSourceLang\""));
        assert!(lex_prompt.contains("retry handler -> handler ulang"));
    }

    #[tokio::test]
    async fn translate_rich_uses_lexicon_mode_for_short_words_and_idiomatic_mode_for_sentences() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut captured = Vec::new();
            for idx in 0..2 {
                let (mut s, _) = listener.accept().await.unwrap();
                let req = read_http_req(&mut s).await;
                captured.push(req);
                let body = if idx == 0 {
                    r#"{"choices":[{"message":{"content":"```json\n{\"translation\":\"tangguh\",\"phonetic\":\"/rɪˈzɪl.jənt/\",\"partOfSpeech\":\"adjective\",\"definition\":\"Able to recover quickly\",\"synonyms\":[\"tough\",\"durable\"],\"example\":\"The queue is resilient.\",\"detectedSourceLang\":\"en\"}\n```"}}]}"#
                } else {
                    r#"{"choices":[{"message":{"content":"Jangan ragu untuk menghubungi saya kapan saja."}}]}"#
                };
                write_http_resp(&mut s, "200 OK", body).await;
            }
            captured
        });

        let client = LlmClient::new().expect("llm client");
        let cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: format!("http://{addr}/v1"),
            model: "gpt-4o-mini".to_owned(),
            api_key: "sk-local".to_owned(),
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let glossary = vec![GlossaryRule {
            term: "circuit breaker".to_owned(),
            replacement: String::new(),
        }];

        let short_out = client
            .translate_rich(LlmTranslateParams {
                text: "resilient",
                source_lang: "auto",
                target_lang: "id",
                tone: ReplyTone::Casual,
                config: &cfg,
                api_key_override: None,
                preserve_placeholders: false,
                custom_glossary: &glossary,
            })
            .await
            .expect("short lexicon query");
        assert_eq!(short_out.translated_text, "tangguh");
        assert_eq!(short_out.phonetic.as_deref(), Some("/rɪˈzɪl.jənt/"));
        assert_eq!(short_out.part_of_speech.as_deref(), Some("adjective"));
        assert_eq!(short_out.detected_source_lang.as_deref(), Some("en"));
        assert_eq!(
            short_out.lexicon.expect("lexicon").synonyms,
            vec!["tough", "durable"]
        );

        let sentence_out = client
            .translate_rich(LlmTranslateParams {
                text: "Please feel free to reach out to me whenever you need help.",
                source_lang: "en",
                target_lang: "id",
                tone: ReplyTone::Formal,
                config: &cfg,
                api_key_override: None,
                preserve_placeholders: true,
                custom_glossary: &glossary,
            })
            .await
            .expect("sentence query");
        assert_eq!(
            sentence_out.translated_text,
            "Jangan ragu untuk menghubungi saya kapan saja."
        );
        assert!(sentence_out.lexicon.is_none());

        let captured = server.await.unwrap();
        assert!(captured[0].contains("partOfSpeech"));
        assert!(captured[1].contains("idiomatically and naturally"));
        assert!(captured[1].contains("circuit breaker (keep verbatim)"));
    }
}
