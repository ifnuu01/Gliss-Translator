//! Bounded Anki TSV export and versioned JSON export/import for the wordbook.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::ipc::{ErrorCode, GlissError, ImportWordbookResult};

use super::db::{db_error, normalize_word_lang, query_local_clock, truncate_term, WordbookDb};
use super::queries::MAX_TERM_CHARS;

pub const MAX_IMPORT_JSON_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_IMPORT_ITEMS: usize = 5_000;
pub const MAX_EXPORT_ROWS: usize = 50_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WordbookTransferItem {
    term: String,
    #[serde(default)]
    phonetic: Option<String>,
    #[serde(default)]
    pos: Option<String>,
    meaning: String,
    #[serde(default)]
    source_lang: Option<String>,
    #[serde(default)]
    target_lang: Option<String>,
    #[serde(default)]
    example_sentence: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    tags: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WordbookExportEnvelope {
    version: u32,
    items: Vec<WordbookTransferItem>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum WordbookImportInput {
    Envelope { items: Vec<WordbookTransferItem> },
    Array(Vec<WordbookTransferItem>),
}

fn sanitize_tsv_field(raw: &str) -> String {
    raw.replace('\t', " ")
        .replace("\r\n", "<br>")
        .replace(['\r', '\n'], "<br>")
        .trim()
        .to_owned()
}

impl WordbookDb {
    /// Exports saved words as clean 3-column Anki TSV (`Term\tMeaning\tTags`) with sanitized
    /// tabs/newlines, capped at [`MAX_EXPORT_ROWS`].
    pub fn export_anki_tsv(&self) -> Result<String, GlissError> {
        self.export_anki_tsv_limited(MAX_EXPORT_ROWS)
    }

    fn export_anki_tsv_limited(&self, max_rows: usize) -> Result<String, GlissError> {
        let limit = i64::try_from(max_rows).unwrap_or(i64::MAX);
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                r#"
                SELECT term, meaning, example_sentence, notes, tags
                FROM saved_words
                ORDER BY saved_at_epoch DESC, id DESC
                LIMIT ?1
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(db_error)?;

        let mut lines = Vec::new();
        for row in rows {
            let (term, meaning, example, notes, tags) = row.map_err(db_error)?;
            let mut back_parts = Vec::new();
            let clean_meaning = sanitize_tsv_field(&meaning);
            if !clean_meaning.is_empty() {
                back_parts.push(clean_meaning);
            }
            let clean_example = sanitize_tsv_field(&example);
            if !clean_example.is_empty() {
                back_parts.push(clean_example);
            }
            let clean_notes = sanitize_tsv_field(&notes);
            if !clean_notes.is_empty() {
                back_parts.push(clean_notes);
            }
            lines.push(format!(
                "{}\t{}\t{}",
                sanitize_tsv_field(&term),
                back_parts.join("<br>"),
                sanitize_tsv_field(&tags),
            ));
        }

        Ok(lines.join("\n"))
    }

    /// Exports the personal Wordbook as pretty versioned JSON, capped at [`MAX_EXPORT_ROWS`].
    pub fn export_wordbook_json(&self) -> Result<String, GlissError> {
        self.export_wordbook_json_limited(MAX_EXPORT_ROWS)
    }

    fn export_wordbook_json_limited(&self, max_rows: usize) -> Result<String, GlissError> {
        let limit = i64::try_from(max_rows).unwrap_or(i64::MAX);
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                r#"
                SELECT term, phonetic, part_of_speech, meaning, source_lang, target_lang, example_sentence, notes, tags
                FROM saved_words
                ORDER BY saved_at_epoch DESC, id DESC
                LIMIT ?1
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(WordbookTransferItem {
                    term: row.get(0)?,
                    phonetic: Some(row.get(1)?),
                    pos: Some(row.get(2)?),
                    meaning: row.get(3)?,
                    source_lang: Some(row.get(4)?),
                    target_lang: Some(row.get(5)?),
                    example_sentence: Some(row.get(6)?),
                    notes: Some(row.get(7)?),
                    tags: Some(row.get(8)?),
                })
            })
            .map_err(db_error)?;

        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(db_error)?);
        }
        let envelope = WordbookExportEnvelope { version: 1, items };
        serde_json::to_string_pretty(&envelope).map_err(|err| {
            tracing::error!(error = ?err, "failed to serialize wordbook JSON");
            GlissError::new(ErrorCode::Internal, "Failed to serialize Wordbook JSON.")
        })
    }

    /// Validates and atomically imports Wordbook JSON using idempotent `(term_lower, source_lang, target_lang)` upsert.
    pub fn import_wordbook_json(&self, raw_json: &str) -> Result<ImportWordbookResult, GlissError> {
        if raw_json.len() > MAX_IMPORT_JSON_BYTES {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                "Wordbook JSON exceeds the 5 MB limit.",
            ));
        }

        let parsed: WordbookImportInput = serde_json::from_str(raw_json).map_err(|err| {
            GlissError::new(
                ErrorCode::InvalidInput,
                format!("Invalid Wordbook JSON format: {err}"),
            )
        })?;
        let items = match parsed {
            WordbookImportInput::Envelope { items } => items,
            WordbookImportInput::Array(items) => items,
        };
        if items.len() > MAX_IMPORT_ITEMS {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Wordbook import is limited to {MAX_IMPORT_ITEMS} entries."),
            ));
        }

        struct ValidatedRow {
            term: String,
            term_lower: String,
            phonetic: String,
            pos: String,
            meaning: String,
            source_lang: String,
            target_lang: String,
            example_sentence: String,
            notes: String,
            tags: String,
        }

        let mut validated = Vec::with_capacity(items.len());
        for item in items {
            let clean_term = truncate_term(&item.term, MAX_TERM_CHARS);
            let clean_meaning = item.meaning.trim().to_owned();
            if clean_term.is_empty() || clean_meaning.is_empty() {
                return Err(GlissError::new(
                    ErrorCode::InvalidInput,
                    "Every imported entry must include non-empty term and meaning.",
                ));
            }
            let norm_src = normalize_word_lang(item.source_lang.as_deref().unwrap_or("en"), "en");
            let norm_tgt = normalize_word_lang(item.target_lang.as_deref().unwrap_or("id"), "id");
            validated.push(ValidatedRow {
                term_lower: clean_term.to_lowercase(),
                term: clean_term.to_owned(),
                phonetic: item.phonetic.unwrap_or_default().trim().to_owned(),
                pos: item.pos.unwrap_or_default().trim().to_owned(),
                meaning: clean_meaning,
                source_lang: norm_src,
                target_lang: norm_tgt,
                example_sentence: item.example_sentence.unwrap_or_default().trim().to_owned(),
                notes: item.notes.unwrap_or_default().trim().to_owned(),
                tags: item.tags.unwrap_or_default().trim().to_owned(),
            });
        }

        let mut conn = self.lock_conn();
        let (today, _, epoch) = query_local_clock(&conn)?;
        let tx = conn.transaction().map_err(db_error)?;
        let mut imported: usize = 0;
        let mut updated: usize = 0;

        {
            let mut exists_stmt = tx
                .prepare(
                    "SELECT 1 FROM saved_words WHERE term_lower = ?1 AND source_lang = ?2 AND target_lang = ?3 LIMIT 1",
                )
                .map_err(db_error)?;
            let mut upsert_stmt = tx
                .prepare(
                    r#"
                    INSERT INTO saved_words (
                        term,
                        term_lower,
                        phonetic,
                        part_of_speech,
                        meaning,
                        saved_date,
                        saved_at_epoch,
                        source_lang,
                        target_lang,
                        example_sentence,
                        notes,
                        tags
                    )
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                    ON CONFLICT(term_lower, source_lang, target_lang) DO UPDATE SET
                        term = excluded.term,
                        meaning = excluded.meaning,
                        phonetic = CASE WHEN excluded.phonetic <> '' THEN excluded.phonetic ELSE saved_words.phonetic END,
                        part_of_speech = CASE WHEN excluded.part_of_speech <> '' THEN excluded.part_of_speech ELSE saved_words.part_of_speech END,
                        example_sentence = CASE WHEN excluded.example_sentence <> '' THEN excluded.example_sentence ELSE saved_words.example_sentence END,
                        notes = CASE WHEN excluded.notes <> '' THEN excluded.notes ELSE saved_words.notes END,
                        tags = CASE WHEN excluded.tags <> '' THEN excluded.tags ELSE saved_words.tags END,
                        saved_date = excluded.saved_date,
                        saved_at_epoch = excluded.saved_at_epoch
                    "#,
                )
                .map_err(db_error)?;

            for row in validated {
                let already_exists = exists_stmt
                    .query_row(
                        params![&row.term_lower, &row.source_lang, &row.target_lang],
                        |_| Ok(()),
                    )
                    .is_ok();
                upsert_stmt
                    .execute(params![
                        row.term,
                        row.term_lower,
                        row.phonetic,
                        row.pos,
                        row.meaning,
                        &today,
                        epoch,
                        row.source_lang,
                        row.target_lang,
                        row.example_sentence,
                        row.notes,
                        row.tags,
                    ])
                    .map_err(db_error)?;
                if already_exists {
                    updated += 1;
                } else {
                    imported += 1;
                }
            }
        }

        tx.commit().map_err(db_error)?;
        Ok(ImportWordbookResult { imported, updated })
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use crate::ipc::{MasteryFilter, ReviewRating, WordbookFilter};

    use super::super::db::{compute_streak_days, WORDBOOK_FILE_NAME};
    use super::super::schema::{read_user_version, CURRENT_SCHEMA_VERSION};
    use super::*;

    #[test]
    fn mastery_lang_filters_notes_streak_anki_tsv_and_json_export_import_work() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(WORDBOOK_FILE_NAME);
        {
            let conn = Connection::open(&db_path).expect("seed pre-notes db");
            conn.execute_batch(
                r#"
                CREATE TABLE saved_words (
                    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
                    term                TEXT NOT NULL,
                    term_lower          TEXT NOT NULL,
                    phonetic            TEXT NOT NULL DEFAULT '',
                    part_of_speech      TEXT NOT NULL DEFAULT '',
                    meaning             TEXT NOT NULL,
                    saved_date          TEXT NOT NULL,
                    saved_at_epoch      INTEGER NOT NULL,
                    source_lang         TEXT NOT NULL DEFAULT 'en',
                    target_lang         TEXT NOT NULL DEFAULT 'id',
                    review_count        INTEGER NOT NULL DEFAULT 0,
                    ease_level          INTEGER NOT NULL DEFAULT 0,
                    next_review_date    TEXT NOT NULL DEFAULT '',
                    last_reviewed_epoch INTEGER NOT NULL DEFAULT 0,
                    example_sentence    TEXT NOT NULL DEFAULT '',
                    UNIQUE(term_lower, source_lang, target_lang)
                );
                "#,
            )
            .expect("create");
        }

        let db = WordbookDb::open(&db_path).expect("migrate notes & tags");
        assert_eq!(
            read_user_version(&db.lock_conn()).expect("user_version"),
            CURRENT_SCHEMA_VERSION
        );
        let e1 = db
            .save_word_full(
                "resilient",
                "tangguh\ndan\tlentur",
                Some("/rɪˈzɪl.jənt/"),
                Some("adj"),
                "en",
                "id",
                Some("Systems should stay\nresilient under load."),
            )
            .expect("save e1");
        let e2 = db
            .save_word_full("丈夫", "kuat", None, Some("adj"), "ja", "id", None)
            .expect("save e2");

        // Update notes & tags
        let noted = db
            .update_word_notes(e1.id, "Heard during incident\treview", "architecture, ops")
            .expect("update notes");
        assert_eq!(noted.notes, "Heard during incident\treview");
        assert_eq!(noted.tags, "architecture, ops");
        assert_eq!(
            db.update_word_notes(9999, "x", "y")
                .expect_err("missing")
                .code,
            ErrorCode::NotFound
        );

        // Promote e2 ease to >= 4 (Easy twice: 0 -> 2 -> 4) so it becomes Mastered
        let _ = db
            .submit_word_review(e2.id, ReviewRating::Easy)
            .expect("easy 1");
        let _ = db
            .submit_word_review(e2.id, ReviewRating::Easy)
            .expect("easy 2");

        assert_eq!(
            db.list_wordbook_languages().expect("langs"),
            vec!["en", "ja"]
        );
        assert_eq!(
            db.query_wordbook_filtered(
                "",
                WordbookFilter::All,
                25,
                0,
                Some("ja"),
                MasteryFilter::Mastered
            )
            .expect("ja mastered")
            .total_count,
            1
        );
        assert_eq!(
            db.query_wordbook_filtered(
                "incident",
                WordbookFilter::All,
                25,
                0,
                None,
                MasteryFilter::Learning
            )
            .expect("note search learning")
            .total_count,
            1
        );

        // Anki TSV strictly preserves 3 tab-separated columns without stray tabs/newlines
        let tsv = db.export_anki_tsv().expect("tsv");
        for line in tsv.lines() {
            assert_eq!(
                line.matches('\t').count(),
                2,
                "TSV line must have 2 tabs: {line}"
            );
        }
        assert!(tsv.contains("tangguh<br>dan lentur"));
        assert!(tsv.contains("architecture, ops"));

        // Streak civil-day calculation across month boundary
        assert_eq!(
            compute_streak_days(
                "2026-12-02",
                &[
                    "2026-12-02".to_owned(),
                    "2026-12-01".to_owned(),
                    "2026-11-30".to_owned(),
                    "2026-11-28".to_owned(),
                ]
            ),
            3
        );
        assert_eq!(
            compute_streak_days("2026-12-02", &["2026-11-29".to_owned()]),
            0
        );

        let pulse = db.query_study_pulse().expect("pulse");
        assert_eq!(pulse.saved_today, 2);
        assert_eq!(pulse.streak_days, 1);

        // JSON export & idempotent import
        let exported = db.export_wordbook_json().expect("json");
        let reimport = db.import_wordbook_json(&exported).expect("reimport");
        assert_eq!(reimport.imported, 0);
        assert_eq!(reimport.updated, 2);
        assert_eq!(
            db.import_wordbook_json("{bad json").expect_err("bad").code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.import_wordbook_json(r#"[{"term":"","meaning":"x"}]"#)
                .expect_err("empty term")
                .code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn export_handles_empty_db_special_chars_and_respects_row_limit() {
        assert_eq!(MAX_EXPORT_ROWS, 50_000);
        let db = WordbookDb::open_in_memory().expect("open");

        assert_eq!(db.export_anki_tsv().expect("empty tsv"), "");
        let empty_json: serde_json::Value =
            serde_json::from_str(&db.export_wordbook_json().expect("empty json"))
                .expect("parse empty json");
        assert_eq!(empty_json["version"], 1);
        assert_eq!(empty_json["items"].as_array().map(Vec::len), Some(0));

        for idx in 1..=5 {
            let term = format!("term\t{idx}\r\nline");
            let meaning = format!("meaning\t{idx}\npart");
            db.save_word(&term, &meaning, None, None).expect("seed row");
        }

        let full_tsv = db.export_anki_tsv().expect("full tsv");
        let full_lines: Vec<&str> = full_tsv.lines().collect();
        assert_eq!(full_lines.len(), 5);
        for line in full_lines {
            assert_eq!(line.matches('\t').count(), 2, "TSV line invalid: {line}");
        }

        let limited_tsv = db.export_anki_tsv_limited(2).expect("limited tsv");
        assert_eq!(limited_tsv.lines().count(), 2);

        let limited_json: serde_json::Value =
            serde_json::from_str(&db.export_wordbook_json_limited(2).expect("limited json"))
                .expect("parse limited json");
        assert_eq!(limited_json["items"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn import_wordbook_json_enforces_size_and_item_bounds() {
        let db = WordbookDb::open_in_memory().expect("open");

        let oversized = " ".repeat(MAX_IMPORT_JSON_BYTES + 1);
        assert_eq!(
            db.import_wordbook_json(&oversized)
                .expect_err("oversized JSON rejected")
                .code,
            ErrorCode::InvalidInput
        );

        let many_items: Vec<serde_json::Value> = (0..=MAX_IMPORT_ITEMS)
            .map(|i| serde_json::json!({ "term": format!("w{i}"), "meaning": "m" }))
            .collect();
        let raw = serde_json::to_string(&many_items).expect("serialize");
        assert_eq!(
            db.import_wordbook_json(&raw)
                .expect_err("too many items rejected")
                .code,
            ErrorCode::InvalidInput
        );
    }
}
