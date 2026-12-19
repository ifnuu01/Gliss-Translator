//! SQLite wordbook storage, upsert logic, search filtering, and local date bucketing.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{functions::FunctionFlags, params, params_from_iter, types::Value, Connection, Row};
use serde::{Deserialize, Serialize};

use crate::config::CONFIG_DIR_NAME;
use crate::ipc::{
    DateBucket, DueReviewPayload, EntryKindFilter, ErrorCode, GlissError, ImportWordbookResult,
    MasteryFilter, ReviewRating, StudyPulse, WordEntry, WordbookFilter, WordbookPayload,
};

pub const MAX_IMPORT_JSON_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_IMPORT_ITEMS: usize = 5_000;

pub const WORDBOOK_FILE_NAME: &str = "wordbook.db";
pub const MAX_TERM_CHARS: usize = 240;
pub const DEFAULT_WORDBOOK_PAGE_SIZE: usize = 25;
pub const WORDBOOK_QUERY_LIMIT: usize = 300;
pub const SRS_INTERVALS_DAYS: [i64; 6] = [1, 3, 7, 14, 30, 60];

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS saved_words (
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
    notes               TEXT NOT NULL DEFAULT '',
    tags                TEXT NOT NULL DEFAULT '',
    UNIQUE(term_lower, source_lang, target_lang)
);

CREATE INDEX IF NOT EXISTS idx_saved_words_date        ON saved_words(saved_date, saved_at_epoch DESC);
CREATE INDEX IF NOT EXISTS idx_saved_words_epoch       ON saved_words(saved_at_epoch DESC);
"#;

const FILE_PRAGMAS_SQL: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
"#;

const MEMORY_PRAGMAS_SQL: &str = r#"
PRAGMA foreign_keys = ON;
"#;

const MONTH_ABBRS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Returns `true` when `term` looks like a single vocabulary word or short 1-3 word phrase
/// rather than a multi-word sentence.
pub fn is_word_term(term: &str) -> bool {
    let t = term.trim();
    if t.is_empty()
        || t.contains('\n')
        || t.ends_with(['.', '!', '?', '。', '！', '？'])
        || t.chars().count() > 40
    {
        return false;
    }
    let word_count = t.split_whitespace().count();
    if word_count == 0 || word_count > 3 {
        return false;
    }
    if word_count == 1
        && t.chars().any(|c| {
            ('\u{3040}'..='\u{30FF}').contains(&c)
                || ('\u{4E00}'..='\u{9FFF}').contains(&c)
                || ('\u{AC00}'..='\u{D7AF}').contains(&c)
        })
    {
        return t.chars().count() <= 12;
    }
    true
}

fn register_wordbook_functions(conn: &Connection) -> Result<(), GlissError> {
    conn.create_scalar_function(
        "gliss_is_word",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let text = ctx.get_raw(0).as_str().unwrap_or("");
            Ok(i64::from(is_word_term(text)))
        },
    )
    .map_err(db_error)
}

/// Resolves `%APPDATA%\Gliss\wordbook.db`.
pub fn default_db_path() -> Result<PathBuf, GlissError> {
    let app_data = std::env::var_os("APPDATA").ok_or_else(|| {
        GlissError::new(
            ErrorCode::Database,
            "APPDATA is not set, so the Gliss wordbook folder cannot be located.",
        )
    })?;
    Ok(PathBuf::from(app_data)
        .join(CONFIG_DIR_NAME)
        .join(WORDBOOK_FILE_NAME))
}

/// Trims surrounding whitespace and truncates `term` safely along UTF-8 character boundaries to at
/// most `max_chars` scalar values.
pub fn truncate_term(term: &str, max_chars: usize) -> &str {
    let trimmed = term.trim();
    match trimmed.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => trimmed[..byte_idx].trim_end(),
        None => trimmed,
    }
}

/// Builds a SQL `LIKE` substring pattern (`%...%`) with literal `\`, `%`, and `_` escaped for
/// `ESCAPE '\'`.
pub fn escape_like_pattern(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len() + 2);
    escaped.push('%');
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    escaped.push('%');
    escaped
}

/// Maps a local ISO date (`YYYY-MM-DD`) into its UI bucket and English label.
pub fn format_date_bucket(saved_date: &str, today: &str, yesterday: &str) -> (DateBucket, String) {
    if saved_date == today {
        return (DateBucket::Today, "Today".to_owned());
    }
    if saved_date == yesterday {
        return (DateBucket::Yesterday, "Yesterday".to_owned());
    }
    (DateBucket::Earlier, format_earlier_date_label(saved_date))
}

fn format_earlier_date_label(saved_date: &str) -> String {
    let mut parts = saved_date.split('-');
    let (Some(_year), Some(month_str), Some(day_str), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return fallback_date_label(saved_date);
    };

    let Ok(month) = month_str.parse::<usize>() else {
        return fallback_date_label(saved_date);
    };
    let Ok(day) = day_str.parse::<u32>() else {
        return fallback_date_label(saved_date);
    };

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return fallback_date_label(saved_date);
    }

    format!("{} {day}", MONTH_ABBRS[month - 1])
}

fn fallback_date_label(saved_date: &str) -> String {
    if saved_date.is_empty() {
        "Earlier".to_owned()
    } else {
        saved_date.to_owned()
    }
}

#[derive(Debug, Clone, Copy)]
struct LocalClock<'a> {
    today: &'a str,
    yesterday: &'a str,
    epoch: i64,
}

fn db_error(err: rusqlite::Error) -> GlissError {
    GlissError::new(
        ErrorCode::Database,
        format!("Wordbook database error: {err}"),
    )
}

fn query_local_clock(conn: &Connection) -> Result<(String, String, i64), GlissError> {
    conn.query_row(
        "SELECT date('now', 'localtime'), date('now', 'localtime', '-1 day'), CAST(strftime('%s', 'now') AS INTEGER)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .map_err(db_error)
}

fn map_word_row(row: &Row<'_>, today: &str, yesterday: &str) -> rusqlite::Result<WordEntry> {
    let saved_date: String = row.get(5)?;
    let (group, date_label) = format_date_bucket(&saved_date, today, yesterday);
    Ok(WordEntry {
        id: row.get(0)?,
        term: row.get(1)?,
        phonetic: row.get(2)?,
        pos: row.get(3)?,
        meaning: row.get(4)?,
        group,
        date_label,
        source_lang: row.get(6)?,
        target_lang: row.get(7)?,
        review_count: row.get(8)?,
        ease_level: row.get(9)?,
        next_review_date: row.get(10)?,
        last_reviewed_epoch: row.get(11)?,
        example_sentence: row.get(12)?,
        notes: row.get(13)?,
        tags: row.get(14)?,
    })
}

/// Computes `(next_ease_level, interval_days)` cleanly using SM-2 Lite rules.
pub fn compute_next_srs_state(current_ease: u8, rating: ReviewRating) -> (u8, i64) {
    let clamped = current_ease.min(5);
    match rating {
        ReviewRating::Again => (0, 0),
        ReviewRating::Good => {
            let next_ease = clamped.saturating_add(1).min(5);
            let days = if clamped >= 5 {
                60
            } else {
                SRS_INTERVALS_DAYS[clamped as usize]
            };
            (next_ease, days)
        }
        ReviewRating::Easy => {
            let next_ease = clamped.saturating_add(2).min(5);
            let days = SRS_INTERVALS_DAYS[next_ease as usize];
            (next_ease, days)
        }
    }
}

fn read_table_columns(conn: &Connection) -> Result<Vec<String>, GlissError> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(saved_words)")
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_error)?;
    let mut cols = Vec::new();
    for col in rows {
        cols.push(col.map_err(db_error)?);
    }
    Ok(cols)
}

fn migrate_saved_words_if_needed(conn: &mut Connection) -> Result<(), GlissError> {
    let mut cols = read_table_columns(conn)?;

    if !cols.iter().any(|c| c == "source_lang") {
        let tx = conn.transaction().map_err(db_error)?;
        tx.execute_batch(
            r#"
            CREATE TABLE saved_words_v2 (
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
                notes               TEXT NOT NULL DEFAULT '',
                tags                TEXT NOT NULL DEFAULT '',
                UNIQUE(term_lower, source_lang, target_lang)
            );
            INSERT INTO saved_words_v2 (
                id, term, term_lower, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch, source_lang, target_lang
            )
            SELECT id, term, term_lower, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch, 'en', 'id'
            FROM saved_words;
            DROP TABLE saved_words;
            ALTER TABLE saved_words_v2 RENAME TO saved_words;
            CREATE INDEX IF NOT EXISTS idx_saved_words_date  ON saved_words(saved_date, saved_at_epoch DESC);
            CREATE INDEX IF NOT EXISTS idx_saved_words_epoch ON saved_words(saved_at_epoch DESC);
            "#,
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        cols = read_table_columns(conn)?;
    }

    for (col_name, ddl) in [
        (
            "review_count",
            "ALTER TABLE saved_words ADD COLUMN review_count INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "ease_level",
            "ALTER TABLE saved_words ADD COLUMN ease_level INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "next_review_date",
            "ALTER TABLE saved_words ADD COLUMN next_review_date TEXT NOT NULL DEFAULT ''",
        ),
        (
            "last_reviewed_epoch",
            "ALTER TABLE saved_words ADD COLUMN last_reviewed_epoch INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "example_sentence",
            "ALTER TABLE saved_words ADD COLUMN example_sentence TEXT NOT NULL DEFAULT ''",
        ),
        (
            "notes",
            "ALTER TABLE saved_words ADD COLUMN notes TEXT NOT NULL DEFAULT ''",
        ),
        (
            "tags",
            "ALTER TABLE saved_words ADD COLUMN tags TEXT NOT NULL DEFAULT ''",
        ),
    ] {
        if !cols.iter().any(|c| c == col_name) {
            conn.execute(ddl, []).map_err(db_error)?;
        }
    }

    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_saved_words_next_review ON saved_words(next_review_date, ease_level, saved_at_epoch DESC);",
    )
    .map_err(db_error)?;

    Ok(())
}

fn normalize_word_lang(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        fallback.to_owned()
    } else {
        crate::config::normalize_language_code(trimmed, false).unwrap_or_else(|| trimmed.to_owned())
    }
}

/// Thread-safe handle to the local Gliss SQLite wordbook.
pub struct WordbookDb {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
}

impl WordbookDb {
    /// Opens `%APPDATA%\Gliss\wordbook.db`, creating the folder and schema if missing and
    /// migrating legacy `%APPDATA%\Glossa\wordbook.db` entries once if the new file does not exist.
    pub fn from_env() -> Result<Self, GlissError> {
        let path = default_db_path()?;
        let needs_legacy_migration = !path.exists();
        let db = Self::open(&path)?;
        if needs_legacy_migration {
            if let Some(app_data) = std::env::var_os("APPDATA") {
                let legacy_path = PathBuf::from(app_data)
                    .join("Glossa")
                    .join(WORDBOOK_FILE_NAME);
                if legacy_path.is_file() {
                    let _ = db.import_from_legacy_db(&legacy_path);
                }
            }
        }
        Ok(db)
    }

    fn import_from_legacy_db(&self, legacy_path: &Path) -> Result<(), GlissError> {
        let legacy = Self::open(legacy_path)?;
        let legacy_conn = legacy.lock_conn();
        let mut stmt = legacy_conn
            .prepare(
                "SELECT term, term_lower, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags FROM saved_words",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, u32>(9)?,
                    row.get::<_, u8>(10)?,
                    row.get::<_, String>(11)?,
                    row.get::<_, i64>(12)?,
                    row.get::<_, String>(13)?,
                    row.get::<_, String>(14)?,
                    row.get::<_, String>(15)?,
                ))
            })
            .map_err(db_error)?;

        let mut target_conn = self.lock_conn();
        let tx = target_conn.transaction().map_err(db_error)?;
        {
            let mut ins = tx
                .prepare(
                    r#"
                    INSERT OR IGNORE INTO saved_words (
                        term, term_lower, phonetic, part_of_speech, meaning,
                        saved_date, saved_at_epoch, source_lang, target_lang,
                        review_count, ease_level, next_review_date, last_reviewed_epoch,
                        example_sentence, notes, tags
                    )
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                    "#,
                )
                .map_err(db_error)?;
            for row in rows {
                let r = row.map_err(db_error)?;
                let _ = ins.execute(params![
                    r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8, r.9, r.10, r.11, r.12, r.13, r.14,
                    r.15
                ]);
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// Opens a file-backed SQLite wordbook at `path` with WAL mode enabled.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, GlissError> {
        let path = path.as_ref().to_path_buf();
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|err| {
                    GlissError::new(
                        ErrorCode::Database,
                        format!(
                            "Failed to create wordbook directory {}: {err}",
                            dir.display()
                        ),
                    )
                })?;
            }
        }

        let mut conn = Connection::open(&path).map_err(db_error)?;
        conn.execute_batch(FILE_PRAGMAS_SQL).map_err(db_error)?;
        conn.execute_batch(SCHEMA_SQL).map_err(db_error)?;
        migrate_saved_words_if_needed(&mut conn)?;
        register_wordbook_functions(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: Some(path),
        })
    }

    /// Opens an isolated in-memory SQLite wordbook for unit tests.
    pub fn open_in_memory() -> Result<Self, GlissError> {
        let mut conn = Connection::open_in_memory().map_err(db_error)?;
        conn.execute_batch(MEMORY_PRAGMAS_SQL).map_err(db_error)?;
        conn.execute_batch(SCHEMA_SQL).map_err(db_error)?;
        migrate_saved_words_if_needed(&mut conn)?;
        register_wordbook_functions(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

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
    #[allow(clippy::too_many_arguments)]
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

    #[allow(clippy::too_many_arguments)]
    fn save_word_on_conn(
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
                term,
                term_lower,
                phonetic,
                part_of_speech,
                meaning,
                saved_date,
                saved_at_epoch,
                source_lang,
                target_lang,
                example_sentence
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(term_lower, source_lang, target_lang) DO UPDATE SET
                term = excluded.term,
                meaning = excluded.meaning,
                phonetic = CASE
                    WHEN excluded.phonetic <> '' THEN excluded.phonetic
                    ELSE saved_words.phonetic
                END,
                part_of_speech = CASE
                    WHEN excluded.part_of_speech <> '' THEN excluded.part_of_speech
                    ELSE saved_words.part_of_speech
                END,
                example_sentence = CASE
                    WHEN excluded.example_sentence <> '' THEN excluded.example_sentence
                    ELSE saved_words.example_sentence
                END,
                saved_date = excluded.saved_date,
                saved_at_epoch = excluded.saved_at_epoch
            RETURNING id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags
            "#,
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
    #[allow(clippy::too_many_arguments)]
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

    #[allow(clippy::too_many_arguments)]
    fn query_wordbook_on_conn(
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

    #[allow(clippy::too_many_arguments)]
    fn query_wordbook_filtered_on_conn(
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
        let clamped_limit = limit.clamp(1, WORDBOOK_QUERY_LIMIT) as i64;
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
    /// Rejects empty lists or any non-positive id with [`ErrorCode::InvalidInput`] before opening
    /// a transaction, and returns the exact number of deleted rows.
    pub fn delete_words(&self, ids: &[i64]) -> Result<u64, GlissError> {
        if ids.is_empty() {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                "At least one word id is required for bulk deletion.",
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
                deleted = deleted.saturating_add(affected as u64);
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(deleted)
    }

    /// Returns cards due for spaced-repetition review (`next_review_date = '' OR <= today`),
    /// prioritizing never-reviewed cards first, then earliest due date and lowest ease level.
    pub fn get_due_review_cards(&self, limit: usize) -> Result<DueReviewPayload, GlissError> {
        let conn = self.lock_conn();
        let (today, yesterday, _) = query_local_clock(&conn)?;
        let clamped_limit = limit.clamp(1, WORDBOOK_QUERY_LIMIT) as i64;

        let due_count_i64: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM saved_words WHERE next_review_date = '' OR next_review_date <= ?1",
                params![&today],
                |row| row.get(0),
            )
            .map_err(db_error)?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags
                FROM saved_words
                WHERE next_review_date = '' OR next_review_date <= ?1
                ORDER BY
                    CASE WHEN next_review_date = '' THEN 0 ELSE 1 END ASC,
                    next_review_date ASC,
                    ease_level ASC,
                    saved_at_epoch DESC,
                    id DESC
                LIMIT ?2
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(params![&today, clamped_limit], |row| {
                map_word_row(row, &today, &yesterday)
            })
            .map_err(db_error)?;
        let items = collect_rows(rows)?;

        Ok(DueReviewPayload {
            items,
            due_count: u64::try_from(due_count_i64).unwrap_or(0),
        })
    }

    /// Updates SM-2 Lite spacing interval and ease level for card `id` after a review rating.
    pub fn submit_word_review(
        &self,
        id: i64,
        rating: ReviewRating,
    ) -> Result<WordEntry, GlissError> {
        if id <= 0 {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Word id {id} is not valid."),
            ));
        }

        let conn = self.lock_conn();
        let (today, yesterday, epoch) = query_local_clock(&conn)?;

        let current_ease: u8 = conn
            .query_row(
                "SELECT ease_level FROM saved_words WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .map_err(|err| match err {
                rusqlite::Error::QueryReturnedNoRows => {
                    GlissError::new(ErrorCode::NotFound, format!("Word id {id} was not found."))
                }
                other => db_error(other),
            })?;

        let (next_ease, interval_days) = compute_next_srs_state(current_ease, rating);
        let next_review_date: String = if interval_days <= 0 {
            today.clone()
        } else {
            let modifier = format!("+{interval_days} days");
            conn.query_row("SELECT date(?1, ?2)", params![&today, modifier], |row| {
                row.get(0)
            })
            .map_err(db_error)?
        };

        conn.query_row(
            r#"
            UPDATE saved_words
            SET review_count = review_count + 1,
                ease_level = ?2,
                next_review_date = ?3,
                last_reviewed_epoch = ?4
            WHERE id = ?1
            RETURNING id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags
            "#,
            params![id, next_ease, next_review_date, epoch],
            |row| map_word_row(row, &today, &yesterday),
        )
        .map_err(db_error)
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
            rusqlite::Error::QueryReturnedNoRows => GlissError::new(
                ErrorCode::NotFound,
                format!("Word id {id} was not found."),
            ),
            other => db_error(other),
        })
    }

    /// Computes local study pulse metrics (`saved_today` and consecutive local-date streak).
    pub fn query_study_pulse(&self) -> Result<StudyPulse, GlissError> {
        let conn = self.lock_conn();
        let (today, _, _) = query_local_clock(&conn)?;

        let saved_today_i64: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM saved_words WHERE saved_date = ?1",
                params![&today],
                |row| row.get(0),
            )
            .map_err(db_error)?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT saved_date AS d FROM saved_words WHERE saved_date <> ''
                UNION
                SELECT date(last_reviewed_epoch, 'unixepoch', 'localtime') AS d
                FROM saved_words
                WHERE last_reviewed_epoch > 0
                ORDER BY d DESC
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_error)?;
        let mut active_dates = Vec::new();
        for row in rows {
            active_dates.push(row.map_err(db_error)?);
        }

        Ok(StudyPulse {
            saved_today: u64::try_from(saved_today_i64).unwrap_or(0),
            streak_days: compute_streak_days(&today, &active_dates),
        })
    }

    /// Exports saved words as clean 3-column Anki TSV (`Term\tMeaning\tTags`) with sanitized tabs/newlines.
    pub fn export_anki_tsv(&self) -> Result<String, GlissError> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                r#"
                SELECT term, meaning, example_sentence, notes, tags
                FROM saved_words
                ORDER BY saved_at_epoch DESC, id DESC
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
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

    /// Exports the full personal Wordbook as pretty versioned JSON.
    pub fn export_wordbook_json(&self) -> Result<String, GlissError> {
        let conn = self.lock_conn();
        let mut stmt = conn
            .prepare(
                r#"
                SELECT term, phonetic, part_of_speech, meaning, source_lang, target_lang, example_sentence, notes, tags
                FROM saved_words
                ORDER BY saved_at_epoch DESC, id DESC
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| {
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
            GlissError::new(
                ErrorCode::Internal,
                format!("Failed to serialize Wordbook JSON: {err}"),
            )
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

fn civil_day_from_iso(iso: &str) -> Option<i64> {
    let mut parts = iso.trim().split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let yoe = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * adjusted_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Computes consecutive local activity days ending at `today` or `today - 1` cleanly.
pub fn compute_streak_days(today: &str, active_dates_desc: &[String]) -> u64 {
    let Some(today_day) = civil_day_from_iso(today) else {
        return 0;
    };
    let mut unique_days = BTreeSet::new();
    for raw in active_dates_desc {
        if let Some(day) = civil_day_from_iso(raw) {
            if day <= today_day {
                unique_days.insert(day);
            }
        }
    }

    let mut desc = unique_days.into_iter().rev();
    let Some(latest) = desc.next() else {
        return 0;
    };
    if latest < today_day - 1 {
        return 0;
    }

    let mut streak: u64 = 1;
    let mut expected = latest - 1;
    for day in desc {
        if day == expected {
            streak += 1;
            expected -= 1;
        } else {
            break;
        }
    }
    streak
}

fn collect_rows(
    rows: impl Iterator<Item = rusqlite::Result<WordEntry>>,
) -> Result<Vec<WordEntry>, GlissError> {
    let mut items = Vec::new();
    for row in rows {
        items.push(row.map_err(db_error)?);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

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
    fn schema_matches_architecture_exactly() {
        let db = WordbookDb::open_in_memory().expect("open in-memory");
        let conn = db.lock_conn();

        let mut col_stmt = conn
            .prepare("PRAGMA table_info(saved_words)")
            .expect("table_info");
        let cols: Vec<String> = col_stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("query columns")
            .map(|r| r.expect("col"))
            .collect();

        assert_eq!(
            cols,
            vec![
                "id",
                "term",
                "term_lower",
                "phonetic",
                "part_of_speech",
                "meaning",
                "saved_date",
                "saved_at_epoch",
                "source_lang",
                "target_lang",
                "review_count",
                "ease_level",
                "next_review_date",
                "last_reviewed_epoch",
                "example_sentence",
                "notes",
                "tags",
            ]
        );
        assert!(!cols.iter().any(|c| c == "source_app" || c == "mastered"));

        let mut idx_stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'saved_words'",
            )
            .expect("indexes");
        let indexes: Vec<String> = idx_stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query indexes")
            .map(|r| r.expect("idx"))
            .collect();

        assert!(indexes.iter().any(|n| n == "idx_saved_words_date"));
        assert!(indexes.iter().any(|n| n == "idx_saved_words_epoch"));
        assert!(indexes.iter().any(|n| n == "idx_saved_words_next_review"));
    }

    #[test]
    fn file_backed_db_configures_wal_and_persists_across_reopen() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(CONFIG_DIR_NAME).join(WORDBOOK_FILE_NAME);

        {
            let db = WordbookDb::open(&db_path).expect("open file db");
            assert_eq!(db.path(), Some(db_path.as_path()));

            {
                let conn = db.lock_conn();
                let journal_mode: String = conn
                    .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                    .expect("journal_mode");
                let synchronous: i64 = conn
                    .query_row("PRAGMA synchronous", [], |r| r.get(0))
                    .expect("synchronous");
                let foreign_keys: i64 = conn
                    .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
                    .expect("foreign_keys");

                assert_eq!(journal_mode.to_lowercase(), "wal");
                assert_eq!(synchronous, 1); // NORMAL
                assert_eq!(foreign_keys, 1); // ON
            }

            let saved = db
                .save_word(
                    "caveat",
                    "Catatan peringatan",
                    Some("/ˈkæv.i.æt/"),
                    Some("noun"),
                )
                .expect("save");
            assert_eq!(saved.group, DateBucket::Today);
            assert_eq!(saved.date_label, "Today");
        }

        let reopened = WordbookDb::open(&db_path).expect("reopen file db");
        let payload = reopened
            .query_wordbook("", WordbookFilter::All)
            .expect("query");
        assert_eq!(payload.total_count, 1);
        assert_eq!(payload.items[0].term, "caveat");
        assert_eq!(payload.items[0].phonetic, "/ˈkæv.i.æt/");
        assert_eq!(payload.items[0].pos, "noun");
    }

    #[test]
    fn default_db_path_points_to_appdata_gliss_wordbook() {
        let Ok(path) = default_db_path() else {
            return;
        };
        assert!(path.ends_with(Path::new(CONFIG_DIR_NAME).join(WORDBOOK_FILE_NAME)));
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
    fn concurrent_saves_and_queries_are_thread_safe() {
        let db = Arc::new(WordbookDb::open_in_memory().expect("open"));
        let mut handles = Vec::new();

        for worker in 0..4 {
            let shared = Arc::clone(&db);
            handles.push(thread::spawn(move || {
                for idx in 0..15 {
                    let term = format!("term-{worker}-{idx}");
                    shared
                        .save_word(&term, "arti bersama", None, None)
                        .expect("concurrent save");
                    let _ = shared
                        .query_wordbook("term-", WordbookFilter::All)
                        .expect("concurrent query");
                }
            }));
        }

        for handle in handles {
            handle.join().expect("thread join");
        }

        let payload = db
            .query_wordbook("", WordbookFilter::All)
            .expect("final query");
        assert_eq!(payload.total_count, 60);
    }

    #[test]
    fn format_date_bucket_formats_all_months_and_handles_invalid_strings() {
        let expected_months = [
            ("2026-01-01", "Jan 1"),
            ("2026-02-09", "Feb 9"),
            ("2026-03-10", "Mar 10"),
            ("2026-04-15", "Apr 15"),
            ("2026-05-20", "May 20"),
            ("2026-06-30", "Jun 30"),
            ("2026-07-04", "Jul 4"),
            ("2026-08-17", "Aug 17"),
            ("2026-09-25", "Sep 25"),
            ("2026-10-31", "Oct 31"),
            ("2026-11-19", "Nov 19"),
            ("2026-12-25", "Dec 25"),
        ];

        for (iso, label) in expected_months {
            assert_eq!(
                format_date_bucket(iso, "2026-11-27", "2026-11-26"),
                (DateBucket::Earlier, label.to_owned())
            );
        }

        assert_eq!(
            format_date_bucket("2026-11-27", "2026-11-27", "2026-11-26"),
            (DateBucket::Today, "Today".to_owned())
        );
        assert_eq!(
            format_date_bucket("2026-11-26", "2026-11-27", "2026-11-26"),
            (DateBucket::Yesterday, "Yesterday".to_owned())
        );
        assert_eq!(
            format_date_bucket("invalid-date", "2026-11-27", "2026-11-26"),
            (DateBucket::Earlier, "invalid-date".to_owned())
        );
        assert_eq!(
            format_date_bucket("", "2026-11-27", "2026-11-26"),
            (DateBucket::Earlier, "Earlier".to_owned())
        );
    }

    #[test]
    fn migrates_legacy_wordbook_and_isolates_homographs_by_language_pair() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(CONFIG_DIR_NAME).join(WORDBOOK_FILE_NAME);
        fs::create_dir_all(db_path.parent().expect("parent")).expect("mkdir");

        // Create a legacy 8-column wordbook without `source_lang` / `target_lang`.
        {
            let legacy_conn = Connection::open(&db_path).expect("legacy open");
            legacy_conn
                .execute_batch(
                    r#"
                    CREATE TABLE saved_words (
                        id              INTEGER PRIMARY KEY AUTOINCREMENT,
                        term            TEXT NOT NULL,
                        term_lower      TEXT NOT NULL UNIQUE,
                        phonetic        TEXT NOT NULL DEFAULT '',
                        part_of_speech  TEXT NOT NULL DEFAULT '',
                        meaning         TEXT NOT NULL,
                        saved_date      TEXT NOT NULL,
                        saved_at_epoch  INTEGER NOT NULL
                    );
                    INSERT INTO saved_words (
                        term, term_lower, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch
                    ) VALUES ('pain', 'pain', '/peɪn/', 'noun', 'Rasa sakit', '2026-11-20', 1763600000);
                    "#,
                )
                .expect("seed legacy row");
        }

        let db = WordbookDb::open(&db_path).expect("migrate & open");
        let existing = db
            .query_wordbook("pain", WordbookFilter::All)
            .expect("query");
        assert_eq!(existing.total_count, 1);
        assert_eq!(existing.items[0].source_lang, "en");
        assert_eq!(existing.items[0].target_lang, "id");

        // Saving French "pain" ("Roti") must coexist rather than overwriting English "pain".
        let french_pain = db
            .save_word_with_langs("pain", "Roti", Some("/pɛ̃/"), Some("noun"), "fr", "id")
            .expect("save french pain");
        assert_eq!(french_pain.source_lang, "fr");
        assert_eq!(french_pain.target_lang, "id");

        let all_pain = db
            .query_wordbook("pain", WordbookFilter::All)
            .expect("query both");
        assert_eq!(all_pain.total_count, 2);

        // Re-saving uppercase "PAIN" in fr->id must upsert the French entry in place.
        let updated_fr = db
            .save_word_with_langs("PAIN", "Roti hangat", None, None, "fr", "id")
            .expect("upsert french pain");
        assert_eq!(updated_fr.id, french_pain.id);
        assert_eq!(updated_fr.meaning, "Roti hangat");
        assert_eq!(
            db.query_wordbook("pain", WordbookFilter::All)
                .unwrap()
                .total_count,
            2
        );
    }

    #[test]
    fn sm2_lite_scheduler_computes_deterministic_intervals_and_updates_due_queue() {
        assert_eq!(compute_next_srs_state(0, ReviewRating::Again), (0, 0));
        assert_eq!(compute_next_srs_state(4, ReviewRating::Again), (0, 0));
        assert_eq!(compute_next_srs_state(0, ReviewRating::Good), (1, 1));
        assert_eq!(compute_next_srs_state(1, ReviewRating::Good), (2, 3));
        assert_eq!(compute_next_srs_state(5, ReviewRating::Good), (5, 60));
        assert_eq!(compute_next_srs_state(0, ReviewRating::Easy), (2, 7));

        let db = WordbookDb::open_in_memory().expect("open");
        assert_eq!(
            db.submit_word_review(0, ReviewRating::Good)
                .expect_err("id 0 rejected")
                .code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.submit_word_review(999, ReviewRating::Good)
                .expect_err("missing id rejected")
                .code,
            ErrorCode::NotFound
        );

        let a = db
            .save_word("caveat", "peringatan", None, None)
            .expect("save a");
        let b = db
            .save_word("ephemeral", "sementara", None, None)
            .expect("save b");

        let due = db.get_due_review_cards(20).expect("due");
        assert_eq!(due.due_count, 2);
        assert_eq!(due.items.len(), 2);

        let reviewed_a = db
            .submit_word_review(a.id, ReviewRating::Good)
            .expect("good");
        assert_eq!(reviewed_a.review_count, 1);
        assert_eq!(reviewed_a.ease_level, 1);
        assert!(reviewed_a.last_reviewed_epoch > 0);
        assert!(!reviewed_a.next_review_date.is_empty());

        // After Good, `a` is scheduled tomorrow so only `b` remains due today.
        let due_after = db.get_due_review_cards(20).expect("due after");
        assert_eq!(due_after.due_count, 1);
        assert_eq!(due_after.items[0].id, b.id);

        // `Again` keeps `b` due today (ease reset to 0).
        let again_b = db
            .submit_word_review(b.id, ReviewRating::Again)
            .expect("again");
        assert_eq!(again_b.ease_level, 0);
        assert_eq!(db.get_due_review_cards(20).unwrap().due_count, 1);
    }

    #[test]
    fn example_sentence_migrates_persists_and_upserts_without_clobbering() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(WORDBOOK_FILE_NAME);

        {
            let conn = Connection::open(&db_path).expect("open pre-lexicon db");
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
                    UNIQUE(term_lower, source_lang, target_lang)
                );
                INSERT INTO saved_words (
                    term, term_lower, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch
                ) VALUES ('caveat', 'caveat', '', 'noun', 'peringatan', '2026-11-20', 1763600000);
                "#,
            )
            .expect("seed pre-lexicon row");
        }

        let db = WordbookDb::open(&db_path).expect("migrate & open");
        let existing = db
            .query_wordbook("caveat", WordbookFilter::All)
            .expect("query");
        assert_eq!(existing.items[0].example_sentence, "");

        let enriched = db
            .save_word_full(
                "caveat",
                "peringatan",
                Some("/ˈkæv.i.æt/"),
                Some("noun"),
                "en",
                "id",
                Some("He added a caveat to the contract."),
            )
            .expect("save example");
        assert_eq!(
            enriched.example_sentence,
            "He added a caveat to the contract."
        );

        // Upsert without example (e.g. sub-selection save) must NOT wipe existing example_sentence.
        let preserved = db
            .save_word_full("caveat", "peringatan keras", None, None, "en", "id", None)
            .expect("upsert without example");
        assert_eq!(preserved.meaning, "peringatan keras");
        assert_eq!(
            preserved.example_sentence,
            "He added a caveat to the contract."
        );
    }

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
