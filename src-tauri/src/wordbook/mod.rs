//! Personal wordbook persistence backed by embedded SQLite (`rusqlite`).
//!
//! Stores saved vocabulary permanently at `%APPDATA%\Glossa\wordbook.db` in WAL mode with
//! case-insensitive duplicate upsert, LIKE-safe substring search, and local-time chronological
//! grouping (`Today`, `Yesterday`, `Earlier`).

#[allow(dead_code)]
pub mod db;

pub use db::{WordbookDb, WORDBOOK_FILE_NAME};
