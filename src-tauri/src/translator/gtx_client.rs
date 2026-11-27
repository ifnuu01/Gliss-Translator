//! Async Google GTX translation client using `reqwest` (`native-tls` / schannel).
//!
//! Handles deterministic 8-second timeouts, clean chunking for inputs longer than 4500 chars
//! across paragraph/sentence boundaries, and extraction of multi-segment translations plus
//! phonetic (`dt=rm`) and part-of-speech (`dt=bd`) lexicon metadata.

use std::time::Duration;

use reqwest::{Client, StatusCode, Url};
use serde_json::Value;

use crate::config::Direction;
use crate::ipc::{ErrorCode, GlossaError};

pub const GTX_DEFAULT_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
pub const MYMEMORY_DEFAULT_ENDPOINT: &str = "https://api.mymemory.translated.net/get";
pub const MYMEMORY_MAX_CHUNK_CHARS: usize = 500;
pub const HTTP_TIMEOUT_SECS: u64 = 8;
pub const MAX_CHUNK_CHARS: usize = 4500;
const SHORT_LEXICON_MAX_WORDS: usize = 4;

/// Parsed result returned by Google GTX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GtxOutput {
    pub translated_text: String,
    pub phonetic: Option<String>,
    pub part_of_speech: Option<String>,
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
    mymemory_endpoint: String,
}

impl GtxClient {
    pub fn new() -> Result<Self, GlossaError> {
        Self::with_endpoint(GTX_DEFAULT_ENDPOINT)
    }

    pub fn with_endpoint(endpoint: impl Into<String>) -> Result<Self, GlossaError> {
        let client = build_http_client()?;
        Ok(Self {
            client,
            endpoint: endpoint.into(),
            mymemory_endpoint: MYMEMORY_DEFAULT_ENDPOINT.to_owned(),
        })
    }

    async fn translate_chunk_mymemory(
        &self,
        text: &str,
        direction: Direction,
    ) -> Result<GtxOutput, GlossaError> {
        let url = build_mymemory_url(&self.mymemory_endpoint, text, direction)?;
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|err| map_reqwest_error(&err, "MyMemory"))?;

        let status = response.status();
        if !status.is_success() {
            return Err(map_http_status(status, "MyMemory"));
        }

        let payload: Value = response.json().await.map_err(|err| {
            GlossaError::new(
                ErrorCode::Network,
                format!("MyMemory returned invalid JSON: {err}"),
            )
        })?;

        parse_mymemory_response(&payload)
    }

    pub async fn translate(
        &self,
        text: &str,
        direction: Direction,
    ) -> Result<GtxOutput, GlossaError> {
        if text.trim().is_empty() {
            return Err(GlossaError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }

        let chunks = split_into_chunks(text, MAX_CHUNK_CHARS);
        let include_lexicon = chunks.len() == 1 && is_short_lexicon_query(text);
        let mut combined = String::with_capacity(text.len());
        let mut phonetic = None;
        let mut part_of_speech = None;

        for (idx, chunk) in chunks.iter().enumerate() {
            let url = build_gtx_url(&self.endpoint, &chunk.text, direction)?;
            let response = self
                .client
                .get(url)
                .send()
                .await
                .map_err(|err| map_reqwest_error(&err, "Google Translate"))?;

            let status = response.status();
            let parsed = if status == StatusCode::TOO_MANY_REQUESTS
                && chunk.text.chars().count() <= MYMEMORY_MAX_CHUNK_CHARS
            {
                match self.translate_chunk_mymemory(&chunk.text, direction).await {
                    Ok(fallback) => fallback,
                    Err(_) => return Err(map_http_status(status, "Google Translate")),
                }
            } else if !status.is_success() {
                return Err(map_http_status(status, "Google Translate"));
            } else {
                let payload: Value = response.json().await.map_err(|err| {
                    GlossaError::new(
                        ErrorCode::Network,
                        format!("Google Translate returned invalid JSON: {err}"),
                    )
                })?;

                parse_gtx_response(&payload, include_lexicon && idx == 0)?
            };

            if idx > 0 {
                combined.push_str(chunk.separator_before);
            }
            combined.push_str(&parsed.translated_text);

            if include_lexicon && idx == 0 {
                phonetic = parsed.phonetic;
                part_of_speech = parsed.part_of_speech;
            }
        }

        Ok(GtxOutput {
            translated_text: combined,
            phonetic,
            part_of_speech,
        })
    }
}

/// Convenience wrapper for one-off async GTX translations.
pub async fn translate(text: &str, direction: Direction) -> Result<GtxOutput, GlossaError> {
    let client = GtxClient::new()?;
    client.translate(text, direction).await
}

/// Shared HTTP client builder configured with `native-tls` and an 8-second timeout.
pub fn build_http_client() -> Result<Client, GlossaError> {
    Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .user_agent("Glossa/0.1")
        .build()
        .map_err(|err| {
            GlossaError::new(
                ErrorCode::Network,
                format!("Failed to initialize HTTP client: {err}"),
            )
        })
}

/// Builds a GTX request URL with `client=gtx`, language pair, `dt=t`, `dt=rm`, `dt=bd`, and `q`.
pub fn build_gtx_url(
    endpoint: &str,
    text: &str,
    direction: Direction,
) -> Result<Url, GlossaError> {
    let (source_lang, target_lang) = match direction {
        Direction::EnId => ("en", "id"),
        Direction::IdEn => ("id", "en"),
    };

    Url::parse_with_params(
        endpoint,
        &[
            ("client", "gtx"),
            ("sl", source_lang),
            ("tl", target_lang),
            ("dt", "t"),
            ("dt", "rm"),
            ("dt", "bd"),
            ("q", text),
        ],
    )
    .map_err(|err| {
        GlossaError::new(
            ErrorCode::Config,
            format!("Invalid GTX endpoint URL '{endpoint}': {err}"),
        )
    })
}

/// Builds a MyMemory free fallback URL with `q` and `langpair` (`en|id` or `id|en`).
pub fn build_mymemory_url(
    endpoint: &str,
    text: &str,
    direction: Direction,
) -> Result<Url, GlossaError> {
    let langpair = match direction {
        Direction::EnId => "en|id",
        Direction::IdEn => "id|en",
    };

    Url::parse_with_params(endpoint, &[("q", text), ("langpair", langpair)]).map_err(|err| {
        GlossaError::new(
            ErrorCode::Config,
            format!("Invalid MyMemory endpoint URL '{endpoint}': {err}"),
        )
    })
}

/// Parses MyMemory JSON responses, rejecting non-200 `responseStatus` or empty translations.
pub fn parse_mymemory_response(payload: &Value) -> Result<GtxOutput, GlossaError> {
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
        return Err(GlossaError::new(ErrorCode::Network, message));
    }

    let translated = payload
        .get("responseData")
        .and_then(|data| data.get("translatedText"))
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| {
            GlossaError::new(
                ErrorCode::Network,
                "MyMemory fallback returned an empty translation.",
            )
        })?;

    Ok(GtxOutput {
        translated_text: translated.to_owned(),
        phonetic: None,
        part_of_speech: None,
    })
}

/// Parses Google GTX JSON response arrays into translated text, optional phonetic transcription
/// (`dt=rm`), and optional part of speech (`dt=bd`).
pub fn parse_gtx_response(payload: &Value, include_lexicon: bool) -> Result<GtxOutput, GlossaError> {
    let root = payload.as_array().ok_or_else(|| {
        GlossaError::new(
            ErrorCode::Network,
            "Unexpected Google Translate response shape (expected array).",
        )
    })?;

    let segments = root
        .first()
        .and_then(Value::as_array)
        .ok_or_else(|| {
            GlossaError::new(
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
        return Err(GlossaError::new(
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

    Ok(GtxOutput {
        translated_text: translated,
        phonetic,
        part_of_speech,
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

pub fn map_reqwest_error(err: &reqwest::Error, provider: &str) -> GlossaError {
    if err.is_timeout() {
        return GlossaError::new(
            ErrorCode::Network,
            format!("{provider} request timed out after {HTTP_TIMEOUT_SECS}s."),
        );
    }
    if err.is_connect() {
        return GlossaError::new(
            ErrorCode::Network,
            format!("Unable to connect to {provider}. Check your internet connection or endpoint."),
        );
    }
    GlossaError::new(
        ErrorCode::Network,
        format!("{provider} request failed: {err}"),
    )
}

pub fn map_http_status(status: StatusCode, provider: &str) -> GlossaError {
    match status {
        StatusCode::TOO_MANY_REQUESTS => GlossaError::new(
            ErrorCode::Network,
            format!("{provider} rate limit reached (HTTP 429). Please retry shortly."),
        ),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => GlossaError::new(
            ErrorCode::Network,
            format!("{provider} rejected authentication (HTTP {}).", status.as_u16()),
        ),
        _ => GlossaError::new(
            ErrorCode::Network,
            format!("{provider} returned HTTP {}.", status.as_u16()),
        ),
    }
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
        if matches!(b, b'.' | b'!' | b'?') && i + 1 < bytes.len() && bytes[i + 1].is_ascii_whitespace()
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
        let url = build_gtx_url(GTX_DEFAULT_ENDPOINT, "hello world", Direction::EnId)
            .expect("build url");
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
            [
                ["noun", ["peringatan", "catatan"], null, "Caveat"]
            ],
            "en"
        ]);

        let parsed = parse_gtx_response(&body, true).expect("parse gtx");
        assert_eq!(parsed.translated_text, "Catatan peringatan. Harap perhatikan.");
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
}
