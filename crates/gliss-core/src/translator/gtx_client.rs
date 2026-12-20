//! Async Google GTX translation client using `reqwest` (`native-tls` / schannel).
//!
//! Handles deterministic 8-second timeouts, clean chunking for inputs longer than 4500 chars
//! across paragraph/sentence boundaries, and extraction of multi-segment translations plus
//! phonetic (`dt=rm`) and part-of-speech (`dt=bd`) lexicon metadata.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::{Client, Response, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::config::{normalize_language_code, Direction};
use crate::ipc::{ErrorCode, GlissError, LexiconInfo};

pub const GTX_DEFAULT_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
pub const CLIENTS5_DEFAULT_ENDPOINT: &str = "https://clients5.google.com/translate_a/single";
pub const TRANSLATE_WEB_DEFAULT_ENDPOINT: &str = "https://translate.google.com/translate_a/single";
pub const MYMEMORY_DEFAULT_ENDPOINT: &str = "https://api.mymemory.translated.net/get";
pub const MYMEMORY_MAX_CHUNK_CHARS: usize = 500;
pub const GTX_ATTEMPT_TIMEOUT_SECS: u64 = 6;
pub const HTTP_CONNECT_TIMEOUT_SECS: u64 = 4;
pub const HTTP_TIMEOUT_SECS: u64 = 8;
pub const MAX_CHUNK_CHARS: usize = 4500;
/// Maximum HTTP response body size accepted from translation providers (2 MiB).
pub const MAX_HTTP_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum bytes read from a non-2xx HTTP error response body when extracting diagnostics.
pub(crate) const MAX_HTTP_ERROR_BODY_BYTES: usize = 4096;
/// Maximum Unicode scalar values included in a sanitized HTTP error detail string.
pub(crate) const MAX_HTTP_ERROR_DETAIL_CHARS: usize = 200;
const INITIAL_BODY_CAPACITY_CAP: usize = 64 * 1024;
const SHORT_LEXICON_MAX_WORDS: usize = 4;
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

static SHARED_HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

/// Error returned while reading and decoding a size-bounded HTTP response body.
pub(crate) enum BoundedReadError {
    TooLarge { limit: usize },
    Transport(reqwest::Error),
    InvalidJson(serde_json::Error),
}

/// Reads an HTTP response body chunk by chunk, failing once the accumulated payload exceeds
/// `max_bytes` so a hostile or misbehaving server cannot exhaust process memory.
pub(crate) async fn read_bytes_bounded(
    mut response: Response,
    max_bytes: usize,
) -> Result<Vec<u8>, BoundedReadError> {
    if let Some(len) = response.content_length() {
        if let Ok(expected) = usize::try_from(len) {
            if expected > max_bytes {
                return Err(BoundedReadError::TooLarge { limit: max_bytes });
            }
        } else {
            return Err(BoundedReadError::TooLarge { limit: max_bytes });
        }
    }

    let initial_cap = response
        .content_length()
        .and_then(|len| usize::try_from(len).ok())
        .map(|len| len.min(max_bytes).min(INITIAL_BODY_CAPACITY_CAP))
        .unwrap_or(0);
    let mut buf = Vec::with_capacity(initial_cap);

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(BoundedReadError::Transport)?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(BoundedReadError::TooLarge { limit: max_bytes });
        }
        buf.extend_from_slice(&chunk);
    }

    Ok(buf)
}

/// Reads a size-bounded HTTP response body and deserializes it as JSON.
pub(crate) async fn read_json_bounded<T: DeserializeOwned>(
    response: Response,
    max_bytes: usize,
) -> Result<T, BoundedReadError> {
    let bytes = read_bytes_bounded(response, max_bytes).await?;
    serde_json::from_slice(&bytes).map_err(BoundedReadError::InvalidJson)
}

/// Returns a process-wide shared `reqwest::Client` so top-level helpers reuse the connection pool.
pub fn shared_http_client() -> Result<Client, GlissError> {
    if let Some(existing) = SHARED_HTTP_CLIENT.get() {
        return Ok(existing.clone());
    }
    let built = build_http_client()?;
    Ok(SHARED_HTTP_CLIENT.get_or_init(|| built).clone())
}

fn ensure_http_url_scheme(url: &Url, label: &str, raw_endpoint: &str) -> Result<(), GlissError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid {label} endpoint URL '{raw_endpoint}': only http and https schemes are allowed."),
        ));
    }
    if url.host_str().is_none() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid {label} endpoint URL '{raw_endpoint}': host is missing."),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GtxMirror {
    pub endpoint: String,
    pub client_id: &'static str,
    pub dj1: bool,
}

fn default_gtx_mirrors() -> Vec<GtxMirror> {
    vec![
        GtxMirror {
            endpoint: CLIENTS5_DEFAULT_ENDPOINT.to_owned(),
            client_id: "dict-chrome-ex",
            dj1: true,
        },
        GtxMirror {
            endpoint: TRANSLATE_WEB_DEFAULT_ENDPOINT.to_owned(),
            client_id: "at",
            dj1: false,
        },
    ]
}

enum GtxAttemptOutcome {
    Success(GtxOutput),
    Retryable {
        error: GlissError,
        retry_connection_close: bool,
        fallback_eligible: bool,
    },
    Fatal(GlissError),
}

/// Parsed result returned by Google GTX.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GtxOutput {
    pub translated_text: String,
    pub phonetic: Option<String>,
    pub part_of_speech: Option<String>,
    pub detected_source_lang: Option<String>,
    pub lexicon: Option<LexiconInfo>,
}

/// A chunk paired with the separator that precedes it during reassembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChunk {
    pub separator_before: &'static str,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct GtxClient {
    client: Client,
    endpoint: String,
    mirrors: Vec<GtxMirror>,
    mymemory_endpoint: String,
}

impl GtxClient {
    pub fn new() -> Result<Self, GlissError> {
        Self::with_mirrors(
            GTX_DEFAULT_ENDPOINT,
            default_gtx_mirrors(),
            MYMEMORY_DEFAULT_ENDPOINT,
        )
    }

    /// Creates a `GtxClient` reusing an externally managed shared `reqwest::Client`.
    pub fn with_client(client: Client) -> Self {
        Self::with_client_and_mirrors(
            client,
            GTX_DEFAULT_ENDPOINT,
            default_gtx_mirrors(),
            MYMEMORY_DEFAULT_ENDPOINT,
        )
    }

    /// Creates a `GtxClient` with an externally managed `reqwest::Client` and custom endpoints.
    pub fn with_client_and_mirrors(
        client: Client,
        endpoint: impl Into<String>,
        mirrors: Vec<GtxMirror>,
        mymemory_endpoint: impl Into<String>,
    ) -> Self {
        Self {
            client,
            endpoint: endpoint.into(),
            mirrors,
            mymemory_endpoint: mymemory_endpoint.into(),
        }
    }

    pub fn with_endpoint(endpoint: impl Into<String>) -> Result<Self, GlissError> {
        Self::with_endpoints(endpoint, MYMEMORY_DEFAULT_ENDPOINT)
    }

    pub fn with_endpoints(
        endpoint: impl Into<String>,
        mymemory_endpoint: impl Into<String>,
    ) -> Result<Self, GlissError> {
        Self::with_mirrors(endpoint, Vec::new(), mymemory_endpoint)
    }

    pub fn with_mirrors(
        endpoint: impl Into<String>,
        mirrors: Vec<GtxMirror>,
        mymemory_endpoint: impl Into<String>,
    ) -> Result<Self, GlissError> {
        let client = build_http_client()?;
        Ok(Self::with_client_and_mirrors(
            client,
            endpoint,
            mirrors,
            mymemory_endpoint,
        ))
    }

    async fn translate_chunk_mymemory(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<GtxOutput, GlissError> {
        let url =
            build_mymemory_url_langs(&self.mymemory_endpoint, text, source_lang, target_lang)?;
        let response = self
            .client
            .get(url)
            .timeout(Duration::from_secs(GTX_ATTEMPT_TIMEOUT_SECS))
            .send()
            .await
            .map_err(|err| {
                map_reqwest_error_with_timeout(&err, "MyMemory", GTX_ATTEMPT_TIMEOUT_SECS)
            })?;

        let status = response.status();
        if !status.is_success() {
            return Err(map_http_status(status, "MyMemory"));
        }

        let payload: Value = read_json_bounded(response, MAX_HTTP_RESPONSE_BYTES)
            .await
            .map_err(|err| match err {
                BoundedReadError::TooLarge { limit } => GlissError::new(
                    ErrorCode::Network,
                    format!("MyMemory response exceeded maximum allowed size ({limit} bytes)."),
                ),
                BoundedReadError::Transport(transport_err) => map_reqwest_error_with_timeout(
                    &transport_err,
                    "MyMemory",
                    GTX_ATTEMPT_TIMEOUT_SECS,
                ),
                BoundedReadError::InvalidJson(json_err) => GlissError::new(
                    ErrorCode::Network,
                    format!("MyMemory returned invalid JSON: {json_err}"),
                ),
            })?;

        parse_mymemory_response(&payload)
    }

    async fn execute_gtx_attempt(
        &self,
        url: Url,
        include_lexicon: bool,
        dj1: bool,
        force_connection_close: bool,
    ) -> GtxAttemptOutcome {
        let mut req = self
            .client
            .get(url)
            .timeout(Duration::from_secs(GTX_ATTEMPT_TIMEOUT_SECS));
        if force_connection_close {
            req = req.header(reqwest::header::CONNECTION, "close");
        }

        let response = match req.send().await {
            Ok(resp) => resp,
            Err(err) => {
                return GtxAttemptOutcome::Retryable {
                    error: map_reqwest_error_with_timeout(
                        &err,
                        "Google Translate",
                        GTX_ATTEMPT_TIMEOUT_SECS,
                    ),
                    retry_connection_close: true,
                    fallback_eligible: true,
                };
            }
        };

        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return GtxAttemptOutcome::Retryable {
                error: map_http_status(status, "Google Translate"),
                retry_connection_close: false,
                fallback_eligible: true,
            };
        }
        if status.is_server_error() {
            return GtxAttemptOutcome::Retryable {
                error: map_http_status(status, "Google Translate"),
                retry_connection_close: true,
                fallback_eligible: true,
            };
        }
        if !status.is_success() {
            return GtxAttemptOutcome::Fatal(map_http_status(status, "Google Translate"));
        }

        let payload: Value = match read_json_bounded(response, MAX_HTTP_RESPONSE_BYTES).await {
            Ok(json) => json,
            Err(BoundedReadError::TooLarge { limit }) => {
                return GtxAttemptOutcome::Fatal(GlissError::new(
                    ErrorCode::Network,
                    format!(
                        "Google Translate response exceeded maximum allowed size ({limit} bytes)."
                    ),
                ));
            }
            Err(BoundedReadError::Transport(err)) => {
                return GtxAttemptOutcome::Retryable {
                    error: map_reqwest_error_with_timeout(
                        &err,
                        "Google Translate",
                        GTX_ATTEMPT_TIMEOUT_SECS,
                    ),
                    retry_connection_close: true,
                    fallback_eligible: true,
                };
            }
            Err(BoundedReadError::InvalidJson(err)) => {
                return GtxAttemptOutcome::Retryable {
                    error: GlissError::new(
                        ErrorCode::Network,
                        format!("Google Translate returned invalid JSON: {err}"),
                    ),
                    retry_connection_close: false,
                    fallback_eligible: true,
                };
            }
        };

        let parsed_res = if dj1 {
            parse_dj1_response(&payload, include_lexicon)
        } else {
            parse_gtx_response(&payload, include_lexicon)
        };
        match parsed_res {
            Ok(parsed) => GtxAttemptOutcome::Success(parsed),
            Err(err) => GtxAttemptOutcome::Retryable {
                error: err,
                retry_connection_close: false,
                fallback_eligible: true,
            },
        }
    }

    async fn execute_with_close_retry(
        &self,
        url: Url,
        include_lexicon: bool,
        dj1: bool,
    ) -> GtxAttemptOutcome {
        let first = self
            .execute_gtx_attempt(url.clone(), include_lexicon, dj1, false)
            .await;
        match first {
            GtxAttemptOutcome::Retryable {
                retry_connection_close: true,
                ..
            } => {
                self.execute_gtx_attempt(url, include_lexicon, dj1, true)
                    .await
            }
            other => other,
        }
    }

    async fn translate_chunk_with_resilience(
        &self,
        chunk_text: &str,
        source_lang: &str,
        target_lang: &str,
        include_lexicon: bool,
    ) -> Result<GtxOutput, GlissError> {
        let url = build_gtx_url_langs_with_lexicon(
            &self.endpoint,
            chunk_text,
            source_lang,
            target_lang,
            include_lexicon,
        )?;
        let outcome = self
            .execute_with_close_retry(url, include_lexicon, false)
            .await;

        if matches!(outcome, GtxAttemptOutcome::Success(_)) {
            if let GtxAttemptOutcome::Success(parsed) = outcome {
                return Ok(parsed);
            }
        }
        if let GtxAttemptOutcome::Fatal(err) = outcome {
            return Err(err);
        }

        if matches!(
            outcome,
            GtxAttemptOutcome::Retryable {
                fallback_eligible: true,
                ..
            }
        ) {
            for mirror in &self.mirrors {
                let Ok(mirror_url) = build_mirror_url(
                    mirror,
                    chunk_text,
                    source_lang,
                    target_lang,
                    include_lexicon,
                ) else {
                    continue;
                };
                match self
                    .execute_with_close_retry(mirror_url, include_lexicon, mirror.dj1)
                    .await
                {
                    GtxAttemptOutcome::Success(parsed) => return Ok(parsed),
                    GtxAttemptOutcome::Fatal(_) | GtxAttemptOutcome::Retryable { .. } => {}
                }
            }
        }

        let mymemory_allowed =
            source_lang != "auto" && !source_lang.eq_ignore_ascii_case(target_lang);

        match outcome {
            GtxAttemptOutcome::Success(parsed) => Ok(parsed),
            GtxAttemptOutcome::Fatal(err) => Err(err),
            GtxAttemptOutcome::Retryable {
                error,
                fallback_eligible: true,
                ..
            } if mymemory_allowed && chunk_text.chars().count() <= MYMEMORY_MAX_CHUNK_CHARS => {
                match self
                    .translate_chunk_mymemory(chunk_text, source_lang, target_lang)
                    .await
                {
                    Ok(fallback) => Ok(fallback),
                    Err(_) => Err(error),
                }
            }
            GtxAttemptOutcome::Retryable { error, .. } => Err(error),
        }
    }

    pub async fn translate(
        &self,
        text: &str,
        direction: Direction,
    ) -> Result<GtxOutput, GlissError> {
        let (source_lang, target_lang) = direction_to_langs(direction);
        self.translate_langs(text, source_lang, target_lang).await
    }

    pub async fn translate_langs(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<GtxOutput, GlissError> {
        if text.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }
        crate::translator::validate_text_length(text)?;

        let chunks = split_into_chunks(text, MAX_CHUNK_CHARS);
        let include_lexicon = chunks.len() == 1 && is_short_lexicon_query(text);
        let mut combined = String::with_capacity(text.len());
        let mut phonetic = None;
        let mut part_of_speech = None;
        let mut detected_source_lang = None;
        let mut lexicon = None;

        for (idx, chunk) in chunks.iter().enumerate() {
            let parsed = self
                .translate_chunk_with_resilience(
                    &chunk.text,
                    source_lang,
                    target_lang,
                    include_lexicon && idx == 0,
                )
                .await?;

            if idx > 0 {
                combined.push_str(chunk.separator_before);
            }
            combined.push_str(&parsed.translated_text);

            if idx == 0 {
                detected_source_lang = parsed.detected_source_lang;
            }
            if include_lexicon && idx == 0 {
                phonetic = parsed.phonetic;
                part_of_speech = parsed.part_of_speech;
                lexicon = parsed.lexicon;
            }
        }

        Ok(GtxOutput {
            translated_text: combined,
            phonetic,
            part_of_speech,
            detected_source_lang,
            lexicon,
        })
    }
}

/// Convenience wrapper for one-off async GTX translations reusing the shared HTTP client.
pub async fn translate(text: &str, direction: Direction) -> Result<GtxOutput, GlissError> {
    let client = GtxClient::with_client(shared_http_client()?);
    client.translate(text, direction).await
}

/// Shared HTTP client builder configured with `native-tls`, connect/idle/keepalive timeouts, and an 8-second default timeout.
pub fn build_http_client() -> Result<Client, GlissError> {
    Client::builder()
        .connect_timeout(Duration::from_secs(HTTP_CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .pool_idle_timeout(Duration::from_secs(10))
        .tcp_keepalive(Duration::from_secs(15))
        .user_agent(BROWSER_USER_AGENT)
        .build()
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Network,
                format!("Failed to initialize HTTP client: {err}"),
            )
        })
}

fn direction_to_langs(direction: Direction) -> (&'static str, &'static str) {
    match direction {
        Direction::EnId => ("en", "id"),
        Direction::IdEn => ("id", "en"),
    }
}

/// Builds a GTX request URL with `client=gtx`, language pair, `dt=t`, `dt=rm`, `dt=bd`, and `q`.
pub fn build_gtx_url(endpoint: &str, text: &str, direction: Direction) -> Result<Url, GlissError> {
    let (source_lang, target_lang) = direction_to_langs(direction);
    build_gtx_url_langs(endpoint, text, source_lang, target_lang)
}

/// Builds a GTX request URL for any `source_lang` (including `"auto"`) -> `target_lang`.
pub fn build_gtx_url_langs(
    endpoint: &str,
    text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Result<Url, GlissError> {
    build_gtx_url_langs_with_lexicon(endpoint, text, source_lang, target_lang, false)
}

/// Builds a GTX request URL optionally including `hl=en`, `dt=ss`, `dt=md`, and `dt=ex` for short lexicon queries.
pub fn build_gtx_url_langs_with_lexicon(
    endpoint: &str,
    text: &str,
    source_lang: &str,
    target_lang: &str,
    include_lexicon: bool,
) -> Result<Url, GlissError> {
    build_google_url_with_client(
        endpoint,
        "gtx",
        text,
        source_lang,
        target_lang,
        include_lexicon,
        false,
    )
}

fn build_mirror_url(
    mirror: &GtxMirror,
    text: &str,
    source_lang: &str,
    target_lang: &str,
    include_lexicon: bool,
) -> Result<Url, GlissError> {
    build_google_url_with_client(
        &mirror.endpoint,
        mirror.client_id,
        text,
        source_lang,
        target_lang,
        include_lexicon,
        mirror.dj1,
    )
}

fn build_google_url_with_client(
    endpoint: &str,
    client_id: &str,
    text: &str,
    source_lang: &str,
    target_lang: &str,
    include_lexicon: bool,
    dj1: bool,
) -> Result<Url, GlissError> {
    let mut params = vec![
        ("client", client_id),
        ("sl", source_lang),
        ("tl", target_lang),
        ("dt", "t"),
        ("dt", "rm"),
        ("dt", "bd"),
    ];
    if include_lexicon {
        params.push(("hl", "en"));
        params.push(("dt", "ss"));
        params.push(("dt", "md"));
        params.push(("dt", "ex"));
    }
    if dj1 {
        params.push(("dj", "1"));
    }
    params.push(("q", text));

    let url = Url::parse_with_params(endpoint, &params).map_err(|err| {
        GlissError::new(
            ErrorCode::Config,
            format!("Invalid GTX endpoint URL '{endpoint}': {err}"),
        )
    })?;
    ensure_http_url_scheme(&url, "GTX", endpoint)?;
    Ok(url)
}

/// Builds a MyMemory free fallback URL with `q` and `langpair` (`en|id` or `id|en`).
pub fn build_mymemory_url(
    endpoint: &str,
    text: &str,
    direction: Direction,
) -> Result<Url, GlissError> {
    let (source_lang, target_lang) = direction_to_langs(direction);
    build_mymemory_url_langs(endpoint, text, source_lang, target_lang)
}

/// Builds a MyMemory fallback URL for concrete `source_lang|target_lang`.
pub fn build_mymemory_url_langs(
    endpoint: &str,
    text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Result<Url, GlissError> {
    let langpair = format!("{source_lang}|{target_lang}");

    let url = Url::parse_with_params(endpoint, &[("q", text), ("langpair", langpair.as_str())])
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Config,
                format!("Invalid MyMemory endpoint URL '{endpoint}': {err}"),
            )
        })?;
    ensure_http_url_scheme(&url, "MyMemory", endpoint)?;
    Ok(url)
}

/// Parses MyMemory JSON responses, rejecting non-200 `responseStatus` or empty translations.
pub fn parse_mymemory_response(payload: &Value) -> Result<GtxOutput, GlissError> {
    let status_code = payload.get("responseStatus").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
    });

    if status_code != Some(200) {
        let code_label = status_code
            .map(|c| c.to_string())
            .unwrap_or_else(|| "unknown".to_owned());
        let details = payload
            .get("responseDetails")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let message = match details {
            Some(reason) => format!("MyMemory fallback returned status {code_label}: {reason}"),
            None => format!("MyMemory fallback returned status {code_label}."),
        };
        return Err(GlissError::new(ErrorCode::Network, message));
    }

    let translated = payload
        .get("responseData")
        .and_then(|data| data.get("translatedText"))
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| {
            GlissError::new(
                ErrorCode::Network,
                "MyMemory fallback returned an empty translation.",
            )
        })?;

    Ok(GtxOutput {
        translated_text: translated.to_owned(),
        phonetic: None,
        part_of_speech: None,
        detected_source_lang: None,
        lexicon: None,
    })
}

/// Strips inline HTML tags (`<b>`, `</b>`, etc.) and common entities into clean plain text.
pub fn strip_html_tags_and_entities(raw: &str) -> String {
    let mut stripped = String::with_capacity(raw.len());
    let mut inside_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            other if !inside_tag => stripped.push(other),
            _ => {}
        }
    }
    stripped
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_unique_synonym(
    synonyms: &mut Vec<String>,
    candidate: &str,
    translated_text: &str,
    max_items: usize,
) -> bool {
    let trimmed = candidate.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case(translated_text.trim())
        || synonyms
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(trimmed))
    {
        return synonyms.len() >= max_items;
    }
    synonyms.push(trimmed.to_owned());
    synonyms.len() >= max_items
}

fn extract_lexicon_info(
    root: &[Value],
    romanization: Option<&str>,
    translated_text: &str,
) -> Option<LexiconInfo> {
    const MAX_ARRAY_SYNONYMS: usize = 4;
    let mut synonyms: Vec<String> = Vec::new();
    if let Some(dict) = root.get(1).and_then(Value::as_array) {
        'dict_outer: for pos_group in dict {
            if let Some(words) = pos_group
                .as_array()
                .and_then(|arr| arr.get(1))
                .and_then(Value::as_array)
            {
                for word_val in words {
                    if let Some(word) = word_val.as_str() {
                        if push_unique_synonym(
                            &mut synonyms,
                            word,
                            translated_text,
                            MAX_ARRAY_SYNONYMS,
                        ) {
                            break 'dict_outer;
                        }
                    }
                }
            }
        }
    }

    if synonyms.len() < MAX_ARRAY_SYNONYMS {
        if let Some(syn_groups) = root.get(11).and_then(Value::as_array) {
            'outer: for group in syn_groups {
                let Some(entries) = group
                    .as_array()
                    .and_then(|g| g.get(1))
                    .and_then(Value::as_array)
                else {
                    continue;
                };
                for syn_bucket in entries {
                    let Some(words) = syn_bucket
                        .as_array()
                        .and_then(|b| b.first())
                        .and_then(Value::as_array)
                    else {
                        continue;
                    };
                    for word_val in words {
                        if let Some(word) = word_val.as_str() {
                            if push_unique_synonym(
                                &mut synonyms,
                                word,
                                translated_text,
                                MAX_ARRAY_SYNONYMS,
                            ) {
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }
    }

    let first_def_entry = root
        .get(12)
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_array)
        .and_then(|pos_block| pos_block.get(1))
        .and_then(Value::as_array)
        .and_then(|defs| defs.first())
        .and_then(Value::as_array);

    let definition = first_def_entry
        .and_then(|d| d.first())
        .and_then(Value::as_str)
        .map(strip_html_tags_and_entities)
        .filter(|s| !s.is_empty());

    let example_from_ex = root
        .get(13)
        .and_then(Value::as_array)
        .and_then(|ex_block| ex_block.first())
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .and_then(Value::as_array)
        .and_then(|item| item.first())
        .and_then(Value::as_str)
        .map(strip_html_tags_and_entities)
        .filter(|s| !s.is_empty());

    let example_from_def = first_def_entry
        .and_then(|d| d.get(2))
        .and_then(Value::as_str)
        .map(strip_html_tags_and_entities)
        .filter(|s| !s.is_empty());

    let clean_romanization = romanization
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let info = LexiconInfo {
        romanization: clean_romanization,
        definition,
        synonyms,
        example: example_from_ex.or(example_from_def),
    };
    (!info.is_empty()).then_some(info)
}

/// Parses Google Translate `dj=1` JSON object responses (used by `clients5.google.com`).
pub fn parse_dj1_response(payload: &Value, include_lexicon: bool) -> Result<GtxOutput, GlissError> {
    let obj = payload.as_object().ok_or_else(|| {
        GlissError::new(
            ErrorCode::Network,
            "Unexpected Google Translate dj=1 response shape (expected object).",
        )
    })?;

    let sentences = obj
        .get("sentences")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            GlissError::new(
                ErrorCode::Network,
                "Google Translate dj=1 response did not include sentences.",
            )
        })?;

    let mut translated = String::new();
    let mut phonetic = None;
    for sentence in sentences {
        if let Some(piece) = sentence.get("trans").and_then(Value::as_str) {
            translated.push_str(piece);
        }
        if include_lexicon && phonetic.is_none() {
            phonetic = sentence
                .get("src_translit")
                .and_then(Value::as_str)
                .or_else(|| sentence.get("translit").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
        }
    }

    if translated.trim().is_empty() {
        return Err(GlissError::new(
            ErrorCode::Network,
            "Google Translate dj=1 returned an empty translation.",
        ));
    }

    let detected_source_lang = obj
        .get("src")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| normalize_language_code(raw, false).unwrap_or_else(|| raw.to_ascii_lowercase()));

    let part_of_speech = if include_lexicon {
        obj.get("dict")
            .and_then(Value::as_array)
            .and_then(|d| d.first())
            .and_then(|g| g.get("pos"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let lexicon = if include_lexicon {
        const MAX_DJ1_SYNONYMS: usize = 6;
        let mut synonyms: Vec<String> = Vec::new();
        if let Some(dict) = obj.get("dict").and_then(Value::as_array) {
            'dict_loop: for pos_group in dict {
                if let Some(terms) = pos_group.get("terms").and_then(Value::as_array) {
                    for word_val in terms {
                        if let Some(word) = word_val.as_str() {
                            if push_unique_synonym(
                                &mut synonyms,
                                word,
                                &translated,
                                MAX_DJ1_SYNONYMS,
                            ) {
                                break 'dict_loop;
                            }
                        }
                    }
                }
            }
        }

        if synonyms.len() < MAX_DJ1_SYNONYMS {
            if let Some(synsets) = obj.get("synsets").and_then(Value::as_array) {
                'syn_outer: for group in synsets {
                    let Some(entries) = group.get("entry").and_then(Value::as_array) else {
                        continue;
                    };
                    for entry in entries {
                        let is_rare_or_archaic = entry
                            .get("label_info")
                            .and_then(|li| li.get("register"))
                            .and_then(Value::as_array)
                            .is_some_and(|regs| {
                                regs.iter().any(|r| {
                                    r.as_str().is_some_and(|s| {
                                        s.eq_ignore_ascii_case("archaic")
                                            || s.eq_ignore_ascii_case("rare")
                                    })
                                })
                            });
                        if is_rare_or_archaic {
                            continue;
                        }
                        let Some(words) = entry.get("synonym").and_then(Value::as_array) else {
                            continue;
                        };
                        for word_val in words {
                            if let Some(word) = word_val.as_str() {
                                if push_unique_synonym(
                                    &mut synonyms,
                                    word,
                                    &translated,
                                    MAX_DJ1_SYNONYMS,
                                ) {
                                    break 'syn_outer;
                                }
                            }
                        }
                    }
                }
            }
        }

        let first_def = obj
            .get("definitions")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|g| g.get("entry"))
            .and_then(Value::as_array)
            .and_then(|entries| entries.first());

        let definition = first_def
            .and_then(|e| e.get("gloss"))
            .and_then(Value::as_str)
            .map(strip_html_tags_and_entities)
            .filter(|s| !s.is_empty());

        let example_from_ex = obj
            .get("examples")
            .and_then(|ex| ex.get("example"))
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|e| e.get("text"))
            .and_then(Value::as_str)
            .map(strip_html_tags_and_entities)
            .filter(|s| !s.is_empty());

        let example_from_def = first_def
            .and_then(|e| e.get("example"))
            .and_then(Value::as_str)
            .map(strip_html_tags_and_entities)
            .filter(|s| !s.is_empty());

        let info = LexiconInfo {
            romanization: phonetic.clone(),
            definition,
            synonyms,
            example: example_from_ex.or(example_from_def),
        };
        (!info.is_empty()).then_some(info)
    } else {
        None
    };

    Ok(GtxOutput {
        translated_text: translated,
        phonetic,
        part_of_speech,
        detected_source_lang,
        lexicon,
    })
}

/// Parses Google GTX JSON response arrays into translated text, optional phonetic transcription
/// (`dt=rm`), and optional part of speech (`dt=bd`).
pub fn parse_gtx_response(payload: &Value, include_lexicon: bool) -> Result<GtxOutput, GlissError> {
    let root = payload.as_array().ok_or_else(|| {
        GlissError::new(
            ErrorCode::Network,
            "Unexpected Google Translate response shape (expected array).",
        )
    })?;

    let segments = root.first().and_then(Value::as_array).ok_or_else(|| {
        GlissError::new(
            ErrorCode::Network,
            "Google Translate response did not include translation segments.",
        )
    })?;

    let mut translated = String::new();
    let mut phonetic = None;

    for segment in segments {
        let Some(entry) = segment.as_array() else {
            continue;
        };
        if let Some(piece) = entry.first().and_then(Value::as_str) {
            translated.push_str(piece);
            continue;
        }
        if include_lexicon && phonetic.is_none() {
            // GTX places source phonetic at index 3 and target transliteration at index 2.
            phonetic = entry
                .get(3)
                .and_then(Value::as_str)
                .or_else(|| entry.get(2).and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
        }
    }

    if translated.is_empty() {
        return Err(GlissError::new(
            ErrorCode::Network,
            "Google Translate returned an empty translation.",
        ));
    }

    let part_of_speech = if include_lexicon {
        root.get(1)
            .and_then(Value::as_array)
            .and_then(|dict| dict.first())
            .and_then(Value::as_array)
            .and_then(|entry| entry.first())
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let detected_source_lang = root
        .get(2)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| normalize_language_code(raw, false).unwrap_or_else(|| raw.to_ascii_lowercase()));

    let lexicon = if include_lexicon {
        extract_lexicon_info(root, phonetic.as_deref(), &translated)
    } else {
        None
    };

    Ok(GtxOutput {
        translated_text: translated,
        phonetic,
        part_of_speech,
        detected_source_lang,
        lexicon,
    })
}

/// Splits long text cleanly into chunks of at most `max_chars` Unicode scalar values, preferring
/// paragraph (`\n\n`), sentence, whitespace, and finally safe char boundaries.
pub fn split_into_chunks(text: &str, max_chars: usize) -> Vec<TextChunk> {
    let limit = max_chars.max(1);
    if text.chars().count() <= limit {
        return vec![TextChunk {
            separator_before: "",
            text: text.to_owned(),
        }];
    }

    let mut chunks: Vec<TextChunk> = Vec::new();
    let paragraphs: Vec<&str> = text.split("\n\n").collect();

    for (p_idx, para) in paragraphs.iter().enumerate() {
        let para_sep = if p_idx == 0 { "" } else { "\n\n" };
        let para_len = para.chars().count();

        if let Some(last) = chunks.last_mut() {
            let last_len = last.text.chars().count();
            if last_len + para_sep.len() + para_len <= limit {
                last.text.push_str(para_sep);
                last.text.push_str(para);
                continue;
            }
        }

        if para_len <= limit {
            chunks.push(TextChunk {
                separator_before: para_sep,
                text: (*para).to_owned(),
            });
            continue;
        }

        // Single paragraph exceeds `limit`: split along sentence/word/char boundaries.
        let sub_parts = split_oversized_paragraph(para, limit);
        for (s_idx, (sub_sep, part)) in sub_parts.into_iter().enumerate() {
            chunks.push(TextChunk {
                separator_before: if s_idx == 0 { para_sep } else { sub_sep },
                text: part,
            });
        }
    }

    chunks
}

pub fn reassemble_chunks(chunks: &[(&'static str, String)]) -> String {
    let mut out = String::new();
    for (idx, (sep, part)) in chunks.iter().enumerate() {
        if idx > 0 {
            out.push_str(sep);
        }
        out.push_str(part);
    }
    out
}

pub fn is_short_lexicon_query(text: &str) -> bool {
    if text.contains('\n') {
        return false;
    }
    let word_count = text.split_whitespace().count();
    (1..=SHORT_LEXICON_MAX_WORDS).contains(&word_count)
}

pub fn format_timeout_message(provider: &str, timeout_secs: u64) -> String {
    format!("{provider} request timed out after {timeout_secs}s.")
}

pub fn map_reqwest_error(err: &reqwest::Error, provider: &str) -> GlissError {
    map_reqwest_error_with_timeout(err, provider, HTTP_TIMEOUT_SECS)
}

pub fn map_reqwest_error_with_timeout(
    err: &reqwest::Error,
    provider: &str,
    timeout_secs: u64,
) -> GlissError {
    if err.is_timeout() {
        return GlissError::new(
            ErrorCode::Network,
            format_timeout_message(provider, timeout_secs),
        );
    }
    if err.is_connect() {
        return GlissError::new(
            ErrorCode::Network,
            format!("Unable to connect to {provider}. Check your internet connection or endpoint."),
        );
    }
    GlissError::new(
        ErrorCode::Network,
        format!("{provider} request failed: {err}"),
    )
}

pub fn map_http_status(status: StatusCode, provider: &str) -> GlissError {
    match status {
        StatusCode::TOO_MANY_REQUESTS => GlissError::new(
            ErrorCode::Network,
            format!("{provider} rate limit reached (HTTP 429). Please retry shortly."),
        ),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => GlissError::new(
            ErrorCode::Network,
            format!(
                "{provider} rejected authentication (HTTP {}).",
                status.as_u16()
            ),
        ),
        _ => GlissError::new(
            ErrorCode::Network,
            format!("{provider} returned HTTP {}.", status.as_u16()),
        ),
    }
}

/// Extracts and sanitizes a short diagnostic detail from a non-2xx HTTP response body.
///
/// Checks `error.message`, then `message`, then string `error` when the payload is JSON; otherwise
/// decodes lossy UTF-8. Control characters and repeated whitespace are collapsed into single
/// spaces and truncated to [`MAX_HTTP_ERROR_DETAIL_CHARS`] Unicode scalar values.
pub(crate) fn format_sanitized_http_error(
    status: StatusCode,
    provider_label: &str,
    body: &[u8],
) -> GlissError {
    let raw_detail = if body.is_empty() {
        String::new()
    } else if let Ok(json) = serde_json::from_slice::<Value>(body) {
        json.get("error")
            .and_then(|err| err.get("message"))
            .and_then(Value::as_str)
            .or_else(|| json.get("message").and_then(Value::as_str))
            .or_else(|| json.get("error").and_then(Value::as_str))
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| String::from_utf8_lossy(body).into_owned())
    } else {
        String::from_utf8_lossy(body).into_owned()
    };

    let normalized = raw_detail
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let truncated: String = normalized
        .chars()
        .take(MAX_HTTP_ERROR_DETAIL_CHARS)
        .collect();
    let detail = truncated.trim();

    let message = if detail.is_empty() {
        format!("{provider_label} returned HTTP {}.", status.as_u16())
    } else {
        format!(
            "{provider_label} returned HTTP {}: {detail}",
            status.as_u16()
        )
    };
    GlissError::new(ErrorCode::Network, message)
}

/// Reads up to [`MAX_HTTP_ERROR_BODY_BYTES`] from a non-2xx HTTP response and formats a
/// sanitized [`GlissError`] without ever leaking request headers or secrets.
pub(crate) async fn read_sanitized_http_error(
    response: Response,
    provider_label: &str,
) -> GlissError {
    let status = response.status();
    let bytes = read_bytes_bounded(response, MAX_HTTP_ERROR_BODY_BYTES)
        .await
        .unwrap_or_default();
    format_sanitized_http_error(status, provider_label, &bytes)
}

fn split_oversized_paragraph(para: &str, limit: usize) -> Vec<(&'static str, String)> {
    let sentences = split_sentences(para);
    let mut parts: Vec<(&'static str, String)> = Vec::new();

    for sentence in sentences {
        let sent_len = sentence.chars().count();
        if let Some((_, last)) = parts.last_mut() {
            if last.chars().count() + 1 + sent_len <= limit {
                last.push(' ');
                last.push_str(sentence);
                continue;
            }
        }

        if sent_len <= limit {
            let sep = if parts.is_empty() { "" } else { " " };
            parts.push((sep, sentence.to_owned()));
            continue;
        }

        // Single sentence exceeds `limit`: fall back to word / safe char slicing.
        let word_parts = split_by_words_or_chars(sentence, limit);
        for (idx, (sep, piece)) in word_parts.into_iter().enumerate() {
            let effective_sep = if idx == 0 && !parts.is_empty() {
                " "
            } else {
                sep
            };
            parts.push((effective_sep, piece));
        }
    }

    parts
}

fn split_sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if matches!(b, b'.' | b'!' | b'?')
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_whitespace()
        {
            let slice = text[start..=i].trim();
            if !slice.is_empty() {
                out.push(slice);
            }
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            start = i;
            continue;
        }
        i += 1;
    }

    if start < text.len() {
        let tail = text[start..].trim();
        if !tail.is_empty() {
            out.push(tail);
        }
    }

    out
}

fn split_by_words_or_chars(text: &str, limit: usize) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();

    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        if let Some((_, last)) = out.last_mut() {
            if last.chars().count() + 1 + word_len <= limit {
                last.push(' ');
                last.push_str(word);
                continue;
            }
        }

        if word_len <= limit {
            let sep = if out.is_empty() { "" } else { " " };
            out.push((sep, word.to_owned()));
            continue;
        }

        // Hard fallback for unbroken super-long tokens along UTF-8 char boundaries.
        let mut current = String::new();
        let mut count = 0;
        let mut first_slice = true;
        for ch in word.chars() {
            if count == limit {
                let sep = if first_slice && !out.is_empty() {
                    " "
                } else {
                    ""
                };
                out.push((sep, std::mem::take(&mut current)));
                count = 0;
                first_slice = false;
            }
            current.push(ch);
            count += 1;
        }
        if !current.is_empty() {
            let sep = if first_slice && !out.is_empty() {
                " "
            } else {
                ""
            };
            out.push((sep, current));
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builds_expected_gtx_url_and_query_params() {
        let url =
            build_gtx_url(GTX_DEFAULT_ENDPOINT, "hello world", Direction::EnId).expect("build url");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();

        assert!(pairs.contains(&("client".to_owned(), "gtx".to_owned())));
        assert!(pairs.contains(&("sl".to_owned(), "en".to_owned())));
        assert!(pairs.contains(&("tl".to_owned(), "id".to_owned())));
        assert!(pairs.contains(&("dt".to_owned(), "t".to_owned())));
        assert!(pairs.contains(&("dt".to_owned(), "rm".to_owned())));
        assert!(pairs.contains(&("dt".to_owned(), "bd".to_owned())));
        assert!(pairs.contains(&("q".to_owned(), "hello world".to_owned())));

        let id_en = build_gtx_url(GTX_DEFAULT_ENDPOINT, "halo", Direction::IdEn).expect("id-en");
        assert!(id_en.as_str().contains("sl=id&tl=en"));
    }

    #[test]
    fn parses_multi_segment_gtx_response_with_phonetic_and_pos() {
        let body = json!([
            [
                ["Catatan peringatan. ", "Caveat. ", null, null, 1],
                ["Harap perhatikan.", "Please note.", null, null, 1],
                [null, null, null, "/ˈkæv.i.æt/"]
            ],
            [["noun", ["peringatan", "catatan"], null, "Caveat"]],
            "en"
        ]);

        let parsed = parse_gtx_response(&body, true).expect("parse gtx");
        assert_eq!(
            parsed.translated_text,
            "Catatan peringatan. Harap perhatikan."
        );
        assert_eq!(parsed.phonetic.as_deref(), Some("/ˈkæv.i.æt/"));
        assert_eq!(parsed.part_of_speech.as_deref(), Some("noun"));

        let without_lexicon = parse_gtx_response(&body, false).expect("parse without lexicon");
        assert_eq!(without_lexicon.phonetic, None);
        assert_eq!(without_lexicon.part_of_speech, None);
    }

    #[test]
    fn rejects_malformed_or_empty_gtx_payload() {
        let err = parse_gtx_response(&json!({}), true).expect_err("must fail");
        assert_eq!(err.code, ErrorCode::Network);

        let empty = parse_gtx_response(&json!([[]]), true).expect_err("empty must fail");
        assert_eq!(empty.code, ErrorCode::Network);
    }

    #[test]
    fn chunks_long_multi_paragraph_input_preserving_order_and_boundaries() {
        let p1 = "Paragraph one sentence. ".repeat(100).trim().to_owned();
        let p2 = "Paragraph two sentence. ".repeat(100).trim().to_owned();
        let p3 = "Paragraph three sentence. ".repeat(100).trim().to_owned();
        let full = format!("{p1}\n\n{p2}\n\n{p3}");
        assert!(full.chars().count() > MAX_CHUNK_CHARS);

        let chunks = split_into_chunks(&full, MAX_CHUNK_CHARS);
        assert!(chunks.len() >= 2);
        for chunk in &chunks {
            assert!(chunk.text.chars().count() <= MAX_CHUNK_CHARS);
        }

        let pairs: Vec<(&'static str, String)> = chunks
            .into_iter()
            .map(|c| (c.separator_before, c.text))
            .collect();
        assert_eq!(reassemble_chunks(&pairs), full);
    }

    #[test]
    fn chunks_oversized_single_paragraph_on_sentence_and_utf8_boundaries() {
        let single_para = "Kalimat pertama sangat jelas. ".repeat(200);
        let chunks = split_into_chunks(single_para.trim(), 500);
        assert!(chunks.len() > 2);
        for chunk in &chunks {
            assert!(chunk.text.chars().count() <= 500);
        }

        let unbroken_unicode = "é".repeat(120);
        let unicode_chunks = split_into_chunks(&unbroken_unicode, 50);
        assert_eq!(unicode_chunks.len(), 3);
        let combined: String = unicode_chunks.into_iter().map(|c| c.text).collect();
        assert_eq!(combined, unbroken_unicode);
    }

    #[test]
    fn maps_http_rate_limit_and_error_statuses_to_network_error() {
        let rate_limited = map_http_status(StatusCode::TOO_MANY_REQUESTS, "Google Translate");
        assert_eq!(rate_limited.code, ErrorCode::Network);
        assert!(rate_limited.message.contains("429"));

        let server_err = map_http_status(StatusCode::BAD_GATEWAY, "Google Translate");
        assert_eq!(server_err.code, ErrorCode::Network);
        assert!(server_err.message.contains("502"));
    }

    #[test]
    fn builds_expected_mymemory_url_and_langpair() {
        let en_id = build_mymemory_url(MYMEMORY_DEFAULT_ENDPOINT, "hello world", Direction::EnId)
            .expect("en-id mymemory url");
        let pairs: Vec<(String, String)> = en_id
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert!(pairs.contains(&("q".to_owned(), "hello world".to_owned())));
        assert!(pairs.contains(&("langpair".to_owned(), "en|id".to_owned())));

        let id_en = build_mymemory_url(MYMEMORY_DEFAULT_ENDPOINT, "halo dunia", Direction::IdEn)
            .expect("id-en mymemory url");
        let id_pairs: Vec<(String, String)> = id_en
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert!(id_pairs.contains(&("langpair".to_owned(), "id|en".to_owned())));

        let bad = build_mymemory_url("://invalid", "hello", Direction::EnId)
            .expect_err("invalid url must fail");
        assert_eq!(bad.code, ErrorCode::Config);
    }

    #[test]
    fn parses_mymemory_response_and_rejects_errors_or_empty_text() {
        let ok_payload = json!({
            "responseStatus": 200,
            "responseData": {
                "translatedText": "Halo dunia"
            }
        });
        let parsed = parse_mymemory_response(&ok_payload).expect("valid mymemory response");
        assert_eq!(parsed.translated_text, "Halo dunia");
        assert_eq!(parsed.phonetic, None);
        assert_eq!(parsed.part_of_speech, None);

        let string_status_payload = json!({
            "responseStatus": "200",
            "responseData": {
                "translatedText": "Hello world"
            }
        });
        let parsed_str =
            parse_mymemory_response(&string_status_payload).expect("string 200 status ok");
        assert_eq!(parsed_str.translated_text, "Hello world");

        let rate_limited = json!({
            "responseStatus": 429,
            "responseDetails": "MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS"
        });
        let err_429 = parse_mymemory_response(&rate_limited).expect_err("429 must fail");
        assert_eq!(err_429.code, ErrorCode::Network);
        assert!(err_429.message.contains("429"));

        let empty_payload = json!({
            "responseStatus": 200,
            "responseData": {
                "translatedText": "   "
            }
        });
        let err_empty = parse_mymemory_response(&empty_payload).expect_err("empty must fail");
        assert_eq!(err_empty.code, ErrorCode::Network);

        let missing_status = json!({
            "responseData": {
                "translatedText": "Halo"
            }
        });
        let err_missing =
            parse_mymemory_response(&missing_status).expect_err("missing status must fail");
        assert_eq!(err_missing.code, ErrorCode::Network);
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 4096];
        let mut raw = Vec::new();
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&buf[..n]);
                    if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&raw).into_owned()
    }

    async fn write_http_response(
        stream: &mut tokio::net::TcpStream,
        status_line: &str,
        body: &str,
    ) {
        use tokio::io::AsyncWriteExt;
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
    }

    #[tokio::test]
    async fn retries_with_connection_close_on_first_attempt_503_and_early_close() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind listener");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            let mut recorded_headers = Vec::new();
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().await.expect("accept");
                let req = read_http_request(&mut stream).await;
                recorded_headers.push(req);
                if attempt == 0 {
                    write_http_response(&mut stream, "503 Service Unavailable", "").await;
                } else {
                    let body = r#"[[["Halo dunia","hello world",null,null,1]]]"#;
                    write_http_response(&mut stream, "200 OK", body).await;
                }
            }
            recorded_headers
        });

        let client = GtxClient::with_endpoints(
            format!("http://{addr}/translate_a/single"),
            format!("http://{addr}/mymemory"),
        )
        .expect("client");

        let out = client
            .translate("hello world", Direction::EnId)
            .await
            .expect("retry succeeds");
        assert_eq!(out.translated_text, "Halo dunia");

        let headers = server.await.expect("server join");
        assert_eq!(headers.len(), 2);
        assert!(
            headers[1]
                .to_ascii_lowercase()
                .contains("connection: close"),
            "second attempt must send Connection: close, got: {}",
            headers[1]
        );
    }

    #[tokio::test]
    async fn retries_with_connection_close_when_first_attempt_drops_socket_early() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind listener");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            let mut headers = Vec::new();
            let (mut s1, _) = listener.accept().await.expect("accept 1");
            headers.push(read_http_request(&mut s1).await);
            drop(s1);

            let (mut s2, _) = listener.accept().await.expect("accept 2");
            headers.push(read_http_request(&mut s2).await);
            let body = r#"[[["Pulih otomatis","auto recover",null,null,1]]]"#;
            write_http_response(&mut s2, "200 OK", body).await;
            headers
        });

        let client = GtxClient::with_endpoints(
            format!("http://{addr}/translate_a/single"),
            format!("http://{addr}/mymemory"),
        )
        .expect("client");

        let out = client
            .translate("auto recover", Direction::EnId)
            .await
            .expect("transport retry succeeds");
        assert_eq!(out.translated_text, "Pulih otomatis");

        let headers = server.await.expect("server join");
        assert_eq!(headers.len(), 2);
        assert!(headers[1]
            .to_ascii_lowercase()
            .contains("connection: close"));
    }

    #[tokio::test]
    async fn falls_back_to_mymemory_on_persistent_429_503_and_connect_errors() {
        // 1. Persistent HTTP 429 on GTX -> immediate MyMemory fallback (no Connection: close retry)
        let gtx_429 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gtx_429_addr = gtx_429.local_addr().unwrap();
        let mm_429 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mm_429_addr = mm_429.local_addr().unwrap();

        let s_gtx_429 = tokio::spawn(async move {
            let (mut s, _) = gtx_429.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            write_http_response(&mut s, "429 Too Many Requests", "").await;
        });
        let s_mm_429 = tokio::spawn(async move {
            let (mut s, _) = mm_429.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            let body = r#"{"responseStatus":200,"responseData":{"translatedText":"Fallback 429"}}"#;
            write_http_response(&mut s, "200 OK", body).await;
        });

        let client_429 = GtxClient::with_endpoints(
            format!("http://{gtx_429_addr}/gtx"),
            format!("http://{mm_429_addr}/mm"),
        )
        .unwrap();
        let res_429 = client_429
            .translate("rate limited", Direction::EnId)
            .await
            .expect("429 fallback");
        assert_eq!(res_429.translated_text, "Fallback 429");
        s_gtx_429.await.unwrap();
        s_mm_429.await.unwrap();

        // 2. Persistent HTTP 503 on GTX -> retries once with Connection: close, then falls back to MyMemory
        let gtx_503 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gtx_503_addr = gtx_503.local_addr().unwrap();
        let mm_503 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mm_503_addr = mm_503.local_addr().unwrap();

        let s_gtx_503 = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut s, _) = gtx_503.accept().await.unwrap();
                let _ = read_http_request(&mut s).await;
                write_http_response(&mut s, "503 Service Unavailable", "").await;
            }
        });
        let s_mm_503 = tokio::spawn(async move {
            let (mut s, _) = mm_503.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            let body = r#"{"responseStatus":200,"responseData":{"translatedText":"Fallback 503"}}"#;
            write_http_response(&mut s, "200 OK", body).await;
        });

        let client_503 = GtxClient::with_endpoints(
            format!("http://{gtx_503_addr}/gtx"),
            format!("http://{mm_503_addr}/mm"),
        )
        .unwrap();
        let res_503 = client_503
            .translate("server down", Direction::EnId)
            .await
            .expect("503 fallback");
        assert_eq!(res_503.translated_text, "Fallback 503");
        s_gtx_503.await.unwrap();
        s_mm_503.await.unwrap();

        // 3. Unreachable GTX port -> connect error retries once, then falls back to MyMemory
        let dead_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead_addr = dead_listener.local_addr().unwrap();
        drop(dead_listener);

        let mm_conn = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mm_conn_addr = mm_conn.local_addr().unwrap();
        let s_mm_conn = tokio::spawn(async move {
            let (mut s, _) = mm_conn.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            let body =
                r#"{"responseStatus":200,"responseData":{"translatedText":"Fallback connect"}}"#;
            write_http_response(&mut s, "200 OK", body).await;
        });

        let client_conn = GtxClient::with_endpoints(
            format!("http://{dead_addr}/gtx"),
            format!("http://{mm_conn_addr}/mm"),
        )
        .unwrap();
        let res_conn = client_conn
            .translate("connect error", Direction::EnId)
            .await
            .expect("connect error fallback");
        assert_eq!(res_conn.translated_text, "Fallback connect");
        s_mm_conn.await.unwrap();

        assert_eq!(
            format_timeout_message("Google Translate", GTX_ATTEMPT_TIMEOUT_SECS),
            "Google Translate request timed out after 6s."
        );
    }

    #[tokio::test]
    async fn multi_lang_gtx_parses_detected_language_and_skips_mymemory_when_auto() {
        let auto_url =
            build_gtx_url_langs(GTX_DEFAULT_ENDPOINT, "こんにちは", "auto", "id").expect("url");
        assert!(auto_url.as_str().contains("sl=auto"));
        assert!(auto_url.as_str().contains("tl=id"));

        let parsed = parse_gtx_response(
            &serde_json::json!([[["Halo", "こんにちは", null, null, 1]], null, "ja"]),
            false,
        )
        .expect("parse detected");
        assert_eq!(parsed.detected_source_lang.as_deref(), Some("ja"));
        assert_eq!(parsed.translated_text, "Halo");

        // When sl=auto hits persistent 429, MyMemory fallback MUST NOT be called.
        let gtx_429 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gtx_addr = gtx_429.local_addr().unwrap();
        let mm_unused = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mm_addr = mm_unused.local_addr().unwrap();

        let s_gtx = tokio::spawn(async move {
            let (mut s, _) = gtx_429.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            write_http_response(&mut s, "429 Too Many Requests", "").await;
        });

        let client = GtxClient::with_endpoints(
            format!("http://{gtx_addr}/gtx"),
            format!("http://{mm_addr}/mm"),
        )
        .unwrap();
        let err = client
            .translate_langs("こんにちは", "auto", "id")
            .await
            .expect_err("auto must skip mymemory fallback");
        assert_eq!(err.code, ErrorCode::Network);
        s_gtx.await.unwrap();
    }

    #[test]
    fn lexicon_url_params_and_gtx_snapshot_parser_handle_full_and_partial_payloads() {
        let short_url =
            build_gtx_url_langs_with_lexicon(GTX_DEFAULT_ENDPOINT, "caveat", "en", "id", true)
                .expect("short url");
        assert!(short_url.as_str().contains("dt=md"));
        assert!(short_url.as_str().contains("dt=ex"));

        let long_url = build_gtx_url_langs_with_lexicon(
            GTX_DEFAULT_ENDPOINT,
            "this is a long multi word sentence exceeding four words",
            "en",
            "id",
            false,
        )
        .expect("long url");
        assert!(!long_url.as_str().contains("dt=md"));
        assert!(!long_url.as_str().contains("dt=ex"));

        let full_payload = serde_json::json!([
            [
                ["catatan", "caveat", null, null, 1],
                [null, null, null, "/ˈkæv.i.æt/"]
            ],
            [[
                "noun",
                [
                    "warning",
                    "caution",
                    "Warning",
                    "proviso",
                    "stipulation",
                    "rider"
                ]
            ]],
            "en",
            null,
            null,
            null,
            null,
            null,
            null,
            null,
            null,
            null,
            [["noun", [["A formal warning or proviso.", "m1", null]]]],
            [[[
                r#"He added a <b>caveat</b> that it shouldn&#39;t block deploys &amp; builds."#,
                null,
                0,
                0
            ]]]
        ]);
        let parsed = parse_gtx_response(&full_payload, true).expect("parse full lexicon");
        let lex = parsed.lexicon.expect("lexicon populated");
        assert_eq!(lex.romanization.as_deref(), Some("/ˈkæv.i.æt/"));
        assert_eq!(
            lex.definition.as_deref(),
            Some("A formal warning or proviso.")
        );
        assert_eq!(
            lex.synonyms,
            vec!["warning", "caution", "proviso", "stipulation"]
        );
        assert_eq!(
            lex.example.as_deref(),
            Some("He added a caveat that it shouldn't block deploys & builds.")
        );

        let minimal_payload = serde_json::json!([[["halo", "hello", null, null, 1]], null, "en"]);
        let parsed_min = parse_gtx_response(&minimal_payload, true).expect("parse minimal");
        assert_eq!(parsed_min.lexicon, None);
    }

    #[test]
    fn parses_dj1_response_with_lexicon_and_synsets() {
        let payload = serde_json::json!({
            "sentences": [
                { "trans": "sebelum", "orig": "before", "backend": 10 },
                { "src_translit": "bəˈfôr" }
            ],
            "dict": [
                {
                    "pos": "conjunction",
                    "terms": ["sebelum", "daripada"]
                },
                {
                    "pos": "preposition",
                    "terms": ["di hadapan", "di depan"]
                }
            ],
            "synsets": [
                {
                    "pos": "adverb",
                    "entry": [
                        {
                            "synonym": ["anterior to"],
                            "label_info": { "register": ["rare"] }
                        },
                        {
                            "synonym": ["prior to", "earlier than", "previously"]
                        }
                    ]
                }
            ],
            "definitions": [
                {
                    "pos": "adverb",
                    "entry": [
                        {
                            "gloss": "during the period preceding an event.",
                            "example": "she had to rest before dinner"
                        }
                    ]
                }
            ],
            "examples": {
                "example": [
                    { "text": "they lived rough before <b>they</b> moved" }
                ]
            },
            "src": "en"
        });

        let out = parse_dj1_response(&payload, true).expect("parse dj1");
        assert_eq!(out.translated_text, "sebelum");
        assert_eq!(out.detected_source_lang.as_deref(), Some("en"));
        assert_eq!(out.phonetic.as_deref(), Some("bəˈfôr"));
        assert_eq!(out.part_of_speech.as_deref(), Some("conjunction"));
        let lex = out.lexicon.expect("lexicon populated");
        assert_eq!(lex.romanization.as_deref(), Some("bəˈfôr"));
        assert_eq!(
            lex.definition.as_deref(),
            Some("during the period preceding an event.")
        );
        assert_eq!(
            lex.example.as_deref(),
            Some("they lived rough before they moved")
        );
        assert_eq!(
            lex.synonyms,
            vec![
                "daripada",
                "di hadapan",
                "di depan",
                "prior to",
                "earlier than",
                "previously"
            ]
        );
    }

    #[tokio::test]
    async fn falls_back_through_google_mirrors_on_429_even_with_auto_source() {
        let primary_429 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let primary_addr = primary_429.local_addr().unwrap();
        let mirror_ok = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mirror_addr = mirror_ok.local_addr().unwrap();

        let s_primary = tokio::spawn(async move {
            let (mut s, _) = primary_429.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            write_http_response(&mut s, "429 Too Many Requests", "").await;
        });
        let s_mirror = tokio::spawn(async move {
            let (mut s, _) = mirror_ok.accept().await.unwrap();
            let req = read_http_request(&mut s).await;
            assert!(req.contains("dj=1"));
            assert!(req.contains("client=dict-chrome-ex"));
            let body = r#"{"sentences":[{"trans":"Mulai","orig":"Start"},{"src_translit":"stärt"}],"src":"en"}"#;
            write_http_response(&mut s, "200 OK", body).await;
        });

        let client = GtxClient::with_mirrors(
            format!("http://{primary_addr}/gtx"),
            vec![GtxMirror {
                endpoint: format!("http://{mirror_addr}/mirror"),
                client_id: "dict-chrome-ex",
                dj1: true,
            }],
            format!("http://{primary_addr}/unused_mm"),
        )
        .unwrap();

        let out = client
            .translate_langs("Start", "auto", "id")
            .await
            .expect("mirror succeeds even when sl=auto");
        assert_eq!(out.translated_text, "Mulai");
        assert_eq!(out.detected_source_lang.as_deref(), Some("en"));
        s_primary.await.unwrap();
        s_mirror.await.unwrap();
    }

    #[test]
    fn gtx_and_mymemory_reject_non_http_schemes() {
        for bad in [
            "file:///etc/passwd",
            "ftp://example.com/api",
            "data:text/plain,hi",
        ] {
            assert_eq!(
                build_gtx_url(bad, "hello", Direction::EnId)
                    .expect_err("gtx must reject non-http scheme")
                    .code,
                ErrorCode::Config
            );
            assert_eq!(
                build_mymemory_url(bad, "hello", Direction::EnId)
                    .expect_err("mymemory must reject non-http scheme")
                    .code,
                ErrorCode::Config
            );
        }
    }

    #[test]
    fn shared_http_client_initializes_and_reuses_pool() {
        let first = shared_http_client().expect("first shared client");
        let second = shared_http_client().expect("second shared client");
        drop((first, second));
    }

    #[tokio::test]
    async fn gtx_rejects_oversized_response_by_content_length_and_stream() {
        use tokio::io::AsyncWriteExt;

        // 1. Oversized Content-Length header rejected immediately.
        let listener_len = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_len = listener_len.local_addr().unwrap();
        let server_len = tokio::spawn(async move {
            let (mut s, _) = listener_len.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            let declared = MAX_HTTP_RESPONSE_BYTES + 1024;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
            );
            let _ = s.write_all(header.as_bytes()).await;
            let _ = s.shutdown().await;
        });

        let client_len = GtxClient::with_endpoints(
            format!("http://{addr_len}/gtx"),
            format!("http://{addr_len}/unused_mm"),
        )
        .unwrap();
        let err_len = client_len
            .translate("hello", Direction::EnId)
            .await
            .expect_err("oversized content-length must fail");
        assert_eq!(err_len.code, ErrorCode::Network);
        assert!(err_len.message.contains("maximum allowed size"));
        server_len.await.unwrap();

        // 2. Oversized streamed response without Content-Length rejected while reading chunks.
        let listener_stream = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_stream = listener_stream.local_addr().unwrap();
        let server_stream = tokio::spawn(async move {
            let (mut s, _) = listener_stream.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            let _ = s
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                )
                .await;
            let chunk = vec![b'a'; 64 * 1024];
            let chunks_to_send = (MAX_HTTP_RESPONSE_BYTES / chunk.len()) + 2;
            for _ in 0..chunks_to_send {
                if s.write_all(&chunk).await.is_err() {
                    break;
                }
            }
            let _ = s.shutdown().await;
        });

        let client_stream = GtxClient::with_endpoints(
            format!("http://{addr_stream}/gtx"),
            format!("http://{addr_stream}/unused_mm"),
        )
        .unwrap();
        let err_stream = client_stream
            .translate("hello", Direction::EnId)
            .await
            .expect_err("oversized stream must fail");
        assert_eq!(err_stream.code, ErrorCode::Network);
        assert!(err_stream.message.contains("maximum allowed size"));
        server_stream.await.unwrap();
    }

    #[test]
    fn format_sanitized_http_error_extracts_json_collapses_whitespace_and_truncates() {
        let nested =
            br#"{"error":{"message":"Model `llama-3.3-70b-versatile`\n\t does not exist"}}"#;
        let err_nested = format_sanitized_http_error(StatusCode::NOT_FOUND, "Groq", nested);
        assert_eq!(err_nested.code, ErrorCode::Network);
        assert_eq!(
            err_nested.message,
            "Groq returned HTTP 404: Model `llama-3.3-70b-versatile` does not exist"
        );

        let top_msg = br#"{"message":"  Invalid\r\nauth key  "}"#;
        assert_eq!(
            format_sanitized_http_error(StatusCode::FORBIDDEN, "DeepL", top_msg).message,
            "DeepL returned HTTP 403: Invalid auth key"
        );

        let str_err = br#"{"error":"rate limit exceeded"}"#;
        assert_eq!(
            format_sanitized_http_error(StatusCode::TOO_MANY_REQUESTS, "Ollama", str_err).message,
            "Ollama returned HTTP 429: rate limit exceeded"
        );

        let plain = b"Bad\tgateway\n\nup";
        assert_eq!(
            format_sanitized_http_error(StatusCode::BAD_GATEWAY, "OpenRouter", plain).message,
            "OpenRouter returned HTTP 502: Bad gateway up"
        );

        assert_eq!(
            format_sanitized_http_error(StatusCode::BAD_REQUEST, "Gemini", b"   \n\t ").message,
            "Gemini returned HTTP 400."
        );

        let long_unicode = "é".repeat(250);
        let long_err =
            format_sanitized_http_error(StatusCode::BAD_REQUEST, "OpenAI", long_unicode.as_bytes());
        let detail = long_err
            .message
            .strip_prefix("OpenAI returned HTTP 400: ")
            .expect("prefix");
        assert_eq!(detail.chars().count(), MAX_HTTP_ERROR_DETAIL_CHARS);
    }

    #[tokio::test]
    async fn read_sanitized_http_error_caps_body_at_4kib() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let _ = read_http_request(&mut s).await;
            let body = "x".repeat(MAX_HTTP_ERROR_BODY_BYTES + 256);
            let resp = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        });

        let client = build_http_client().expect("client");
        let response = client
            .get(format!("http://{addr}/err"))
            .send()
            .await
            .expect("send");
        let err = read_sanitized_http_error(response, "Groq").await;
        assert_eq!(err.code, ErrorCode::Network);
        assert_eq!(err.message, "Groq returned HTTP 500.");
        server.await.unwrap();
    }
}
