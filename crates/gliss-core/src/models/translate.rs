//! Wire DTOs for translation, single-word inspection, and OCR language discovery.

use serde::{Deserialize, Serialize};

use crate::config::{Direction, ReplyTone};
pub use crate::translator::MAX_TRANSLATE_CHARS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TranslateRequest {
    pub req_id: u64,
    pub text: String,
    pub direction: Direction,
    pub tech_safe: bool,
    pub tone: ReplyTone,
    #[serde(default)]
    pub direction_locked: bool,
    #[serde(default)]
    pub source_lang: Option<String>,
    #[serde(default)]
    pub target_lang: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LexiconInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romanization: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
}

impl LexiconInfo {
    pub fn is_empty(&self) -> bool {
        self.romanization.as_deref().unwrap_or("").trim().is_empty()
            && self.definition.as_deref().unwrap_or("").trim().is_empty()
            && self.synonyms.is_empty()
            && self.example.as_deref().unwrap_or("").trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResponse {
    pub req_id: u64,
    pub translated_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_direction: Option<Direction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_source_lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_target_lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phonetic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of_speech: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lexicon: Option<LexiconInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_used: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub used_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestResult {
    pub provider_label: String,
    pub model: String,
    pub latency_ms: u64,
    pub sample_output: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelInfo {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderModelsResult {
    pub provider_label: String,
    pub models: Vec<ProviderModelInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectWordResponse {
    pub word: String,
    pub translated_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phonetic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of_speech: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_source_lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_target_lang: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLanguageInfo {
    pub tag: String,
    pub display_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn translate_request_parses_frontend_payload() {
        let req: TranslateRequest = serde_json::from_value(json!({
            "reqId": 42,
            "text": "retry handler",
            "direction": "id-en",
            "techSafe": false,
            "tone": "formal"
        }))
        .expect("parse");
        assert_eq!(req.req_id, 42);
        assert_eq!(req.direction, Direction::IdEn);
        assert!(!req.tech_safe);
        assert_eq!(req.tone, ReplyTone::Formal);
        assert!(!req.direction_locked);

        let locked_req: TranslateRequest = serde_json::from_value(json!({
            "reqId": 43,
            "text": "retry handler",
            "direction": "id-en",
            "techSafe": true,
            "tone": "casual",
            "directionLocked": true
        }))
        .expect("parse locked");
        assert!(locked_req.direction_locked);
    }

    #[test]
    fn translate_response_omits_absent_optionals() {
        let resp = TranslateResponse {
            req_id: 1,
            translated_text: "halo".to_owned(),
            detected_direction: None,
            detected_source_lang: None,
            effective_target_lang: None,
            phonetic: Some("/həˈloʊ/".to_owned()),
            part_of_speech: None,
            lexicon: None,
            provider_used: None,
            used_fallback: false,
        };
        assert_eq!(
            serde_json::to_value(&resp).expect("serialize"),
            json!({ "reqId": 1, "translatedText": "halo", "phonetic": "/həˈloʊ/" })
        );

        let fallback_resp = TranslateResponse {
            provider_used: Some("Google GTX".to_owned()),
            used_fallback: true,
            ..resp
        };
        assert_eq!(
            serde_json::to_value(&fallback_resp).expect("serialize fallback"),
            json!({
                "reqId": 1,
                "translatedText": "halo",
                "phonetic": "/həˈloʊ/",
                "providerUsed": "Google GTX",
                "usedFallback": true
            })
        );
    }

    #[test]
    fn provider_test_result_serializes_camel_case_and_round_trips() {
        let result = ProviderTestResult {
            provider_label: "DeepL".to_owned(),
            model: "deepl-free".to_owned(),
            latency_ms: 142,
            sample_output: "Halo, dunia!".to_owned(),
        };
        let value = serde_json::to_value(&result).expect("serialize ProviderTestResult");
        assert_eq!(
            value,
            json!({
                "providerLabel": "DeepL",
                "model": "deepl-free",
                "latencyMs": 142,
                "sampleOutput": "Halo, dunia!"
            })
        );
        let parsed: ProviderTestResult =
            serde_json::from_value(value).expect("deserialize ProviderTestResult");
        assert_eq!(parsed, result);
    }

    #[test]
    fn provider_model_info_and_result_serialize_camel_case_and_round_trip() {
        let model_no_owner = ProviderModelInfo {
            id: "gemini-2.5-flash".to_owned(),
            label: "Gemini 2.5 Flash".to_owned(),
            owned_by: None,
        };
        let model_no_owner_json =
            serde_json::to_value(&model_no_owner).expect("serialize model without owner");
        assert_eq!(
            model_no_owner_json,
            json!({
                "id": "gemini-2.5-flash",
                "label": "Gemini 2.5 Flash"
            })
        );
        assert!(model_no_owner_json.get("ownedBy").is_none());

        let result = ProviderModelsResult {
            provider_label: "Groq".to_owned(),
            models: vec![
                ProviderModelInfo {
                    id: "llama-3.3-70b-versatile".to_owned(),
                    label: "llama-3.3-70b-versatile".to_owned(),
                    owned_by: Some("Meta".to_owned()),
                },
                model_no_owner,
            ],
        };
        let value = serde_json::to_value(&result).expect("serialize ProviderModelsResult");
        assert_eq!(
            value,
            json!({
                "providerLabel": "Groq",
                "models": [
                    {
                        "id": "llama-3.3-70b-versatile",
                        "label": "llama-3.3-70b-versatile",
                        "ownedBy": "Meta"
                    },
                    {
                        "id": "gemini-2.5-flash",
                        "label": "Gemini 2.5 Flash"
                    }
                ]
            })
        );
        let parsed: ProviderModelsResult =
            serde_json::from_value(value).expect("deserialize ProviderModelsResult");
        assert_eq!(parsed, result);
    }

    #[test]
    fn lexicon_info_always_serializes_synonyms_array_when_empty() {
        let info = LexiconInfo {
            definition: Some("a word".to_owned()),
            synonyms: vec![],
            ..Default::default()
        };
        let json = serde_json::to_string(&info).expect("serialize LexiconInfo");
        assert!(json.contains(r#""synonyms":[]"#), "unexpected json: {json}");
    }

    #[test]
    fn translate_request_rejects_unknown_fields() {
        let res = serde_json::from_value::<TranslateRequest>(json!({
            "reqId": 1,
            "text": "hello",
            "direction": "en-id",
            "techSafe": true,
            "tone": "casual",
            "unexpectedField": "boom"
        }));
        assert!(res.is_err(), "deny_unknown_fields must reject unknown keys");
    }
}
