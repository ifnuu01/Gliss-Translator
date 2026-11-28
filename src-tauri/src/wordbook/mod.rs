//! Personal wordbook persistence backed by embedded SQLite (`rusqlite`).
//!
//! Stores saved vocabulary permanently at `%APPDATA%\Glossa\wordbook.db` in WAL mode with
//! case-insensitive duplicate upsert, LIKE-safe substring search, and local-time chronological
//! grouping (`Today`, `Yesterday`, `Earlier`).

#[allow(dead_code)]
pub mod db;

pub use db::{
    WordbookDb, DEFAULT_WORDBOOK_PAGE_SIZE, WORDBOOK_FILE_NAME, WORDBOOK_QUERY_LIMIT,
};
