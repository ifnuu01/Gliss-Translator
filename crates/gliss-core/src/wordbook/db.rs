//! SQLite wordbook handle, connection lifecycle, shared helpers, and public re-exports.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{functions::FunctionFlags, params, Connection, Row};

use crate::config::CONFIG_DIR_NAME;
use crate::ipc::{DateBucket, ErrorCode, GlissError, WordEntry};

use super::schema;

pub use super::queries::{
    DEFAULT_WORDBOOK_PAGE_SIZE, MAX_BULK_DELETE_IDS, MAX_TERM_CHARS, WORDBOOK_QUERY_LIMIT,
};
pub use super::schema::CURRENT_SCHEMA_VERSION;
pub use super::srs::{compute_next_srs_state, compute_streak_days, SRS_INTERVALS_DAYS};
pub use super::transfer::{MAX_EXPORT_ROWS, MAX_IMPORT_ITEMS, MAX_IMPORT_JSON_BYTES};

pub const WORDBOOK_FILE_NAME: &str = "wordbook.db";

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
pub(crate) struct LocalClock<'a> {
    pub(crate) today: &'a str,
    pub(crate) yesterday: &'a str,
    pub(crate) epoch: i64,
}

/// Logs the full SQLite error internally and returns a redacted UI-safe database error.
pub(crate) fn db_error(err: rusqlite::Error) -> GlissError {
    tracing::error!(error = ?err, "wordbook database error");
    GlissError::new(ErrorCode::Database, "Wordbook database operation failed.")
}

pub(crate) fn query_local_clock(conn: &Connection) -> Result<(String, String, i64), GlissError> {
    conn.query_row(
        "SELECT date('now', 'localtime'), date('now', 'localtime', '-1 day'), CAST(strftime('%s', 'now') AS INTEGER)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .map_err(db_error)
}

pub(crate) fn map_word_row(
    row: &Row<'_>,
    today: &str,
    yesterday: &str,
) -> rusqlite::Result<WordEntry> {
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

pub(crate) fn normalize_word_lang(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        fallback.to_owned()
    } else {
        crate::config::normalize_language_code(trimmed, false).unwrap_or_else(|| trimmed.to_owned())
    }
}

pub(crate) fn collect_rows(
    rows: impl Iterator<Item = rusqlite::Result<WordEntry>>,
) -> Result<Vec<WordEntry>, GlissError> {
    let mut items = Vec::new();
    for row in rows {
        items.push(row.map_err(db_error)?);
    }
    Ok(items)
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
                    tracing::error!(
                        error = ?err,
                        dir = %dir.display(),
                        "failed to create wordbook directory"
                    );
                    GlissError::new(
                        ErrorCode::Database,
                        "Failed to prepare wordbook storage directory.",
                    )
                })?;
            }
        }

        let mut conn = Connection::open(&path).map_err(db_error)?;
        schema::configure_file_connection(&conn)?;
        schema::migrate(&mut conn)?;
        register_wordbook_functions(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: Some(path),
        })
    }

    /// Opens an isolated in-memory SQLite wordbook for unit tests.
    pub fn open_in_memory() -> Result<Self, GlissError> {
        let mut conn = Connection::open_in_memory().map_err(db_error)?;
        schema::configure_memory_connection(&conn)?;
        schema::migrate(&mut conn)?;
        register_wordbook_functions(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub(crate) fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use crate::ipc::WordbookFilter;

    use super::*;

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
                let busy_timeout: i64 = conn
                    .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
                    .expect("busy_timeout");

                assert_eq!(journal_mode.to_lowercase(), "wal");
                assert_eq!(synchronous, 1); // NORMAL
                assert_eq!(foreign_keys, 1); // ON
                assert_eq!(busy_timeout, 5000);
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
    fn db_error_redacts_internal_sqlite_details() {
        let synthetic = rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT),
            Some(
                r"UNIQUE constraint failed: saved_words.term_lower at C:\secret\wordbook.db"
                    .to_owned(),
            ),
        );
        let err = db_error(synthetic);
        assert_eq!(err.code, ErrorCode::Database);
        assert_eq!(err.message, "Wordbook database operation failed.");
        assert!(!err.message.contains("saved_words"));
        assert!(!err.message.contains("term_lower"));
        assert!(!err.message.contains("secret"));
    }
}
