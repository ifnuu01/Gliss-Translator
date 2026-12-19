//! Wordbook CRUD queries: save/upsert, paginated search & filtering, deletion, and notes.

use rusqlite::{params, params_from_iter, types::Value, Connection};

use crate::ipc::{
    EntryKindFilter, ErrorCode, GlissError, MasteryFilter, WordEntry, WordbookFilter,
    WordbookPayload,
};

use super::db::{
    collect_rows, db_error, map_word_row, normalize_word_lang, query_local_clock, LocalClock,
    WordbookDb,
};
pub use super::db::{escape_like_pattern, truncate_term};

pub const MAX_TERM_CHARS: usize = 240;
pub const DEFAULT_WORDBOOK_PAGE_SIZE: usize = 25;
pub const WORDBOOK_QUERY_LIMIT: usize = 300;
pub const MAX_BULK_DELETE_IDS: usize = 1_000;

impl WordbookDb {
    /// Saves a word with default `en -> id` pair or updates a matching row in-place.
    pub fn save_word(
        &self,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
    ) -> Result<WordEntry, GlissError> {
        self.save_word_with_langs(term, meaning, phonetic, pos, "en", "id")
    }

    /// Saves a word tagged with `source_lang` and `target_lang` using composite conflict key
    /// `(term_lower, source_lang, target_lang)`.
    pub fn save_word_with_langs(
        &self,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<WordEntry, GlissError> {
        self.save_word_full(term, meaning, phonetic, pos, source_lang, target_lang, None)
    }

    /// Saves a word tagged with `source_lang`, `target_lang`, and an optional example sentence.
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors existing public wordbook API kept compatible across gliss and gliss-native"
    )]
    pub fn save_word_full(
        &self,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
        source_lang: &str,
        target_lang: &str,
        example_sentence: Option<&str>,
    ) -> Result<WordEntry, GlissError> {
        let conn = self.lock_conn();
        let (today, yesterday, epoch) = query_local_clock(&conn)?;
        let clock = LocalClock {
            today: &today,
            yesterday: &yesterday,
            epoch,
        };
        let norm_src = normalize_word_lang(source_lang, "en");
        let norm_tgt = normalize_word_lang(target_lang, "id");
        Self::save_word_on_conn(
            &conn,
            term,
            meaning,
            phonetic,
            pos,
            &norm_src,
            &norm_tgt,
            example_sentence,
            &today,
            clock,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal SQLite insert helper accepting explicit column values and injected clock for deterministic tests"
    )]
    pub(crate) fn save_word_on_conn(
        conn: &Connection,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
        source_lang: &str,
        target_lang: &str,
        example_sentence: Option<&str>,
        saved_date: &str,
        clock: LocalClock<'_>,
    ) -> Result<WordEntry, GlissError> {
        let clean_term = truncate_term(term, MAX_TERM_CHARS);
        if clean_term.is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Word cannot be empty.",
            ));
        }

        let clean_meaning = meaning.trim();
        if clean_meaning.is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Meaning cannot be empty.",
            ));
        }

        let term_lower = clean_term.to_lowercase();
        let clean_phonetic = phonetic.map(str::trim).unwrap_or("");
        let clean_pos = pos.map(str::trim).unwrap_or("");
        let clean_example = example_sentence.map(str::trim).unwrap_or("");

        conn.query_row(
            r#"
            INSERT INTO saved_words (
                term, term_lower, phonetic, part_of_speech, meaning,
                saved_date, saved_at_epoch, source_lang, target_lang, example_sentence
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(term_lower, source_lang, target_lang) DO UPDATE SET
                term = excluded.term,
                meaning = excluded.meaning,
                phonetic = CASE WHEN excluded.phonetic <> '' THEN excluded.phonetic ELSE saved_words.phonetic END,
                part_of_speech = CASE WHEN excluded.part_of_speech <> '' THEN excluded.part_of_speech ELSE saved_words.part_of_speech END,
                example_sentence = CASE WHEN excluded.example_sentence <> '' THEN excluded.example_sentence ELSE saved_words.example_sentence END,
                saved_date = excluded.saved_date,
                saved_at_epoch = excluded.saved_at_epoch
            RETURNING id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags"#,
            params![
                clean_term,
                term_lower,
                clean_phonetic,
                clean_pos,
                clean_meaning,
                saved_date,
                clock.epoch,
                source_lang,
                target_lang,
                clean_example,
            ],
            |row| map_word_row(row, clock.today, clock.yesterday),
        )
        .map_err(db_error)
    }

    /// Queries saved words ordered newest-first (capped at [`WORDBOOK_QUERY_LIMIT`]), filtered by
    /// `All` or `Today` and optional case-insensitive substring matching across `term` and
    /// `meaning`.
    pub fn query_wordbook(
        &self,
        query: &str,
        filter: WordbookFilter,
    ) -> Result<WordbookPayload, GlissError> {
        self.query_wordbook_page(query, filter, WORDBOOK_QUERY_LIMIT, 0)
    }

    /// Queries a single page of saved words ordered newest-first with clamped `limit`
    /// (`1..=WORDBOOK_QUERY_LIMIT`) and `offset` for infinite scroll.
    pub fn query_wordbook_page(
        &self,
        query: &str,
        filter: WordbookFilter,
        limit: usize,
        offset: usize,
    ) -> Result<WordbookPayload, GlissError> {
        self.query_wordbook_filtered(query, filter, limit, offset, None, MasteryFilter::All)
    }

    /// Returns `true` if a matching `(term_lower, source_lang, target_lang)` row already exists.
    pub fn has_word_entry(&self, term: &str, source_lang: &str, target_lang: &str) -> bool {
        let clean = truncate_term(term, MAX_TERM_CHARS);
        if clean.is_empty() {
            return false;
        }
        let norm_src = normalize_word_lang(source_lang, "en");
        let norm_tgt = normalize_word_lang(target_lang, "id");
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT 1 FROM saved_words WHERE term_lower = ?1 AND source_lang = ?2 AND target_lang = ?3 LIMIT 1",
            params![clean.to_lowercase(), norm_src, norm_tgt],
            |_row| Ok(true),
        )
        .unwrap_or(false)
    }

    /// Queries a single page of saved words with optional source-language and mastery filters.
    pub fn query_wordbook_filtered(
        &self,
        query: &str,
        filter: WordbookFilter,
        limit: usize,
        offset: usize,
        lang_filter: Option<&str>,
        mastery_filter: MasteryFilter,
    ) -> Result<WordbookPayload, GlissError> {
        self.query_wordbook_with_kind(
            query,
            filter,
            limit,
            offset,
            lang_filter,
            mastery_filter,
            EntryKindFilter::All,
        )
    }

    /// Queries a single page of saved words with optional source-language, mastery, and word/sentence kind filters.
    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors existing public wordbook query API kept compatible for parallel TKT-742-51"
    )]
    pub fn query_wordbook_with_kind(
        &self,
        query: &str,
        filter: WordbookFilter,
        limit: usize,
        offset: usize,
        lang_filter: Option<&str>,
        mastery_filter: MasteryFilter,
        kind_filter: EntryKindFilter,
    ) -> Result<WordbookPayload, GlissError> {
        let conn = self.lock_conn();
        let (today, yesterday, _) = query_local_clock(&conn)?;
        Self::query_wordbook_filtered_on_conn(
            &conn,
            query,
            filter,
            &today,
            &yesterday,
            limit,
            offset,
            lang_filter,
            mastery_filter,
            kind_filter,
        )
    }

    #[cfg(test)]
    #[allow(
        clippy::too_many_arguments,
        reason = "test helper forwarding explicit query filter and clock parameters"
    )]
    pub(crate) fn query_wordbook_on_conn(
        conn: &Connection,
        query: &str,
        filter: WordbookFilter,
        today: &str,
        yesterday: &str,
        limit: usize,
        offset: usize,
    ) -> Result<WordbookPayload, GlissError> {
        Self::query_wordbook_filtered_on_conn(
            conn,
            query,
            filter,
            today,
            yesterday,
            limit,
            offset,
            None,
            MasteryFilter::All,
            EntryKindFilter::All,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal SQLite query helper accepting explicit pagination, filter, and injected clock parameters"
    )]
    pub(crate) fn query_wordbook_filtered_on_conn(
        conn: &Connection,
        query: &str,
        filter: WordbookFilter,
        today: &str,
        yesterday: &str,
        limit: usize,
        offset: usize,
        lang_filter: Option<&str>,
        mastery_filter: MasteryFilter,
        kind_filter: EntryKindFilter,
    ) -> Result<WordbookPayload, GlissError> {
        let trimmed_query = query.trim();
        let clamped_limit = i64::try_from(limit.clamp(1, WORDBOOK_QUERY_LIMIT)).unwrap_or(300);
        let offset_i64 = i64::try_from(offset).unwrap_or(i64::MAX);

        let mut clauses: Vec<String> = Vec::new();
        let mut sql_params: Vec<Value> = Vec::new();

        if filter == WordbookFilter::Today {
            sql_params.push(Value::from(today.to_owned()));
            clauses.push(format!("saved_date = ?{}", sql_params.len()));
        }

        if !trimmed_query.is_empty() {
            sql_params.push(Value::from(escape_like_pattern(
                &trimmed_query.to_lowercase(),
            )));
            let idx = sql_params.len();
            clauses.push(format!(
                "(term_lower LIKE ?{idx} ESCAPE '\\' OR LOWER(meaning) LIKE ?{idx} ESCAPE '\\' OR LOWER(notes) LIKE ?{idx} ESCAPE '\\' OR LOWER(tags) LIKE ?{idx} ESCAPE '\\')"
            ));
        }

        if let Some(raw_lang) = lang_filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            let norm_lang = normalize_word_lang(raw_lang, raw_lang);
            sql_params.push(Value::from(norm_lang));
            clauses.push(format!("source_lang = ?{}", sql_params.len()));
        }

        match mastery_filter {
            MasteryFilter::All => {}
            MasteryFilter::Learning => {
                clauses.push("ease_level < 4".to_owned());
            }
            MasteryFilter::Mastered => {
                clauses.push("ease_level >= 4".to_owned());
            }
            MasteryFilter::Due => {
                sql_params.push(Value::from(today.to_owned()));
                clauses.push(format!(
                    "(next_review_date = '' OR next_review_date <= ?{})",
                    sql_params.len()
                ));
            }
        }

        match kind_filter {
            EntryKindFilter::All => {}
            EntryKindFilter::Words => {
                clauses.push("gliss_is_word(term) = 1".to_owned());
            }
            EntryKindFilter::Sentences => {
                clauses.push("gliss_is_word(term) = 0".to_owned());
            }
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) FROM saved_words{where_sql}");
        let total_count: i64 = conn
            .query_row(&count_sql, params_from_iter(sql_params.iter()), |row| {
                row.get(0)
            })
            .map_err(db_error)?;

        let limit_idx = sql_params.len() + 1;
        let offset_idx = sql_params.len() + 2;
        sql_params.push(Value::from(clamped_limit));
        sql_params.push(Value::from(offset_i64));

        let data_sql = format!(
            "SELECT id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags FROM saved_words{where_sql} ORDER BY saved_at_epoch DESC, id DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
        );
        let mut stmt = conn.prepare(&data_sql).map_err(db_error)?;
        let rows = stmt
            .query_map(params_from_iter(sql_params.iter()), |row| {
                map_word_row(row, today, yesterday)
            })
            .map_err(db_error)?;
        let items = collect_rows(rows)?;

        let total_count_u64 = u64::try_from(total_count).unwrap_or(0);
        let has_more = (offset as u64).saturating_add(items.len() as u64) < total_count_u64;

        Ok(WordbookPayload {
            items,
            total_count: total_count_u64,
            has_more,
        })
    }

    /// Deletes a saved word by primary key, returning [`ErrorCode::InvalidInput`] for non-positive
    /// ids and [`ErrorCode::NotFound`] when no row matches.
    pub fn delete_word(&self, id: i64) -> Result<(), GlissError> {
        if id <= 0 {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Word id {id} is not valid."),
            ));
        }

        let conn = self.lock_conn();
        let affected = conn
            .execute("DELETE FROM saved_words WHERE id = ?1", params![id])
            .map_err(db_error)?;
        if affected == 0 {
            return Err(GlissError::new(
                ErrorCode::NotFound,
                format!("Word id {id} was not found."),
            ));
        }
        Ok(())
    }

    /// Deletes multiple saved words atomically inside a single SQLite transaction.
    ///
    /// Rejects empty lists, batches larger than [`MAX_BULK_DELETE_IDS`], or any non-positive id
    /// with [`ErrorCode::InvalidInput`] before opening a transaction, and returns the exact number
    /// of deleted rows.
    pub fn delete_words(&self, ids: &[i64]) -> Result<u64, GlissError> {
        if ids.is_empty() {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                "At least one word id is required for bulk deletion.",
            ));
        }
        if ids.len() > MAX_BULK_DELETE_IDS {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Bulk deletion is limited to {MAX_BULK_DELETE_IDS} word ids per request."),
            ));
        }
        for &id in ids {
            if id <= 0 {
                return Err(GlissError::new(
                    ErrorCode::InvalidInput,
                    format!("Word id {id} is not valid."),
                ));
            }
        }

        let mut conn = self.lock_conn();
        let tx = conn.transaction().map_err(db_error)?;
        let mut deleted: u64 = 0;
        {
            let mut stmt = tx
                .prepare("DELETE FROM saved_words WHERE id = ?1")
                .map_err(db_error)?;
            for &id in ids {
                let affected = stmt.execute(params![id]).map_err(db_error)?;
                deleted = deleted.saturating_add(u64::try_from(affected).unwrap_or(0));
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(deleted)
    }

    /// Lists distinct non-empty source languages present in the saved wordbook, sorted alphabetically.
    pub fn list_wordbook_languages(&self) -> Result<Vec<String>, GlissError> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare("SELECT DISTINCT source_lang FROM saved_words ORDER BY source_lang ASC")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_error)?;
        let mut langs = Vec::new();
        for row in rows {
            let code = row.map_err(db_error)?;
            let trimmed = code.trim();
            if !trimmed.is_empty() {
                langs.push(trimmed.to_owned());
            }
        }
        Ok(langs)
    }

    /// Updates personal `notes` and comma-separated `tags` for saved word `id`.
    pub fn update_word_notes(
        &self,
        id: i64,
        notes: &str,
        tags: &str,
    ) -> Result<WordEntry, GlissError> {
        if id <= 0 {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Word id {id} is not valid."),
            ));
        }

        let conn = self.lock_conn();
        let (today, yesterday, _) = query_local_clock(&conn)?;
        let clean_notes = notes.trim();
        let clean_tags = tags.trim();

        conn.query_row(
            r#"
            UPDATE saved_words
            SET notes = ?2,
                tags = ?3
            WHERE id = ?1
            RETURNING id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags
            "#,
            params![id, clean_notes, clean_tags],
            |row| map_word_row(row, &today, &yesterday),
        )
        .map_err(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => {
                GlissError::new(ErrorCode::NotFound, format!("Word id {id} was not found."))
            }
            other => db_error(other),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::ipc::DateBucket;

    use super::super::db::is_word_term;
    use super::*;

    struct SeedRow<'a> {
        term: &'a str,
        meaning: &'a str,
        phonetic: Option<&'a str>,
        pos: Option<&'a str>,
        saved_date: &'a str,
        saved_at_epoch: i64,
    }

    fn seed_entry(db: &WordbookDb, row: SeedRow<'_>, today: &str, yesterday: &str) -> WordEntry {
        let conn = db.lock_conn();
        WordbookDb::save_word_on_conn(
            &conn,
            row.term,
            row.meaning,
            row.phonetic,
            row.pos,
            "en",
            "id",
            None,
            row.saved_date,
            LocalClock {
                today,
                yesterday,
                epoch: row.saved_at_epoch,
            },
        )
        .expect("seed entry")
    }

    #[test]
    fn save_word_rejects_empty_and_whitespace_inputs() {
        let db = WordbookDb::open_in_memory().expect("open");

        for (term, meaning) in [
            ("", "arti"),
            ("   \t\n ", "arti"),
            ("term", ""),
            ("term", "   "),
        ] {
            let err = db
                .save_word(term, meaning, None, None)
                .expect_err("empty input must fail");
            assert_eq!(err.code, ErrorCode::EmptyInput);
        }
    }

    #[test]
    fn save_word_truncates_multibyte_utf8_safely_at_240_chars() {
        let db = WordbookDb::open_in_memory().expect("open");

        // Mix 2-byte, 3-byte, and 4-byte UTF-8 characters beyond 240 scalar values.
        let long_term = format!("  {}  ", "é日\u{10400}".repeat(90));
        let saved = db
            .save_word(
                &long_term,
                "  Arti panjang  ",
                Some(" /test/ "),
                Some(" noun "),
            )
            .expect("save");

        assert_eq!(saved.term.chars().count(), MAX_TERM_CHARS);
        assert_eq!(saved.meaning, "Arti panjang");
        assert_eq!(saved.phonetic, "/test/");
        assert_eq!(saved.pos, "noun");

        // Exactly 240 chars must stay intact.
        let exact = "a".repeat(MAX_TERM_CHARS);
        let saved_exact = db
            .save_word(&exact, "exact meaning", None, None)
            .expect("save");
        assert_eq!(saved_exact.term, exact);
    }

    #[test]
    fn save_word_upserts_case_insensitively_and_lifts_to_today() {
        let db = WordbookDb::open_in_memory().expect("open");

        let original = seed_entry(
            &db,
            SeedRow {
                term: "idempotent",
                meaning: "Makna lama",
                phonetic: Some("/ˌaɪ.dɛmˈpoʊ.tənt/"),
                pos: Some("adjective"),
                saved_date: "2026-11-10",
                saved_at_epoch: 1_700_000_000,
            },
            "2026-11-27",
            "2026-11-26",
        );
        assert_eq!(original.group, DateBucket::Earlier);
        assert_eq!(original.date_label, "Nov 10");

        // Re-save with different casing and empty optional fields: must preserve existing metadata
        // while updating term casing, meaning, and lifting date into Today.
        let updated = db
            .save_word("Idempotent", "Operasi berulang yang aman", None, Some("  "))
            .expect("upsert");

        assert_eq!(updated.id, original.id);
        assert_eq!(updated.term, "Idempotent");
        assert_eq!(updated.meaning, "Operasi berulang yang aman");
        assert_eq!(updated.phonetic, "/ˌaɪ.dɛmˈpoʊ.tənt/");
        assert_eq!(updated.pos, "adjective");
        assert_eq!(updated.group, DateBucket::Today);
        assert_eq!(updated.date_label, "Today");

        let all = db
            .query_wordbook("", WordbookFilter::All)
            .expect("query all");
        assert_eq!(all.total_count, 1);
        assert_eq!(all.items.len(), 1);

        let today_only = db
            .query_wordbook("", WordbookFilter::Today)
            .expect("query today");
        assert_eq!(today_only.total_count, 1);
        assert_eq!(today_only.items[0].id, original.id);

        // Non-empty phonetic and pos overwrite existing values.
        let refreshed = db
            .save_word("IDEMPOTENT", "Arti baru", Some("/new/"), Some("adj."))
            .expect("second upsert");
        assert_eq!(refreshed.id, original.id);
        assert_eq!(refreshed.phonetic, "/new/");
        assert_eq!(refreshed.pos, "adj.");
    }

    #[test]
    fn query_wordbook_orders_chronologically_and_applies_date_buckets_and_today_filter() {
        let db = WordbookDb::open_in_memory().expect("open");
        let today = "2026-11-27";
        let yesterday = "2026-11-26";

        for (term, meaning, saved_date, epoch) in [
            ("alpha", "pertama", "2026-01-05", 100),
            ("beta", "kedua", "2026-11-19", 200),
            ("gamma", "ketiga", yesterday, 300),
            ("delta", "keempat", today, 400),
            ("epsilon", "kelima", today, 500),
        ] {
            seed_entry(
                &db,
                SeedRow {
                    term,
                    meaning,
                    phonetic: None,
                    pos: None,
                    saved_date,
                    saved_at_epoch: epoch,
                },
                today,
                yesterday,
            );
        }

        let conn = db.lock_conn();
        let all = WordbookDb::query_wordbook_on_conn(
            &conn,
            "",
            WordbookFilter::All,
            today,
            yesterday,
            WORDBOOK_QUERY_LIMIT,
            0,
        )
        .expect("query all");

        assert_eq!(all.total_count, 5);
        assert!(!all.has_more);
        let summary: Vec<(&str, DateBucket, &str)> = all
            .items
            .iter()
            .map(|e| (e.term.as_str(), e.group, e.date_label.as_str()))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("epsilon", DateBucket::Today, "Today"),
                ("delta", DateBucket::Today, "Today"),
                ("gamma", DateBucket::Yesterday, "Yesterday"),
                ("beta", DateBucket::Earlier, "Nov 19"),
                ("alpha", DateBucket::Earlier, "Jan 5"),
            ]
        );

        let today_payload = WordbookDb::query_wordbook_on_conn(
            &conn,
            "",
            WordbookFilter::Today,
            today,
            yesterday,
            WORDBOOK_QUERY_LIMIT,
            0,
        )
        .expect("query today");
        assert_eq!(today_payload.total_count, 2);
        assert!(!today_payload.has_more);
        let today_terms: Vec<&str> = today_payload
            .items
            .iter()
            .map(|e| e.term.as_str())
            .collect();
        assert_eq!(today_terms, vec!["epsilon", "delta"]);

        let today_filtered = WordbookDb::query_wordbook_on_conn(
            &conn,
            "del",
            WordbookFilter::Today,
            today,
            yesterday,
            WORDBOOK_QUERY_LIMIT,
            0,
        )
        .expect("query today filtered");
        assert_eq!(today_filtered.total_count, 1);
        assert!(!today_filtered.has_more);
        assert_eq!(today_filtered.items[0].term, "delta");
    }

    #[test]
    fn query_wordbook_escapes_like_wildcards_and_searches_term_and_meaning() {
        let db = WordbookDb::open_in_memory().expect("open");

        db.save_word("100% uptime", "Waktu aktif penuh", None, None)
            .expect("save percent");
        db.save_word("retry_handler", "Penangan coba ulang", None, None)
            .expect("save underscore");
        db.save_word(r"path\segment", "Bagian jalur berkas", None, None)
            .expect("save backslash");
        db.save_word("caveat", "Catatan peringatan penting", None, None)
            .expect("save caveat");

        let pct = db
            .query_wordbook("100%", WordbookFilter::All)
            .expect("search 100%");
        assert_eq!(pct.total_count, 1);
        assert_eq!(pct.items[0].term, "100% uptime");

        let bare_pct = db
            .query_wordbook("%", WordbookFilter::All)
            .expect("search %");
        assert_eq!(bare_pct.total_count, 1);
        assert_eq!(bare_pct.items[0].term, "100% uptime");

        let underscore = db
            .query_wordbook("_handler", WordbookFilter::All)
            .expect("search _handler");
        assert_eq!(underscore.total_count, 1);
        assert_eq!(underscore.items[0].term, "retry_handler");

        let bare_underscore = db
            .query_wordbook("_", WordbookFilter::All)
            .expect("search _");
        assert_eq!(bare_underscore.total_count, 1);
        assert_eq!(bare_underscore.items[0].term, "retry_handler");

        let backslash = db
            .query_wordbook(r"\", WordbookFilter::All)
            .expect("search backslash");
        assert_eq!(backslash.total_count, 1);
        assert_eq!(backslash.items[0].term, r"path\segment");

        let by_meaning = db
            .query_wordbook("PERINGATAN", WordbookFilter::All)
            .expect("search meaning");
        assert_eq!(by_meaning.total_count, 1);
        assert_eq!(by_meaning.items[0].term, "caveat");

        let by_term_upper = db
            .query_wordbook("CAVEAT", WordbookFilter::All)
            .expect("search term upper");
        assert_eq!(by_term_upper.total_count, 1);
        assert_eq!(by_term_upper.items[0].term, "caveat");
    }

    #[test]
    fn query_wordbook_enforces_300_item_cap_with_accurate_total_count() {
        let db = WordbookDb::open_in_memory().expect("open");
        let today = "2026-11-27";
        let yesterday = "2026-11-26";

        for i in 1..=305 {
            let term = format!("word-{i:03}");
            let meaning = format!("meaning-{i:03}");
            seed_entry(
                &db,
                SeedRow {
                    term: &term,
                    meaning: &meaning,
                    phonetic: None,
                    pos: None,
                    saved_date: today,
                    saved_at_epoch: 1_700_000_000 + i,
                },
                today,
                yesterday,
            );
        }

        let conn = db.lock_conn();
        let payload = WordbookDb::query_wordbook_on_conn(
            &conn,
            "",
            WordbookFilter::All,
            today,
            yesterday,
            WORDBOOK_QUERY_LIMIT,
            0,
        )
        .expect("query");
        assert_eq!(payload.items.len(), WORDBOOK_QUERY_LIMIT);
        assert_eq!(payload.total_count, 305);
        assert!(payload.has_more);
        assert_eq!(payload.items[0].term, "word-305");
        assert_eq!(payload.items[WORDBOOK_QUERY_LIMIT - 1].term, "word-006");
    }

    #[test]
    fn query_wordbook_page_supports_offset_infinite_scroll_beyond_300_rows() {
        let db = WordbookDb::open_in_memory().expect("open");
        let today = "2026-11-27";
        let yesterday = "2026-11-26";

        for i in 1..=320 {
            let term = format!("word-{i:03}");
            let meaning = format!("meaning-{i:03}");
            seed_entry(
                &db,
                SeedRow {
                    term: &term,
                    meaning: &meaning,
                    phonetic: None,
                    pos: None,
                    saved_date: if i % 2 == 0 { today } else { yesterday },
                    saved_at_epoch: 1_700_000_000 + i,
                },
                today,
                yesterday,
            );
        }

        {
            let conn = db.lock_conn();
            let mut collected_terms = Vec::new();
            let mut offset = 0usize;

            loop {
                let page = WordbookDb::query_wordbook_on_conn(
                    &conn,
                    "",
                    WordbookFilter::All,
                    today,
                    yesterday,
                    DEFAULT_WORDBOOK_PAGE_SIZE,
                    offset,
                )
                .expect("query page");

                assert_eq!(page.total_count, 320);
                if offset < 300 {
                    assert_eq!(page.items.len(), DEFAULT_WORDBOOK_PAGE_SIZE);
                    assert!(page.has_more);
                } else {
                    assert_eq!(offset, 300);
                    assert_eq!(page.items.len(), 20);
                    assert!(!page.has_more);
                }

                for item in page.items {
                    collected_terms.push(item.term);
                }
                if !page.has_more {
                    break;
                }
                offset += DEFAULT_WORDBOOK_PAGE_SIZE;
            }

            assert_eq!(collected_terms.len(), 320);
            assert_eq!(
                collected_terms.first().map(String::as_str),
                Some("word-320")
            );
            assert_eq!(
                collected_terms.get(300).map(String::as_str),
                Some("word-020")
            );
            assert_eq!(collected_terms.last().map(String::as_str), Some("word-001"));

            let past_end = WordbookDb::query_wordbook_on_conn(
                &conn,
                "",
                WordbookFilter::All,
                today,
                yesterday,
                DEFAULT_WORDBOOK_PAGE_SIZE,
                325,
            )
            .expect("query past end");
            assert!(past_end.items.is_empty());
            assert_eq!(past_end.total_count, 320);
            assert!(!past_end.has_more);
        }

        // Limit clamps safely to 1..=WORDBOOK_QUERY_LIMIT.
        let min_clamped = db
            .query_wordbook_page("", WordbookFilter::All, 0, 0)
            .expect("min clamped");
        assert_eq!(min_clamped.items.len(), 1);
        assert!(min_clamped.has_more);

        let max_clamped = db
            .query_wordbook_page("", WordbookFilter::All, 999, 0)
            .expect("max clamped");
        assert_eq!(max_clamped.items.len(), WORDBOOK_QUERY_LIMIT);
        assert!(max_clamped.has_more);
    }

    #[test]
    fn delete_word_validates_id_and_updates_total_count() {
        let db = WordbookDb::open_in_memory().expect("open");

        assert_eq!(
            db.delete_word(0).expect_err("id 0 invalid").code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.delete_word(-42).expect_err("negative id invalid").code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.delete_word(999).expect_err("missing id").code,
            ErrorCode::NotFound
        );

        let first = db.save_word("first", "pertama", None, None).expect("first");
        let second = db.save_word("second", "kedua", None, None).expect("second");

        db.delete_word(first.id).expect("delete first");
        assert_eq!(
            db.delete_word(first.id).expect_err("already deleted").code,
            ErrorCode::NotFound
        );

        let payload = db.query_wordbook("", WordbookFilter::All).expect("query");
        assert_eq!(payload.total_count, 1);
        assert_eq!(payload.items[0].id, second.id);
    }

    #[test]
    fn delete_words_rejects_empty_or_invalid_ids_without_modifying_rows() {
        let db = WordbookDb::open_in_memory().expect("open");
        let first = db.save_word("first", "pertama", None, None).expect("first");

        assert_eq!(
            db.delete_words(&[]).expect_err("empty list rejected").code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.delete_words(&[first.id, 0])
                .expect_err("zero id rejected")
                .code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.delete_words(&[first.id, -5])
                .expect_err("negative id rejected")
                .code,
            ErrorCode::InvalidInput
        );

        let payload = db.query_wordbook("", WordbookFilter::All).expect("query");
        assert_eq!(payload.total_count, 1);
        assert_eq!(payload.items[0].id, first.id);
    }

    #[test]
    fn delete_words_rejects_batches_exceeding_max_bulk_delete_ids() {
        let db = WordbookDb::open_in_memory().expect("open");
        let saved = db.save_word("keep", "simpan", None, None).expect("save");

        let too_many = vec![saved.id; MAX_BULK_DELETE_IDS + 1];
        let err = db
            .delete_words(&too_many)
            .expect_err("batch over limit must fail");
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(
            db.query_wordbook("", WordbookFilter::All)
                .expect("query")
                .total_count,
            1
        );

        let exact_limit: Vec<i64> = (1..=MAX_BULK_DELETE_IDS as i64).collect();
        let deleted = db
            .delete_words(&exact_limit)
            .expect("exact max batch succeeds");
        assert_eq!(deleted, 1);
    }

    #[test]
    fn delete_words_deletes_selected_rows_and_returns_exact_count() {
        let db = WordbookDb::open_in_memory().expect("open");
        let a = db.save_word("alpha", "satu", None, None).expect("a");
        let b = db.save_word("beta", "dua", None, None).expect("b");
        let c = db.save_word("gamma", "tiga", None, None).expect("c");

        // Duplicate id and missing id should not inflate deleted count.
        let deleted = db
            .delete_words(&[a.id, c.id, c.id, 9999])
            .expect("bulk delete");
        assert_eq!(deleted, 2);

        let payload = db.query_wordbook("", WordbookFilter::All).expect("query");
        assert_eq!(payload.total_count, 1);
        assert_eq!(payload.items[0].id, b.id);
    }

    #[test]
    fn delete_words_is_transactionally_atomic_on_mid_batch_failure() {
        let db = WordbookDb::open_in_memory().expect("open");
        let first = db.save_word("keep_me", "tetap", None, None).expect("first");
        let guarded = db
            .save_word("abort_trigger", "batal", None, None)
            .expect("guarded");

        {
            let conn = db.lock_conn();
            conn.execute_batch(
                r#"
                CREATE TRIGGER abort_guarded_delete
                BEFORE DELETE ON saved_words
                WHEN OLD.term = 'abort_trigger'
                BEGIN
                    SELECT RAISE(ABORT, 'simulated mid-batch failure');
                END;
                "#,
            )
            .expect("create trigger");
        }

        let err = db
            .delete_words(&[first.id, guarded.id])
            .expect_err("second delete must abort transaction");
        assert_eq!(err.code, ErrorCode::Database);
        assert_eq!(err.message, "Wordbook database operation failed.");
        assert!(!err.message.contains("simulated mid-batch failure"));

        // First row deletion must be rolled back so both rows remain intact.
        let payload = db.query_wordbook("", WordbookFilter::All).expect("query");
        assert_eq!(payload.total_count, 2);
    }

    #[test]
    fn empty_wordbook_returns_empty_payload() {
        let db = WordbookDb::open_in_memory().expect("open");

        let all = db.query_wordbook("", WordbookFilter::All).expect("all");
        assert!(all.items.is_empty());
        assert_eq!(all.total_count, 0);

        let today = db
            .query_wordbook("anything", WordbookFilter::Today)
            .expect("today");
        assert!(today.items.is_empty());
        assert_eq!(today.total_count, 0);
    }

    #[test]
    fn classifies_words_vs_sentences_and_filters_sql_queries() {
        assert!(is_word_term("serendipity"));
        assert!(is_word_term("look up"));
        assert!(is_word_term("out of context"));
        assert!(is_word_term("開発"));
        assert!(!is_word_term("If this is your first time."));
        assert!(!is_word_term(
            "Use rusqlite::Connection in WAL mode before merging."
        ));
        assert!(!is_word_term("This has more than three words"));
        assert!(!is_word_term("Hello."));

        let db = WordbookDb::open_in_memory().expect("in-memory db");
        db.save_word("caveat", "peringatan", None, Some("noun"))
            .expect("save word 1");
        db.save_word("give up", "menyerah", None, Some("verb"))
            .expect("save phrase");
        db.save_word(
            "If this is your first time reading the guide.",
            "Jika ini pertama kali Anda membaca panduan.",
            None,
            None,
        )
        .expect("save sentence");

        assert!(db.has_word_entry("CAVEAT", "en", "id"));
        assert!(!db.has_word_entry("missing", "en", "id"));

        let words_only = db
            .query_wordbook_with_kind(
                "",
                WordbookFilter::All,
                25,
                0,
                None,
                MasteryFilter::All,
                EntryKindFilter::Words,
            )
            .expect("words only");
        assert_eq!(words_only.total_count, 2);
        assert!(words_only.items.iter().all(|w| is_word_term(&w.term)));

        let sentences_only = db
            .query_wordbook_with_kind(
                "",
                WordbookFilter::All,
                25,
                0,
                None,
                MasteryFilter::All,
                EntryKindFilter::Sentences,
            )
            .expect("sentences only");
        assert_eq!(sentences_only.total_count, 1);
        assert_eq!(
            sentences_only.items[0].term,
            "If this is your first time reading the guide."
        );
    }
}
