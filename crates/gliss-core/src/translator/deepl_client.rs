//! Async DeepL translation client supporting Free (`:fx`) and Pro endpoints, full language
//! mapping, DeepL `formality` control, bounded JSON reads, and transient retry backoff.

use std::time::Duration;

use reqwest::{Client, StatusCode, Url};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Map, Value};

use crate::config::{normalize_language_code, AiProviderConfig, ReplyTone};
use crate::ipc::{ErrorCode, GlissError};
use crate::translator::gtx_client::{
    build_http_client, map_reqwest_error_with_timeout, read_json_bounded,
    read_sanitized_http_error, split_into_chunks, BoundedReadError, MAX_CHUNK_CHARS,
    MAX_HTTP_RESPONSE_BYTES,
};
use crate::translator::ProviderTranslation;

pub const DEEPL_FREE_ENDPOINT: &str = "https://api-free.deepl.com/v2/translate";
pub const DEEPL_PRO_ENDPOINT: &str = "https://api.deepl.com/v2/translate";
/// Per-request timeout for DeepL HTTP calls (seconds).
pub const DEEPL_TIMEOUT_SECS: u64 = 15;
/// Maximum number of attempts for transient DeepL failures (200ms -> 400ms backoff).
pub const DEEPL_MAX_ATTEMPTS: usize = 3;
/// Base retry backoff delay in milliseconds before the second attempt.
pub const DEEPL_RETRY_BASE_DELAY_MS: u64 = 200;

/// Returns the exponential backoff delay after transient failure `attempt_index` (0-based).
pub fn retry_backoff_delay(attempt_index: usize) -> Duration {
    let shift = u32::try_from(attempt_index.min(8)).unwrap_or(8);
    let factor = 1_u64.checked_shl(shift).unwrap_or(u64::MAX);
    Duration::from_millis(DEEPL_RETRY_BASE_DELAY_MS.saturating_mul(factor))
}

/// Prepared DeepL HTTP request metadata for offline testing and execution.
///
/// The API key is stored as a [`SecretString`] so `Debug` output always prints `[REDACTED]`.
#[derive(Debug, Clone)]
pub struct PreparedDeeplRequest {
    pub url: String,
    pub auth_key: SecretString,
    pub body: Value,
}

#[derive(Debug, Clone)]
pub struct DeeplClient {
    client: Client,
}

impl DeeplClient {
    pub fn new() -> Result<Self, GlissError> {
        Ok(Self {
            client: build_http_client()?,
        })
    }

    /// Creates a `DeeplClient` reusing an externally managed shared `reqwest::Client`.
    pub fn with_client(client: Client) -> Self {
        Self { client }
    }

    pub async fn translate_langs_with_secret(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
        tone: ReplyTone,
        config: &AiProviderConfig,
        api_key_override: Option<&SecretString>,
    ) -> Result<ProviderTranslation, GlissError> {
        if text.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }
        crate::translator::validate_text_length(text)?;

        let chunks = split_into_chunks(text, MAX_CHUNK_CHARS);
        let mut combined = String::with_capacity(text.len());
        let mut detected_source_lang = None;

        for (idx, chunk) in chunks.iter().enumerate() {
            let prepared = prepare_deepl_request(
                &chunk.text,
                source_lang,
                target_lang,
                tone,
                config,
                api_key_override,
            )?;
            let payload = self.send_prepared_with_retry(&prepared).await?;
            let parsed = parse_deepl_response(&payload)?;
            if idx > 0 {
                combined.push_str(chunk.separator_before);
            }
            combined.push_str(&parsed.translated_text);
            if idx == 0 {
                detected_source_lang = parsed.detected_source_lang;
            }
        }

        Ok(ProviderTranslation {
            translated_text: combined,
            phonetic: None,
            part_of_speech: None,
            detected_source_lang,
            lexicon: None,
        })
    }

    async fn send_prepared_with_retry(
        &self,
        prepared: &PreparedDeeplRequest,
    ) -> Result<Value, GlissError> {
        for attempt in 0..DEEPL_MAX_ATTEMPTS {
            let auth_header = format!("DeepL-Auth-Key {}", prepared.auth_key.expose_secret());
            let response = match self
                .client
                .post(&prepared.url)
                .timeout(Duration::from_secs(DEEPL_TIMEOUT_SECS))
                .header(reqwest::header::AUTHORIZATION, auth_header)
                .json(&prepared.body)
                .send()
                .await
            {
                Ok(resp) => resp,
                Err(err) => {
                    let is_transient = err.is_timeout() || err.is_connect();
                    if is_transient && attempt + 1 < DEEPL_MAX_ATTEMPTS {
                        let delay = retry_backoff_delay(attempt);
                        let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                        tracing::warn!(
                            provider = "DeepL",
                            attempt = attempt + 1,
                            max_attempts = DEEPL_MAX_ATTEMPTS,
                            delay_ms,
                            "Transient DeepL transport error; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_reqwest_error_with_timeout(
                        &err,
                        "DeepL",
                        DEEPL_TIMEOUT_SECS,
                    ));
                }
            };

            let status = response.status();
            let is_retryable_status =
                status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if is_retryable_status {
                if attempt + 1 < DEEPL_MAX_ATTEMPTS {
                    let delay = retry_backoff_delay(attempt);
                    let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                    tracing::warn!(
                        provider = "DeepL",
                        status = status.as_u16(),
                        attempt = attempt + 1,
                        max_attempts = DEEPL_MAX_ATTEMPTS,
                        delay_ms,
                        "Transient DeepL HTTP status; retrying"
                    );
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(read_sanitized_http_error(response, "DeepL").await);
            }
            if !status.is_success() {
                return Err(read_sanitized_http_error(response, "DeepL").await);
            }

            match read_json_bounded::<Value>(response, MAX_HTTP_RESPONSE_BYTES).await {
                Ok(payload) => return Ok(payload),
                Err(BoundedReadError::TooLarge { limit }) => {
                    return Err(GlissError::new(
                        ErrorCode::Network,
                        format!("DeepL response exceeded maximum allowed size ({limit} bytes)."),
                    ));
                }
                Err(BoundedReadError::Transport(err)) => {
                    let is_transient = err.is_timeout() || err.is_connect();
                    if is_transient && attempt + 1 < DEEPL_MAX_ATTEMPTS {
                        let delay = retry_backoff_delay(attempt);
                        let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
                        tracing::warn!(
                            provider = "DeepL",
                            attempt = attempt + 1,
                            max_attempts = DEEPL_MAX_ATTEMPTS,
                            delay_ms,
                            "Transient DeepL body read error; retrying"
                        );
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(map_reqwest_error_with_timeout(
                        &err,
                        "DeepL",
                        DEEPL_TIMEOUT_SECS,
                    ));
                }
                Err(BoundedReadError::InvalidJson(err)) => {
                    return Err(GlissError::new(
                        ErrorCode::Network,
                        format!("DeepL returned invalid JSON: {err}"),
                    ));
                }
            }
        }

        Err(GlissError::new(
            ErrorCode::Network,
            "DeepL request failed after retries.",
        ))
    }
}

fn auto_deepl_endpoint(api_key: &str) -> &'static str {
    if api_key.trim().ends_with(":fx") {
        DEEPL_FREE_ENDPOINT
    } else {
        DEEPL_PRO_ENDPOINT
    }
}

/// Resolves the DeepL `/v2/translate` endpoint from optional custom endpoint and API key.
///
/// When `endpoint` is blank or matches either default DeepL endpoint (ignoring ASCII case and
/// trailing slashes), keys ending with `":fx"` route to DeepL Free and all others route to Pro.
/// Custom proxy URLs are preserved verbatim.
pub fn resolve_deepl_url(endpoint: &str, api_key: &str) -> Result<String, GlissError> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(auto_deepl_endpoint(api_key).to_owned());
    }

    let lower = trimmed.to_ascii_lowercase();
    let candidate = if lower.ends_with("/v2/translate") {
        trimmed.to_owned()
    } else if lower.ends_with("/v2") {
        format!("{trimmed}/translate")
    } else {
        format!("{trimmed}/v2/translate")
    };
    if candidate.eq_ignore_ascii_case(DEEPL_FREE_ENDPOINT)
        || candidate.eq_ignore_ascii_case(DEEPL_PRO_ENDPOINT)
    {
        return Ok(auto_deepl_endpoint(api_key).to_owned());
    }
    validate_deepl_url(&candidate)?;
    Ok(candidate)
}

fn validate_deepl_url(url: &str) -> Result<Url, GlissError> {
    if url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!(
                "Invalid DeepL endpoint URL '{url}': contains whitespace or control characters."
            ),
        ));
    }
    let parsed = Url::parse(url).map_err(|err| {
        GlissError::new(
            ErrorCode::Config,
            format!("Invalid DeepL endpoint URL '{url}': {err}"),
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid DeepL endpoint URL '{url}': only http and https schemes are allowed."),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid DeepL endpoint URL '{url}': host is missing."),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!("Invalid DeepL endpoint URL '{url}': embedded credentials are not allowed."),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(GlissError::new(
            ErrorCode::Config,
            format!(
                "Invalid DeepL endpoint URL '{url}': query strings and fragments are not allowed."
            ),
        ));
    }
    Ok(parsed)
}

/// Maps Gliss source language codes to DeepL `source_lang` values. Returns `None` for `"auto"`
/// or empty/unsupported codes so DeepL performs automatic detection.
pub fn map_deepl_source_lang(code: &str) -> Option<&'static str> {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }
    let lower = trimmed.replace('_', "-").to_ascii_lowercase();
    if lower == "pl" {
        return Some("PL");
    }
    let normalized = normalize_language_code(trimmed, false)?;
    match normalized.as_str() {
        "en" => Some("EN"),
        "id" => Some("ID"),
        "ja" => Some("JA"),
        "ko" => Some("KO"),
        "zh-CN" | "zh-TW" => Some("ZH"),
        "pt" => Some("PT"),
        "es" => Some("ES"),
        "fr" => Some("FR"),
        "de" => Some("DE"),
        "ar" => Some("AR"),
        "ru" => Some("RU"),
        "nl" => Some("NL"),
        "it" => Some("IT"),
        "th" => Some("TH"),
        "vi" => Some("VI"),
        "hi" => Some("HI"),
        _ => None,
    }
}

/// Maps Gliss target language codes to DeepL `target_lang` values.
pub fn map_deepl_target_lang(code: &str) -> Result<&'static str, GlissError> {
    let trimmed = code.trim();
    let lower = trimmed.replace('_', "-").to_ascii_lowercase();
    match lower.as_str() {
        "en-gb" => return Ok("EN-GB"),
        "pt-pt" => return Ok("PT-PT"),
        "pl" => return Ok("PL"),
        _ => {}
    }

    let normalized = normalize_language_code(trimmed, false).ok_or_else(|| {
        GlissError::new(
            ErrorCode::InvalidInput,
            format!("Unsupported DeepL target language '{trimmed}'."),
        )
    })?;
    match normalized.as_str() {
        "en" => Ok("EN-US"),
        "id" => Ok("ID"),
        "ja" => Ok("JA"),
        "ko" => Ok("KO"),
        "zh-CN" => Ok("ZH-HANS"),
        "zh-TW" => Ok("ZH-HANT"),
        "pt" => Ok("PT-BR"),
        "es" => Ok("ES"),
        "fr" => Ok("FR"),
        "de" => Ok("DE"),
        "ar" => Ok("AR"),
        "ru" => Ok("RU"),
        "nl" => Ok("NL"),
        "it" => Ok("IT"),
        "th" => Ok("TH"),
        "vi" => Ok("VI"),
        "hi" => Ok("HI"),
        other => Err(GlissError::new(
            ErrorCode::InvalidInput,
            format!("Unsupported DeepL target language '{other}'."),
        )),
    }
}

/// Returns `true` when DeepL supports the `formality` field for the given `target_lang`.
pub fn deepl_supports_formality(target_lang: &str) -> bool {
    matches!(
        target_lang,
        "DE" | "FR" | "IT" | "ES" | "NL" | "PL" | "PT-BR" | "PT-PT" | "JA" | "RU"
    )
}

/// Maps Gliss `ReplyTone` to DeepL `formality` only for supported target languages.
pub fn map_deepl_formality(target_lang: &str, tone: ReplyTone) -> Option<&'static str> {
    if !deepl_supports_formality(target_lang) {
        return None;
    }
    match tone {
        ReplyTone::Formal => Some("prefer_more"),
        ReplyTone::Casual => Some("prefer_less"),
    }
}

/// Builds a DeepL HTTP request payload without performing network I/O.
pub fn prepare_deepl_request(
    text: &str,
    source_lang: &str,
    target_lang: &str,
    tone: ReplyTone,
    config: &AiProviderConfig,
    api_key_override: Option<&SecretString>,
) -> Result<PreparedDeeplRequest, GlissError> {
    let resolved_secret: Option<SecretString> = api_key_override
        .and_then(|s| {
            let trimmed = s.expose_secret().trim();
            (!trimmed.is_empty()).then(|| SecretString::from(trimmed.to_owned()))
        })
        .or_else(|| {
            let trimmed = config.api_key.trim();
            (!trimmed.is_empty()).then(|| SecretString::from(trimmed.to_owned()))
        });

    let Some(auth_key) = resolved_secret else {
        return Err(GlissError::new(
            ErrorCode::Config,
            "API key is required for DeepL.",
        ));
    };

    let url = resolve_deepl_url(&config.endpoint, auth_key.expose_secret())?;
    let mapped_target = map_deepl_target_lang(target_lang)?;

    let mut body_map = Map::new();
    body_map.insert("text".to_owned(), Value::Array(vec![Value::from(text)]));
    body_map.insert("target_lang".to_owned(), Value::from(mapped_target));
    if let Some(mapped_source) = map_deepl_source_lang(source_lang) {
        body_map.insert("source_lang".to_owned(), Value::from(mapped_source));
    }
    if let Some(formality) = map_deepl_formality(mapped_target, tone) {
        body_map.insert("formality".to_owned(), Value::from(formality));
    }

    Ok(PreparedDeeplRequest {
        url,
        auth_key,
        body: Value::Object(body_map),
    })
}

/// Parses a DeepL `/v2/translate` JSON response into a [`ProviderTranslation`].
pub fn parse_deepl_response(payload: &Value) -> Result<ProviderTranslation, GlissError> {
    let translations = payload
        .get("translations")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            GlissError::new(
                ErrorCode::Network,
                "DeepL response did not include a translations array.",
            )
        })?;

    let mut combined = String::new();
    let mut detected_source_lang = None;
    for entry in translations {
        if let Some(piece) = entry.get("text").and_then(Value::as_str) {
            combined.push_str(piece);
        }
        if detected_source_lang.is_none() {
            detected_source_lang = entry
                .get("detected_source_language")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|raw| {
                    normalize_language_code(raw, false).unwrap_or_else(|| raw.to_ascii_lowercase())
                });
        }
    }

    if combined.trim().is_empty() {
        return Err(GlissError::new(
            ErrorCode::Network,
            "DeepL returned an empty translation response.",
        ));
    }

    Ok(ProviderTranslation {
        translated_text: combined,
        phonetic: None,
        part_of_speech: None,
        detected_source_lang,
        lexicon: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TranslationProvider;
    use serde_json::json;

    fn deepl_cfg(endpoint: &str, api_key: &str) -> AiProviderConfig {
        AiProviderConfig {
            provider: TranslationProvider::Deepl,
            endpoint: endpoint.to_owned(),
            model: String::new(),
            api_key: api_key.to_owned(),
            has_api_key: !api_key.is_empty(),
            fallback_to_gtx: true,
        }
    }

    #[test]
    fn resolves_free_vs_pro_and_custom_urls_and_rejects_bad_schemes() {
        assert_eq!(DEEPL_TIMEOUT_SECS, 15);
        assert_eq!(
            resolve_deepl_url("", "abc123:fx").expect("free url"),
            DEEPL_FREE_ENDPOINT
        );
        assert_eq!(
            resolve_deepl_url("", "abc123-pro").expect("pro url"),
            DEEPL_PRO_ENDPOINT
        );
        // Default endpoints auto-route based on :fx suffix regardless of case or trailing slash.
        assert_eq!(
            resolve_deepl_url("https://api-free.deepl.com/v2/translate/", "abc123-pro")
                .expect("pro key auto-routes from free default"),
            DEEPL_PRO_ENDPOINT
        );
        assert_eq!(
            resolve_deepl_url("HTTPS://API.DEEPL.COM/V2/TRANSLATE/", "abc123:fx")
                .expect("free key auto-routes from pro default"),
            DEEPL_FREE_ENDPOINT
        );
        assert_eq!(
            resolve_deepl_url("https://api-free.deepl.com", "abc123-pro")
                .expect("bare free host auto-routes"),
            DEEPL_PRO_ENDPOINT
        );
        assert_eq!(
            resolve_deepl_url("https://api.deepl.com/v2/", "abc123:fx")
                .expect("v2 pro host auto-routes"),
            DEEPL_FREE_ENDPOINT
        );
        assert_eq!(
            resolve_deepl_url("https://proxy.example.com", "k").expect("append v2/translate"),
            "https://proxy.example.com/v2/translate"
        );
        assert_eq!(
            resolve_deepl_url("https://proxy.example.com/v2/", "k").expect("append translate"),
            "https://proxy.example.com/v2/translate"
        );
        assert_eq!(
            resolve_deepl_url("http://127.0.0.1:8080/v2/translate", "k").expect("keep path"),
            "http://127.0.0.1:8080/v2/translate"
        );

        for bad in [
            "ftp://api.deepl.com",
            "file:///etc/passwd",
            "https://user:pass@api.deepl.com",
            "https://api.deepl.com?k=leak",
            "https://api.deepl.com#frag",
        ] {
            assert_eq!(
                resolve_deepl_url(bad, "k").expect_err(bad).code,
                ErrorCode::Config,
                "bad url: {bad}"
            );
        }
    }

    #[test]
    fn rejects_empty_key_and_redacts_secret_in_debug() {
        let missing = prepare_deepl_request(
            "Hello",
            "en",
            "id",
            ReplyTone::Casual,
            &deepl_cfg("", "   "),
            None,
        )
        .expect_err("empty key must return Config error");
        assert_eq!(missing.code, ErrorCode::Config);

        let prepared = prepare_deepl_request(
            "Hello",
            "auto",
            "id",
            ReplyTone::Formal,
            &deepl_cfg("", "super-secret-key:fx"),
            None,
        )
        .expect("prepare");
        assert_eq!(prepared.url, DEEPL_FREE_ENDPOINT);
        let debug = format!("{prepared:?}");
        assert!(!debug.contains("super-secret-key:fx"));
        assert!(debug.contains("Secret"));
        assert!(prepared.body.get("source_lang").is_none());
        assert!(prepared.body.get("formality").is_none());
        assert_eq!(prepared.body["target_lang"], "ID");
    }

    #[test]
    fn maps_languages_and_formality_accurately() {
        assert_eq!(map_deepl_source_lang("auto"), None);
        assert_eq!(map_deepl_source_lang("en"), Some("EN"));
        assert_eq!(map_deepl_source_lang("id"), Some("ID"));
        assert_eq!(map_deepl_source_lang("zh-CN"), Some("ZH"));
        assert_eq!(map_deepl_source_lang("zh-TW"), Some("ZH"));
        assert_eq!(map_deepl_source_lang("pt"), Some("PT"));
        assert_eq!(map_deepl_source_lang("ja"), Some("JA"));
        assert_eq!(map_deepl_source_lang("ko"), Some("KO"));
        assert_eq!(map_deepl_source_lang("es"), Some("ES"));
        assert_eq!(map_deepl_source_lang("fr"), Some("FR"));
        assert_eq!(map_deepl_source_lang("de"), Some("DE"));
        assert_eq!(map_deepl_source_lang("ar"), Some("AR"));
        assert_eq!(map_deepl_source_lang("ru"), Some("RU"));
        assert_eq!(map_deepl_source_lang("nl"), Some("NL"));
        assert_eq!(map_deepl_source_lang("it"), Some("IT"));
        assert_eq!(map_deepl_source_lang("th"), Some("TH"));
        assert_eq!(map_deepl_source_lang("vi"), Some("VI"));
        assert_eq!(map_deepl_source_lang("hi"), Some("HI"));

        assert_eq!(map_deepl_target_lang("en").expect("en"), "EN-US");
        assert_eq!(map_deepl_target_lang("en-GB").expect("en-GB"), "EN-GB");
        assert_eq!(map_deepl_target_lang("id").expect("id"), "ID");
        assert_eq!(map_deepl_target_lang("zh-CN").expect("zh-CN"), "ZH-HANS");
        assert_eq!(map_deepl_target_lang("zh-TW").expect("zh-TW"), "ZH-HANT");
        assert_eq!(map_deepl_target_lang("pt").expect("pt"), "PT-BR");
        assert_eq!(map_deepl_target_lang("pt-PT").expect("pt-PT"), "PT-PT");
        assert_eq!(map_deepl_target_lang("pl").expect("pl"), "PL");
        assert_eq!(
            map_deepl_target_lang("auto").expect_err("auto target").code,
            ErrorCode::InvalidInput
        );

        for lang in [
            "DE", "FR", "IT", "ES", "NL", "PL", "PT-BR", "PT-PT", "JA", "RU",
        ] {
            assert_eq!(
                map_deepl_formality(lang, ReplyTone::Formal),
                Some("prefer_more")
            );
            assert_eq!(
                map_deepl_formality(lang, ReplyTone::Casual),
                Some("prefer_less")
            );
        }
        for lang in ["ID", "EN-US", "KO", "ZH-HANS", "AR", "TH", "VI", "HI"] {
            assert_eq!(map_deepl_formality(lang, ReplyTone::Formal), None);
            assert_eq!(map_deepl_formality(lang, ReplyTone::Casual), None);
        }

        let de_req = prepare_deepl_request(
            "Hallo",
            "de",
            "ja",
            ReplyTone::Formal,
            &deepl_cfg("", "key-pro"),
            None,
        )
        .expect("de->ja");
        assert_eq!(de_req.url, DEEPL_PRO_ENDPOINT);
        assert_eq!(de_req.body["source_lang"], "DE");
        assert_eq!(de_req.body["target_lang"], "JA");
        assert_eq!(de_req.body["formality"], "prefer_more");

        let parsed = parse_deepl_response(&json!({
            "translations": [{
                "detected_source_language": "ZH",
                "text": "Halo dunia"
            }]
        }))
        .expect("parse deepl response");
        assert_eq!(parsed.translated_text, "Halo dunia");
        assert_eq!(parsed.detected_source_lang.as_deref(), Some("zh-CN"));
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
                        let len = header
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if raw.len() >= pos + 4 + len {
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
    async fn sends_auth_header_retries_429_and_5xx_and_rejects_oversized_or_403() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        // 1. 429 -> 503 -> 200 OK succeeds and sends DeepL-Auth-Key header.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let server = tokio::spawn(async move {
            let mut captured_auth = String::new();
            for idx in 0..3 {
                let (mut s, _) = listener.accept().await.unwrap();
                let raw = read_http_req(&mut s).await;
                if idx == 0 {
                    captured_auth = raw;
                }
                hits_srv.fetch_add(1, Ordering::SeqCst);
                match idx {
                    0 => write_http_resp(&mut s, "429 Too Many Requests", "").await,
                    1 => write_http_resp(&mut s, "503 Service Unavailable", "").await,
                    _ => {
                        write_http_resp(
                            &mut s,
                            "200 OK",
                            r#"{"translations":[{"detected_source_language":"EN","text":"Halo, dunia!"}]}"#,
                        )
                        .await;
                    }
                }
            }
            captured_auth
        });

        let client = DeeplClient::new().expect("deepl client");
        let cfg = deepl_cfg(&format!("http://{addr}"), "test-deepl-key:fx");
        let out = client
            .translate_langs_with_secret("Hello, world!", "en", "id", ReplyTone::Casual, &cfg, None)
            .await
            .expect("should recover on attempt 3");
        assert_eq!(out.translated_text, "Halo, dunia!");
        assert_eq!(out.detected_source_lang.as_deref(), Some("en"));
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        let first_req = server.await.unwrap();
        assert!(
            first_req
                .to_ascii_lowercase()
                .contains("authorization: deepl-auth-key test-deepl-key:fx"),
            "missing DeepL-Auth-Key header: {first_req}"
        );

        // 2. 403 Forbidden and 456 Quota Exceeded must NOT retry and return sanitized details.
        for (status, body, expected_msg) in [
            (
                "403 Forbidden",
                r#"{"message":"Wrong endpoint or invalid auth key"}"#,
                "DeepL returned HTTP 403: Wrong endpoint or invalid auth key",
            ),
            (
                "456 Quota Exceeded",
                r#"{"message":"Quota exceeded for this billing period"}"#,
                "DeepL returned HTTP 456: Quota exceeded for this billing period",
            ),
        ] {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let a = l.local_addr().unwrap();
            let h = Arc::new(AtomicUsize::new(0));
            let hs = Arc::clone(&h);
            let srv = tokio::spawn(async move {
                let (mut s, _) = l.accept().await.unwrap();
                let _ = read_http_req(&mut s).await;
                hs.fetch_add(1, Ordering::SeqCst);
                write_http_resp(&mut s, status, body).await;
            });
            let c = deepl_cfg(&format!("http://{a}"), "bad-key:fx");
            let err = client
                .translate_langs_with_secret("Hello", "en", "id", ReplyTone::Casual, &c, None)
                .await
                .expect_err("non-retryable 4xx must fail");
            assert_eq!(err.code, ErrorCode::Network);
            assert_eq!(err.message, expected_msg);
            assert_eq!(
                h.load(Ordering::SeqCst),
                1,
                "status {status} must not retry"
            );
            srv.await.unwrap();
        }

        // 3. Oversized body (> 2 MiB) fails immediately without retrying.
        let l_big = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_big = l_big.local_addr().unwrap();
        let h_big = Arc::new(AtomicUsize::new(0));
        let hs_big = Arc::clone(&h_big);
        let srv_big = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let (mut s, _) = l_big.accept().await.unwrap();
            let _ = read_http_req(&mut s).await;
            hs_big.fetch_add(1, Ordering::SeqCst);
            let declared = MAX_HTTP_RESPONSE_BYTES + 1;
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
            );
            let _ = s.write_all(hdr.as_bytes()).await;
            let _ = s.shutdown().await;
        });
        let c_big = deepl_cfg(&format!("http://{a_big}"), "k:fx");
        let err_big = client
            .translate_langs_with_secret("Hello", "en", "id", ReplyTone::Casual, &c_big, None)
            .await
            .expect_err("oversized body must fail");
        assert_eq!(err_big.code, ErrorCode::Network);
        assert!(err_big.message.contains("maximum allowed size"));
        assert_eq!(h_big.load(Ordering::SeqCst), 1);
        srv_big.await.unwrap();
    }
}
