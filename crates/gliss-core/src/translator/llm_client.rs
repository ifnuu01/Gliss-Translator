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
    language_display_name, normalize_language_code, provider_display_label, AiProviderConfig,
    Direction, GlossaryRule, ReplyTone, TranslationProvider,
};
use crate::ipc::{ErrorCode, GlissError, LexiconInfo};
use crate::models::ProviderModelInfo;
use crate::translator::gtx_client::{
    build_http_client, is_short_lexicon_query, map_reqwest_error_with_timeout, read_json_bounded,
    read_sanitized_http_error, shared_http_client, split_into_chunks, BoundedReadError,
    GTX_ATTEMPT_TIMEOUT_SECS, MAX_CHUNK_CHARS, MAX_HTTP_RESPONSE_BYTES,
};
use crate::translator::model_discovery::{
    parse_gemini_models, parse_ollama_models, parse_openai_models, resolve_gemini_models_url,
    resolve_ollama_tags_url, resolve_openai_models_url, GeminiModelsResponse, OllamaTagsResponse,
    OpenAiModelsResponse,
};
use crate::translator::ProviderTranslation;

const MAX_GLOSSARY_PROMPT_RULES: usize = 25;
const MAX_LEXICON_SYNONYMS: usize = 6;

pub const DEFAULT_OPENAI_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
pub const DEFAULT_GEMINI_ENDPOINT: &str = "https://generativelanguage.googleapis.com";
pub const DEFAULT_OLLAMA_ENDPOINT: &str = "http://localhost:11434";
/// Per-request timeout for cloud LLM and DeepL translation calls (seconds).
pub const LLM_CLOUD_TIMEOUT_SECS: u64 = 15;
/// Per-request timeout for local Ollama translation calls (allows cold model load).
pub const OLLAMA_TIMEOUT_SECS: u64 = 25;
/// Per-request timeout for dynamic model discovery endpoints (seconds).
pub const MODEL_LIST_TIMEOUT_SECS: u64 = 10;
/// Maximum number of attempts for transient LLM request failures (200ms -> 400ms backoff).
pub const LLM_MAX_ATTEMPTS: usize = 3;
/// Base retry backoff delay in milliseconds before the second attempt.
pub const LLM_RETRY_BASE_DELAY_MS: u64 = 200;

/// Returns the per-request HTTP timeout in seconds for the given translation provider.
pub const fn provider_timeout_secs(provider: TranslationProvider) -> u64 {
    match provider {
        TranslationProvider::Ollama => OLLAMA_TIMEOUT_SECS,
        TranslationProvider::OpenaiCompatible
        | TranslationProvider::Gemini
        | TranslationProvider::Deepl => LLM_CLOUD_TIMEOUT_SECS,
        TranslationProvider::Gtx => GTX_ATTEMPT_TIMEOUT_SECS,
    }
}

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
    pub provider_label: String,
    pub timeout_secs: u64,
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

    /// Fetches the live model catalog from OpenAI-compatible, Gemini, or Ollama endpoints.
    ///
    /// Returns an empty list for DeepL and Google GTX because they do not use user-selectable
    /// model IDs.
    pub async fn list_models(
        &self,
        config: &AiProviderConfig,
        api_key: Option<&SecretString>,
    ) -> Result<Vec<ProviderModelInfo>, GlissError> {
        let resolved_secret: Option<SecretString> = api_key
            .and_then(|s| {
                let trimmed = s.expose_secret().trim();
                (!trimmed.is_empty()).then(|| SecretString::from(trimmed.to_owned()))
            })
            .or_else(|| {
                let trimmed = config.api_key.trim();
                (!trimmed.is_empty()).then(|| SecretString::from(trimmed.to_owned()))
            });
        let label = provider_display_label(config);

        match config.provider {
            TranslationProvider::OpenaiCompatible => {
                let url = resolve_openai_models_url(&config.endpoint)?;
                let mut req = self
                    .client
                    .get(&url)
                    .timeout(Duration::from_secs(MODEL_LIST_TIMEOUT_SECS));
                if let Some(ref bearer) = resolved_secret {
                    req = req.bearer_auth(bearer.expose_secret());
                }
                let response = req.send().await.map_err(|err| {
                    map_reqwest_error_with_timeout(&err, &label, MODEL_LIST_TIMEOUT_SECS)
                })?;
                let status = response.status();
                if matches!(
                    status,
                    reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN
                ) && resolved_secret.is_none()
                {
                    return Err(GlissError::new(
                        ErrorCode::Config,
                        format!(
                            "API key required to load models from {label}. Save your API key first."
                        ),
                    ));
                }
                if !status.is_success() {
                    return Err(read_sanitized_http_error(response, &label).await);
                }
                let payload: OpenAiModelsResponse =
                    read_json_bounded(response, MAX_HTTP_RESPONSE_BYTES)
                        .await
                        .map_err(|err| map_model_list_read_error(err, &label))?;
                Ok(parse_openai_models(payload))
            }
            TranslationProvider::Gemini => {
                let Some(ref gemini_key) = resolved_secret else {
                    return Err(GlissError::new(
                        ErrorCode::Config,
                        "API key required to load models from Gemini. Save your API key first.",
                    ));
                };
                let url = resolve_gemini_models_url(&config.endpoint)?;
                let response = self
                    .client
                    .get(&url)
                    .timeout(Duration::from_secs(MODEL_LIST_TIMEOUT_SECS))
                    .header("x-goog-api-key", gemini_key.expose_secret())
                    .send()
                    .await
                    .map_err(|err| {
                        map_reqwest_error_with_timeout(&err, &label, MODEL_LIST_TIMEOUT_SECS)
                    })?;
                if !response.status().is_success() {
                    return Err(read_sanitized_http_error(response, &label).await);
                }
                let payload: GeminiModelsResponse =
                    read_json_bounded(response, MAX_HTTP_RESPONSE_BYTES)
                        .await
                        .map_err(|err| map_model_list_read_error(err, &label))?;
                Ok(parse_gemini_models(payload))
            }
            TranslationProvider::Ollama => {
                let url = resolve_ollama_tags_url(&config.endpoint)?;
                let mut req = self
                    .client
                    .get(&url)
                    .timeout(Duration::from_secs(MODEL_LIST_TIMEOUT_SECS));
                if let Some(ref bearer) = resolved_secret {
                    req = req.bearer_auth(bearer.expose_secret());
                }
                let response = req.send().await.map_err(|err| {
                    map_reqwest_error_with_timeout(&err, &label, MODEL_LIST_TIMEOUT_SECS)
                })?;
                if !response.status().is_success() {
                    return Err(read_sanitized_http_error(response, &label).await);
                }
                let payload: OllamaTagsResponse =
                    read_json_bounded(response, MAX_HTTP_RESPONSE_BYTES)
                        .await
                        .map_err(|err| map_model_list_read_error(err, &label))?;
                Ok(parse_ollama_models(payload))
            }
            TranslationProvider::Deepl | TranslationProvider::Gtx => Ok(Vec::new()),
        }
    }

    async fn send_prepared_with_retry(
        &self,
        prepared: &PreparedLlmRequest,
    ) -> Result<Value, GlissError> {
        for attempt in 0..LLM_MAX_ATTEMPTS {
            let mut req = self
                .client
                .post(&prepared.url)
                .timeout(Duration::from_secs(prepared.timeout_secs))
                .json(&prepared.body);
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
                        let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                        tracing::warn!(
                            provider = %prepared.provider_label,
                            attempt = attempt + 1,
                            max_attempts = LLM_MAX_ATTEMPTS,
                            delay_ms,
                            "Transient LLM transport error; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_reqwest_error_with_timeout(
                        &err,
                        &prepared.provider_label,
                        prepared.timeout_secs,
                    ));
                }
            };

            let status = response.status();
            if status.is_server_error() {
                if attempt + 1 < LLM_MAX_ATTEMPTS {
                    let delay = retry_backoff_delay(attempt);
                    let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                    tracing::warn!(
                        provider = %prepared.provider_label,
                        status = status.as_u16(),
                        attempt = attempt + 1,
                        max_attempts = LLM_MAX_ATTEMPTS,
                        delay_ms,
                        "Transient LLM 5xx status; retrying"
                    );
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(read_sanitized_http_error(response, &prepared.provider_label).await);
            }
            if !status.is_success() {
                return Err(read_sanitized_http_error(response, &prepared.provider_label).await);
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
                        let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                        tracing::warn!(
                            provider = %prepared.provider_label,
                            attempt = attempt + 1,
                            max_attempts = LLM_MAX_ATTEMPTS,
                            delay_ms,
                            "Transient LLM body read error; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_reqwest_error_with_timeout(
                        &err,
                        &prepared.provider_label,
                        prepared.timeout_secs,
                    ));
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
                provider_label: provider_display_label(config),
                timeout_secs: provider_timeout_secs(config.provider),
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
            let mut generation_config = json!({
                "temperature": 0.2
            });
            if is_gemini_3_model(model) {
                generation_config["thinkingConfig"] = json!({
                    "thinkingLevel": "low"
                });
            }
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
                "generationConfig": generation_config
            });
            Ok(PreparedLlmRequest {
                url,
                bearer_token: None,
                gemini_api_key: Some(gemini_api_key),
                body,
                provider_label: provider_display_label(config),
                timeout_secs: provider_timeout_secs(config.provider),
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
                provider_label: provider_display_label(config),
                timeout_secs: provider_timeout_secs(config.provider),
            })
        }
    }
}

fn is_gemini_3_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    let stripped = lower.strip_prefix("models/").unwrap_or(&lower);
    stripped.starts_with("gemini-3")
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
                    .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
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

pub(crate) fn validate_url(url: &str) -> Result<Url, GlissError> {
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

fn map_model_list_read_error(err: BoundedReadError, provider_label: &str) -> GlissError {
    match err {
        BoundedReadError::TooLarge { limit } => GlissError::new(
            ErrorCode::Network,
            format!("{provider_label} response exceeded maximum allowed size ({limit} bytes)."),
        ),
        BoundedReadError::Transport(transport_err) => {
            map_reqwest_error_with_timeout(&transport_err, provider_label, MODEL_LIST_TIMEOUT_SECS)
        }
        BoundedReadError::InvalidJson(json_err) => GlissError::new(
            ErrorCode::Network,
            format!("{provider_label} returned invalid JSON: {json_err}"),
        ),
    }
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

    #[test]
    fn gemini_skips_thought_parts_and_sets_low_thinking_level_for_gemini_3() {
        let g25_cfg = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            endpoint: String::new(),
            model: "gemini-2.5-flash".to_owned(),
            api_key: "AIza-test".to_owned(),
            has_api_key: true,
            fallback_to_gtx: true,
        };
        let req25 = prepare_request("Halo", Direction::IdEn, ReplyTone::Casual, &g25_cfg, false)
            .expect("prepare gemini 2.5");
        assert!(req25.body["generationConfig"]
            .get("thinkingConfig")
            .is_none());
        assert_eq!(req25.provider_label, "Gemini");
        assert_eq!(req25.timeout_secs, 15);

        for model in ["gemini-3-flash-preview", "GEMINI-3.0-PRO"] {
            let cfg = AiProviderConfig {
                model: model.to_owned(),
                ..g25_cfg.clone()
            };
            let req = prepare_request("Halo", Direction::IdEn, ReplyTone::Casual, &cfg, false)
                .expect("prepare gemini 3");
            assert_eq!(
                req.body["generationConfig"]["thinkingConfig"]["thinkingLevel"], "low",
                "model: {model}"
            );
        }
        assert!(is_gemini_3_model("models/gemini-3-pro"));
        assert!(!is_gemini_3_model("models/gemini-2.5-pro"));

        let parsed = parse_llm_response(
            TranslationProvider::Gemini,
            &json!({
                "candidates": [{
                    "content": {
                        "parts": [
                            { "thought": true, "text": "Let me analyze the nuance..." },
                            { "thought": false, "text": "Hello " },
                            { "text": "world!" }
                        ]
                    }
                }]
            }),
        )
        .expect("parse gemini without thought");
        assert_eq!(parsed, "Hello world!");

        let thought_only = parse_llm_response(
            TranslationProvider::Gemini,
            &json!({
                "candidates": [{
                    "content": {
                        "parts": [
                            { "thought": true, "text": "Internal reasoning only" }
                        ]
                    }
                }]
            }),
        )
        .expect_err("thought-only response must be treated as empty");
        assert_eq!(thought_only.code, ErrorCode::Network);
    }

    #[test]
    fn provider_labels_and_timeouts_match_spec() {
        assert_eq!(provider_timeout_secs(TranslationProvider::Ollama), 25);
        assert_eq!(
            provider_timeout_secs(TranslationProvider::OpenaiCompatible),
            15
        );
        assert_eq!(provider_timeout_secs(TranslationProvider::Gemini), 15);
        assert_eq!(provider_timeout_secs(TranslationProvider::Deepl), 15);
        assert_eq!(
            provider_timeout_secs(TranslationProvider::Gtx),
            GTX_ATTEMPT_TIMEOUT_SECS
        );
        assert_eq!(MODEL_LIST_TIMEOUT_SECS, 10);

        for (endpoint, expected_label) in [
            ("https://api.groq.com/openai/v1", "Groq"),
            ("https://api.deepseek.com/v1", "DeepSeek"),
            ("https://openrouter.ai/api/v1", "OpenRouter"),
            ("https://api.openai.com/v1", "OpenAI"),
        ] {
            let cfg = AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: endpoint.to_owned(),
                model: "m".to_owned(),
                api_key: "sk-x".to_owned(),
                has_api_key: true,
                fallback_to_gtx: true,
            };
            let req = prepare_request("hi", Direction::EnId, ReplyTone::Casual, &cfg, false)
                .expect("prepare");
            assert_eq!(req.provider_label, expected_label);
            assert_eq!(req.timeout_secs, 15);
        }

        let ollama_cfg = AiProviderConfig {
            provider: TranslationProvider::Ollama,
            endpoint: String::new(),
            model: "translategemma:4b".to_owned(),
            api_key: String::new(),
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let ollama_req =
            prepare_request("hi", Direction::EnId, ReplyTone::Casual, &ollama_cfg, false)
                .expect("prepare ollama");
        assert_eq!(ollama_req.provider_label, "Ollama");
        assert_eq!(ollama_req.timeout_secs, 25);
    }

    #[tokio::test]
    async fn send_prepared_returns_sanitized_http_error_without_leaking_key() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let _ = read_http_req(&mut s).await;
            write_http_resp(
                &mut s,
                "404 Not Found",
                r#"{"error":{"message":"The model `llama-3.3-70b-versatile`\n does not exist"}}"#,
            )
            .await;
        });

        let secret_key = "gsk-do-not-leak-me";
        let client = LlmClient::new().expect("client");
        let prepared = PreparedLlmRequest {
            url: format!("http://{addr}/openai/v1/chat/completions"),
            bearer_token: Some(SecretString::from(secret_key)),
            gemini_api_key: None,
            body: json!({ "model": "llama-3.3-70b-versatile" }),
            provider_label: "Groq".to_owned(),
            timeout_secs: 15,
        };
        let err = client
            .send_prepared_with_retry(&prepared)
            .await
            .expect_err("404 must fail");
        assert_eq!(err.code, ErrorCode::Network);
        assert_eq!(
            err.message,
            "Groq returned HTTP 404: The model `llama-3.3-70b-versatile` does not exist"
        );
        assert!(!err.message.contains(secret_key));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn list_models_handles_openai_401_gemini_header_and_deepl_gtx_empty() {
        let client = LlmClient::new().expect("client");

        // 1. DeepL and GTX return empty lists without hitting the network.
        for provider in [TranslationProvider::Deepl, TranslationProvider::Gtx] {
            let cfg = AiProviderConfig {
                provider,
                ..AiProviderConfig::default()
            };
            let models = client.list_models(&cfg, None).await.expect("empty ok");
            assert!(models.is_empty());
        }

        // 2. Gemini missing key returns Config error immediately.
        let gemini_no_key = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            ..AiProviderConfig::default()
        };
        let err_gemini = client
            .list_models(&gemini_no_key, None)
            .await
            .expect_err("gemini requires key");
        assert_eq!(err_gemini.code, ErrorCode::Config);
        assert!(err_gemini.message.contains("API key required"));

        // 3. Gemini sends x-goog-api-key header and NEVER puts the key in the query string.
        let l_gem = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_gem = l_gem.local_addr().unwrap();
        let srv_gem = tokio::spawn(async move {
            let (mut s, _) = l_gem.accept().await.unwrap();
            let raw = read_http_req(&mut s).await;
            write_http_resp(
                &mut s,
                "200 OK",
                r#"{"models":[{"name":"models/gemini-2.5-flash","displayName":"Gemini 2.5 Flash","supportedGenerationMethods":["generateContent"]}]}"#,
            )
            .await;
            raw
        });
        let gem_cfg = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            endpoint: format!("http://{a_gem}"),
            ..AiProviderConfig::default()
        };
        let gem_secret = SecretString::from("AIza-header-only-secret");
        let gem_models = client
            .list_models(&gem_cfg, Some(&gem_secret))
            .await
            .expect("gemini list_models");
        assert_eq!(gem_models.len(), 1);
        assert_eq!(gem_models[0].id, "gemini-2.5-flash");
        let gem_req = srv_gem.await.unwrap();
        let gem_first_line = gem_req.lines().next().unwrap_or_default();
        assert!(
            gem_first_line.contains("/v1beta/models?pageSize=100"),
            "unexpected URI: {gem_first_line}"
        );
        assert!(
            !gem_first_line.contains("AIza-header-only-secret"),
            "API key leaked into query string: {gem_first_line}"
        );
        assert!(
            gem_req
                .to_ascii_lowercase()
                .contains("x-goog-api-key: aiza-header-only-secret"),
            "missing x-goog-api-key header: {gem_req}"
        );

        // 4. OpenAI-compatible 401 without API key returns Config error.
        let l_401 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_401 = l_401.local_addr().unwrap();
        let srv_401 = tokio::spawn(async move {
            let (mut s, _) = l_401.accept().await.unwrap();
            let _ = read_http_req(&mut s).await;
            write_http_resp(
                &mut s,
                "401 Unauthorized",
                r#"{"error":{"message":"No key"}}"#,
            )
            .await;
        });
        let oai_no_key = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: format!("http://{a_401}/v1/chat/completions"),
            ..AiProviderConfig::default()
        };
        let err_401 = client
            .list_models(&oai_no_key, None)
            .await
            .expect_err("401 without key must return Config error");
        assert_eq!(err_401.code, ErrorCode::Config);
        assert!(err_401.message.contains("API key required"));
        srv_401.await.unwrap();
    }

    #[tokio::test]
    async fn list_models_fetches_openai_with_bearer_and_ollama_tags_over_http() {
        let client = LlmClient::new().expect("client");

        // OpenAI-compatible: /chat/completions suffix stripped, Bearer sent, chat models only.
        let l_oai = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_oai = l_oai.local_addr().unwrap();
        let srv_oai = tokio::spawn(async move {
            let (mut s, _) = l_oai.accept().await.unwrap();
            let raw = read_http_req(&mut s).await;
            write_http_resp(
                &mut s,
                "200 OK",
                r#"{"data":[{"id":"whisper-large-v3","created":9},{"id":"llama-3.1-8b-instant","owned_by":"Meta","created":5},{"id":"qwen-qwq-32b","created":7}]}"#,
            )
            .await;
            raw
        });
        let oai_cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: format!("http://{a_oai}/openai/v1/chat/completions/"),
            ..AiProviderConfig::default()
        };
        let oai_secret = SecretString::from("gsk-bearer-secret");
        let oai_models = client
            .list_models(&oai_cfg, Some(&oai_secret))
            .await
            .expect("openai list_models");
        let oai_ids: Vec<&str> = oai_models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(oai_ids, vec!["qwen-qwq-32b", "llama-3.1-8b-instant"]);
        let oai_req = srv_oai.await.unwrap();
        let oai_first_line = oai_req.lines().next().unwrap_or_default();
        assert!(
            oai_first_line.starts_with("GET /openai/v1/models "),
            "unexpected request line: {oai_first_line}"
        );
        assert!(oai_req
            .to_ascii_lowercase()
            .contains("authorization: bearer gsk-bearer-secret"));

        // Ollama: no key needed, /api/chat suffix stripped to /api/tags.
        let l_oll = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_oll = l_oll.local_addr().unwrap();
        let srv_oll = tokio::spawn(async move {
            let (mut s, _) = l_oll.accept().await.unwrap();
            let raw = read_http_req(&mut s).await;
            write_http_resp(
                &mut s,
                "200 OK",
                r#"{"models":[{"name":"llama3.1:8b"},{"name":"translategemma:4b","details":{"parameter_size":"4B","family":"gemma3"}}]}"#,
            )
            .await;
            raw
        });
        let oll_cfg = AiProviderConfig {
            provider: TranslationProvider::Ollama,
            endpoint: format!("http://{a_oll}/api/chat"),
            ..AiProviderConfig::default()
        };
        let oll_models = client
            .list_models(&oll_cfg, None)
            .await
            .expect("ollama list_models");
        assert_eq!(oll_models[0].id, "translategemma:4b");
        assert_eq!(oll_models[0].label, "translategemma:4b (4B)");
        assert_eq!(oll_models[1].id, "llama3.1:8b");
        let oll_req = srv_oll.await.unwrap();
        assert!(
            oll_req.starts_with("GET /api/tags "),
            "unexpected: {oll_req}"
        );
    }
}
