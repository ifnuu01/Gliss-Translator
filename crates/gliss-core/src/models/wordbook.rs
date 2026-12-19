//! Wire DTOs for the personal wordbook, filters, study pulse, and spaced-repetition review.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordbookFilter {
    All,
    Today,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MasteryFilter {
    #[default]
    All,
    Learning,
    Mastered,
    Due,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKindFilter {
    #[default]
    All,
    Words,
    Sentences,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateBucket {
    Today,
    Yesterday,
    Earlier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewRating {
    Again,
    Good,
    Easy,
}

fn default_word_source_lang() -> String {
    "en".to_owned()
}

fn default_word_target_lang() -> String {
    "id".to_owned()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordEntry {
    pub id: i64,
    pub term: String,
    pub phonetic: String,
    pub pos: String,
    pub meaning: String,
    pub group: DateBucket,
    pub date_label: String,
    #[serde(default = "default_word_source_lang")]
    pub source_lang: String,
    #[serde(default = "default_word_target_lang")]
    pub target_lang: String,
    #[serde(default)]
    pub review_count: u32,
    #[serde(default)]
    pub ease_level: u8,
    #[serde(default)]
    pub next_review_date: String,
    #[serde(default)]
    pub last_reviewed_epoch: i64,
    #[serde(default)]
    pub example_sentence: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub tags: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyPulse {
    pub saved_today: u64,
    pub streak_days: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportWordbookResult {
    pub imported: usize,
    pub updated: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DueReviewPayload {
    pub items: Vec<WordEntry>,
    pub due_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordbookPayload {
    pub items: Vec<WordEntry>,
    pub total_count: u64,
    #[serde(default)]
    pub has_more: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wordbook_payload_matches_frontend_shape() {
        let payload = WordbookPayload {
            items: vec![WordEntry {
                id: 3,
                term: "caveat".to_owned(),
                phonetic: "/ˈkæv.i.æt/".to_owned(),
                pos: "noun".to_owned(),
                meaning: "Catatan peringatan.".to_owned(),
                group: DateBucket::Yesterday,
                date_label: "Yesterday".to_owned(),
                source_lang: "en".to_owned(),
                target_lang: "id".to_owned(),
                review_count: 0,
                ease_level: 0,
                next_review_date: String::new(),
                last_reviewed_epoch: 0,
                example_sentence: String::new(),
                notes: String::new(),
                tags: String::new(),
            }],
            total_count: 10,
            has_more: true,
        };
        let value = serde_json::to_value(&payload).expect("serialize");
        assert_eq!(value["totalCount"], 10);
        assert_eq!(value["hasMore"], true);
        assert_eq!(value["items"][0]["group"], "Yesterday");
        assert_eq!(value["items"][0]["dateLabel"], "Yesterday");
    }

    #[test]
    fn wordbook_filter_accepts_only_known_values() {
        let all: WordbookFilter = serde_json::from_value(json!("all")).expect("all");
        let today: WordbookFilter = serde_json::from_value(json!("today")).expect("today");
        assert_eq!((all, today), (WordbookFilter::All, WordbookFilter::Today));
        assert!(serde_json::from_value::<WordbookFilter>(json!("week")).is_err());
    }
}
