#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08

//! Personal wordbook persistence backed by embedded SQLite (`rusqlite`).
//!
//! Stores saved vocabulary permanently at `%APPDATA%\Glossa\wordbook.db` in WAL mode with
//! case-insensitive duplicate upsert, LIKE-safe substring search, and local-time chronological
//! grouping (`Today`, `Yesterday`, `Earlier`).

pub mod db;

#[allow(unused_imports)] // Re-exported for ipc.rs/main.rs in TKT-742-08
pub use db::{
    default_db_path, escape_like_pattern, format_date_bucket, truncate_term, WordbookDb,
    MAX_TERM_CHARS, WORDBOOK_FILE_NAME, WORDBOOK_QUERY_LIMIT,
};
