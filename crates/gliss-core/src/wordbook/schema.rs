//! SQLite schema DDL, pragmas, and transactional `PRAGMA user_version` migrations.

use rusqlite::{params, Connection, Transaction};

use crate::ipc::GlissError;

use super::db::db_error;

/// Current schema version stored in SQLite `PRAGMA user_version`.
pub const CURRENT_SCHEMA_VERSION: i32 = 3;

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
CREATE INDEX IF NOT EXISTS idx_saved_words_next_review ON saved_words(next_review_date, ease_level, saved_at_epoch DESC);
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

const LEGACY_V1_REBUILD_SQL: &str = r#"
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
"#;

const ENSURE_INDEXES_SQL: &str = r#"
CREATE INDEX IF NOT EXISTS idx_saved_words_date        ON saved_words(saved_date, saved_at_epoch DESC);
CREATE INDEX IF NOT EXISTS idx_saved_words_epoch       ON saved_words(saved_at_epoch DESC);
CREATE INDEX IF NOT EXISTS idx_saved_words_next_review ON saved_words(next_review_date, ease_level, saved_at_epoch DESC);
"#;

const INCREMENTAL_COLUMNS: [(&str, &str); 7] = [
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
];

pub(crate) fn configure_file_connection(conn: &Connection) -> Result<(), GlissError> {
    conn.execute_batch(FILE_PRAGMAS_SQL).map_err(db_error)
}

pub(crate) fn configure_memory_connection(conn: &Connection) -> Result<(), GlissError> {
    conn.execute_batch(MEMORY_PRAGMAS_SQL).map_err(db_error)
}

pub(crate) fn read_user_version(conn: &Connection) -> Result<i32, GlissError> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(db_error)
}

fn set_user_version(tx: &Transaction<'_>, version: i32) -> Result<(), GlissError> {
    // SQLite PRAGMA statements do not accept bound parameters; `version` is an internal typed `i32`.
    tx.execute_batch(&format!("PRAGMA user_version = {version};"))
        .map_err(db_error)
}

fn saved_words_table_exists(conn: &Connection) -> Result<bool, GlissError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'saved_words')",
        params![],
        |row| row.get::<_, i64>(0),
    )
    .map(|exists| exists != 0)
    .map_err(db_error)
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

fn apply_incremental_columns(tx: &Transaction<'_>, cols: &[String]) -> Result<(), GlissError> {
    for (col_name, ddl) in INCREMENTAL_COLUMNS {
        if !cols.iter().any(|c| c == col_name) {
            tx.execute(ddl, []).map_err(db_error)?;
        }
    }
    tx.execute_batch(ENSURE_INDEXES_SQL).map_err(db_error)
}

/// Applies versioned schema creation or idempotent legacy migration inside a single transaction.
pub(crate) fn migrate(conn: &mut Connection) -> Result<(), GlissError> {
    let current_version = read_user_version(conn)?;
    if current_version >= CURRENT_SCHEMA_VERSION {
        return Ok(());
    }

    let tx = conn.transaction().map_err(db_error)?;
    if !saved_words_table_exists(&tx)? {
        tx.execute_batch(SCHEMA_SQL).map_err(db_error)?;
    } else {
        let mut cols = read_table_columns(&tx)?;
        if !cols.iter().any(|c| c == "source_lang") {
            tx.execute_batch(LEGACY_V1_REBUILD_SQL).map_err(db_error)?;
            cols = read_table_columns(&tx)?;
        }
        apply_incremental_columns(&tx, &cols)?;
    }
    set_user_version(&tx, CURRENT_SCHEMA_VERSION)?;
    tx.commit().map_err(db_error)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::config::CONFIG_DIR_NAME;
    use crate::ipc::{ErrorCode, WordbookFilter};

    use super::super::db::{WordbookDb, WORDBOOK_FILE_NAME};
    use super::*;

    #[test]
    fn schema_matches_architecture_exactly() {
        let db = WordbookDb::open_in_memory().expect("open in-memory");
        let conn = db.lock_conn();

        assert_eq!(
            read_user_version(&conn).expect("user_version"),
            CURRENT_SCHEMA_VERSION
        );

        let cols = read_table_columns(&conn).expect("columns");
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
        assert_eq!(
            read_user_version(&db.lock_conn()).expect("user_version"),
            CURRENT_SCHEMA_VERSION
        );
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
                .expect("query")
                .total_count,
            2
        );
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
        assert_eq!(
            read_user_version(&db.lock_conn()).expect("user_version"),
            CURRENT_SCHEMA_VERSION
        );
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
    fn fresh_db_sets_user_version_and_reopen_skips_migration() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(WORDBOOK_FILE_NAME);

        {
            let db = WordbookDb::open(&db_path).expect("open fresh");
            assert_eq!(
                read_user_version(&db.lock_conn()).expect("user_version"),
                CURRENT_SCHEMA_VERSION
            );
            db.save_word("lumen", "satuan fluks cahaya", None, Some("noun"))
                .expect("save");
        }

        let reopened = WordbookDb::open(&db_path).expect("reopen");
        assert_eq!(
            read_user_version(&reopened.lock_conn()).expect("user_version"),
            CURRENT_SCHEMA_VERSION
        );
        assert_eq!(
            reopened
                .query_wordbook("", WordbookFilter::All)
                .expect("query")
                .total_count,
            1
        );

        // Fast-path skip: if `user_version >= CURRENT_SCHEMA_VERSION`, `migrate` must not touch DDL.
        let mut bare_conn = Connection::open_in_memory().expect("open bare");
        bare_conn
            .execute_batch(&format!("PRAGMA user_version = {CURRENT_SCHEMA_VERSION};"))
            .expect("set user_version");
        migrate(&mut bare_conn).expect("skip migration");
        assert!(!saved_words_table_exists(&bare_conn).expect("exists"));
    }

    #[test]
    fn legacy_v2_without_srs_columns_migrates_and_sets_user_version() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(WORDBOOK_FILE_NAME);

        {
            let conn = Connection::open(&db_path).expect("open legacy v2");
            conn.execute_batch(
                r#"
                CREATE TABLE saved_words (
                    id             INTEGER PRIMARY KEY AUTOINCREMENT,
                    term           TEXT NOT NULL,
                    term_lower     TEXT NOT NULL,
                    phonetic       TEXT NOT NULL DEFAULT '',
                    part_of_speech TEXT NOT NULL DEFAULT '',
                    meaning        TEXT NOT NULL,
                    saved_date     TEXT NOT NULL,
                    saved_at_epoch INTEGER NOT NULL,
                    source_lang    TEXT NOT NULL DEFAULT 'en',
                    target_lang    TEXT NOT NULL DEFAULT 'id',
                    UNIQUE(term_lower, source_lang, target_lang)
                );
                INSERT INTO saved_words (
                    term, term_lower, meaning, saved_date, saved_at_epoch, source_lang, target_lang
                ) VALUES ('ephemeral', 'ephemeral', 'sementara', '2026-11-20', 1763600000, 'en', 'id');
                "#,
            )
            .expect("seed legacy v2");
            assert_eq!(read_user_version(&conn).expect("version"), 0);
        }

        let db = WordbookDb::open(&db_path).expect("migrate legacy v2");
        let conn = db.lock_conn();
        assert_eq!(
            read_user_version(&conn).expect("user_version"),
            CURRENT_SCHEMA_VERSION
        );
        let cols = read_table_columns(&conn).expect("columns");
        assert_eq!(cols.len(), 17);
        for required in [
            "review_count",
            "ease_level",
            "next_review_date",
            "last_reviewed_epoch",
            "example_sentence",
            "notes",
            "tags",
        ] {
            assert!(cols.iter().any(|c| c == required), "missing {required}");
        }
        drop(conn);

        let payload = db
            .query_wordbook("ephemeral", WordbookFilter::All)
            .expect("query migrated row");
        assert_eq!(payload.total_count, 1);
        assert_eq!(payload.items[0].source_lang, "en");
        assert_eq!(payload.items[0].review_count, 0);
        assert_eq!(payload.items[0].notes, "");
    }

    #[test]
    fn migration_failure_rolls_back_schema_and_preserves_user_version() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join(WORDBOOK_FILE_NAME);

        {
            let conn = Connection::open(&db_path).expect("open failing legacy db");
            conn.execute_batch(
                r#"
                CREATE TABLE saved_words (
                    id             INTEGER PRIMARY KEY AUTOINCREMENT,
                    term           TEXT NOT NULL,
                    term_lower     TEXT NOT NULL,
                    phonetic       TEXT NOT NULL DEFAULT '',
                    part_of_speech TEXT NOT NULL DEFAULT '',
                    meaning        TEXT NOT NULL,
                    saved_date     TEXT NOT NULL,
                    saved_at_epoch INTEGER NOT NULL,
                    source_lang    TEXT NOT NULL DEFAULT 'en',
                    target_lang    TEXT NOT NULL DEFAULT 'id',
                    UNIQUE(term_lower, source_lang, target_lang)
                );
                CREATE TABLE idx_saved_words_next_review (x INTEGER);
                "#,
            )
            .expect("seed conflicting object");
        }

        let err = match WordbookDb::open(&db_path) {
            Ok(_) => panic!("migration must fail on conflicting index name"),
            Err(err) => err,
        };
        assert_eq!(err.code, ErrorCode::Database);
        assert_eq!(err.message, "Wordbook database operation failed.");
        assert!(!err.message.contains("idx_saved_words_next_review"));

        let verify_conn = Connection::open(&db_path).expect("reopen raw");
        assert_eq!(read_user_version(&verify_conn).expect("version"), 0);
        let cols = read_table_columns(&verify_conn).expect("columns");
        assert!(!cols.iter().any(|c| c == "review_count"));
        assert!(!cols.iter().any(|c| c == "tags"));
    }
}
