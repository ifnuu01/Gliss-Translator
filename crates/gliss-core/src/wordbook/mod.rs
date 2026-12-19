//! Personal wordbook persistence backed by embedded SQLite (`rusqlite`).
//!
//! Stores saved vocabulary permanently at `%APPDATA%\Gliss\wordbook.db` in WAL mode with
//! versioned schema migrations, case-insensitive duplicate upsert, LIKE-safe substring search,
//! SM-2 Lite spaced repetition, bounded bulk delete/export, and local-time chronological grouping
//! (`Today`, `Yesterday`, `Earlier`).

pub mod db;
pub mod queries;
pub mod schema;
pub mod srs;
pub mod transfer;

pub use db::{
    default_db_path, escape_like_pattern, format_date_bucket, is_word_term, truncate_term,
    WordbookDb, WORDBOOK_FILE_NAME,
};
pub use queries::{
    DEFAULT_WORDBOOK_PAGE_SIZE, MAX_BULK_DELETE_IDS, MAX_TERM_CHARS, WORDBOOK_QUERY_LIMIT,
};
pub use schema::CURRENT_SCHEMA_VERSION;
pub use srs::{compute_next_srs_state, compute_streak_days, SRS_INTERVALS_DAYS};
pub use transfer::{MAX_EXPORT_ROWS, MAX_IMPORT_ITEMS, MAX_IMPORT_JSON_BYTES};
