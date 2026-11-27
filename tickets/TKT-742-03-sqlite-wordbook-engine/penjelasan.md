# TKT-742-03: SQLite Wordbook Engine, Upsert & Chronological Date Buckets

## 1. Feature Overview

Implemented Glossa's embedded SQLite personal wordbook storage engine (`crate::wordbook::WordbookDb`) backed by `rusqlite` (bundled SQLite) with thread-safe `Mutex<Connection>` access, WAL journal mode for file-backed databases, case-insensitive duplicate upsert, LIKE-safe substring search, chronological `Today` / `Yesterday` / `Earlier` bucketing, and safe deletion.

All public domain contracts (`WordEntry`, `WordbookPayload`, `WordbookFilter`, `DateBucket`, `ErrorCode`, `GlossaError`) are reused directly from `crate::ipc` without modifying any files outside the ticket blast radius.

## 2. Changes Breakdown

- **`src-tauri/src/wordbook/mod.rs`** (modified):
  - Added `#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08` at module top and `#[allow(unused_imports)]` on public re-exports so `cargo clippy -- -D warnings` stays strictly clean before TKT-742-08 wires `WordbookDb` into `ipc.rs` and `main.rs`.
  - Declared `pub mod db;` and re-exported `WordbookDb`, `default_db_path`, `truncate_term`, `escape_like_pattern`, `format_date_bucket`, `MAX_TERM_CHARS`, `WORDBOOK_FILE_NAME`, and `WORDBOOK_QUERY_LIMIT`.
- **`src-tauri/src/wordbook/db.rs`** (created):
  - Exact schema matching `design-refs/ARCHITECTURE.md` Section 4.A: `saved_words(id, term, term_lower UNIQUE, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch)` plus `idx_saved_words_date` and `idx_saved_words_epoch`, with zero `source_app` and zero `mastered` columns.
  - Connection constructors: `WordbookDb::from_env()` (`%APPDATA%\Glossa\wordbook.db`), `WordbookDb::open(path)` (creates parent directory and configures `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;`), and `WordbookDb::open_in_memory()` for isolated tests.
  - `save_word(term, meaning, phonetic, pos)`: trims inputs, rejects empty `term` or `meaning` with `ErrorCode::EmptyInput`, truncates `term` safely along UTF-8 `char_indices()` at `240` chars max, and executes `INSERT ... ON CONFLICT(term_lower) DO UPDATE ... RETURNING ...` updating `term`, `meaning`, non-empty `phonetic`/`part_of_speech`, `saved_date`, and `saved_at_epoch` so re-saved words lift back into `Today`.
  - `query_wordbook(query, filter)`: queries `ORDER BY saved_at_epoch DESC, id DESC LIMIT 300`, reports consistent `total_count` matching the active filter/query, applies `saved_date = today` when `filter == WordbookFilter::Today`, performs case-insensitive substring matching across `term_lower` and `LOWER(meaning)` with `\`, `%`, and `_` escaped via `ESCAPE '\'`, and buckets rows into `Today` (`"Today"`), `Yesterday` (`"Yesterday"`), and `Earlier` (`"<Mon> <D>"`, e.g., `"Nov 19"`).
  - `delete_word(id)`: rejects `id <= 0` with `ErrorCode::InvalidInput`, returns `ErrorCode::NotFound` when 0 rows are affected, and `Ok(())` on deletion.
  - Added 13 comprehensive unit tests covering schema verification, WAL/persistence across reopen, `%APPDATA%` path resolution, empty input rejection, multi-byte UTF-8 240-char truncation, case-insensitive upsert and date lifting, chronological ordering and `Today` filter, LIKE wildcard escaping, 300-item cap with accurate `total_count`, delete validation, empty states, thread-safe concurrent access, and all 12 English month abbreviations plus malformed date fallbacks.

## 3. Architectural Rationale ("The Why")

- **Zero extra date/time crates (`chrono`/`time` omitted):** Local date boundaries (`date('now', 'localtime')` and `date('now', 'localtime', '-1 day')`) and Unix epoch seconds (`CAST(strftime('%s', 'now') AS INTEGER)`) are computed inside SQLite in a single round-trip while holding the `Mutex<Connection>`, paired with a 25-line pure Rust month formatter (`MONTH_ABBRS`). This avoids extra binary bloat, guarantees consistent local-time boundaries between `save_word` and `query_wordbook`, and prevents midnight race conditions between the SQL `Today` filter and Rust bucket labeling.
- **Single-query `ON CONFLICT ... DO UPDATE ... RETURNING`:** Bundled SQLite 3.46+ (via `rusqlite 0.32`) supports `RETURNING` on conflict updates, which returns the exact row `id` and merged `phonetic`/`part_of_speech` values atomically without relying on `last_insert_rowid()`.
- **Deterministic ordering tie-breaker:** Ordering by `saved_at_epoch DESC, id DESC` preserves deterministic newest-first ordering even when multiple words are saved within the same Unix second.
- **Mutex poison recovery:** Locking `Connection` via `unwrap_or_else(PoisonError::into_inner)` mirrors `AppState::lock_config` in `src-tauri/src/ipc.rs` and prevents cascading panics across concurrent callers (Selection Capsule quick-save vs WordbookView search).
- **Consistent `total_count` semantics:** `total_count` counts all rows matching the active `filter` and `query` before applying `LIMIT 300`, so the UI always knows both the full stored count (`All` with empty query) and the exact filtered match count (`Today` or search query) even when results exceed 300 rows.

## 4. Testing & Verification Evidence

### `cargo test --manifest-path src-tauri/Cargo.toml wordbook::`

```text
running 13 tests
test wordbook::db::tests::default_db_path_points_to_appdata_glossa_wordbook ... ok
test wordbook::db::tests::format_date_bucket_formats_all_months_and_handles_invalid_strings ... ok
test wordbook::db::tests::empty_wordbook_returns_empty_payload ... ok
test wordbook::db::tests::save_word_rejects_empty_and_whitespace_inputs ... ok
test wordbook::db::tests::schema_matches_architecture_exactly ... ok
test wordbook::db::tests::save_word_truncates_multibyte_utf8_safely_at_240_chars ... ok
test wordbook::db::tests::delete_word_validates_id_and_updates_total_count ... ok
test wordbook::db::tests::save_word_upserts_case_insensitively_and_lifts_to_today ... ok
test wordbook::db::tests::query_wordbook_orders_chronologically_and_applies_date_buckets_and_today_filter ... ok
test wordbook::db::tests::query_wordbook_escapes_like_wildcards_and_searches_term_and_meaning ... ok
test wordbook::db::tests::file_backed_db_configures_wal_and_persists_across_reopen ... ok
test wordbook::db::tests::concurrent_saves_and_queries_are_thread_safe ... ok
test wordbook::db::tests::query_wordbook_enforces_300_item_cap_with_accurate_total_count ... ok

test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 22 filtered out; finished in 0.07s
```

### `cargo test --manifest-path src-tauri/Cargo.toml`

```text
running 35 tests
test result: ok. 35 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s
```

### `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`

```text
   Compiling glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-03-sqlite-wordbook\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 4.49s
```

### Hygiene & Blast Radius Checks

- `git status --short` before commit confirmed only `src-tauri/src/wordbook/mod.rs` and `src-tauri/src/wordbook/db.rs` were touched.
- Em-dash (`U+2014`) scan across `src-tauri/src/wordbook/*.rs`: 0 matches.

## 5. Security & Breaking Changes Check

- **SQL Injection & LIKE Wildcard Safety:** All SQL values use parameterized queries (`rusqlite::params!`), and `escape_like_pattern` escapes `\`, `%`, and `_` paired with `ESCAPE '\'` so user search strings such as `%`, `_test`, or `100%` behave strictly as literal substrings.
- **Privacy Guardrails:** Schema contains zero foreground process/app tracking columns (`source_app` omitted) and zero flashcard state columns (`mastered` omitted).
- **UTF-8 Memory Safety:** Term truncation slices strictly on `char_indices()` boundaries (`MAX_TERM_CHARS = 240`), preventing mid-codepoint panics on multi-byte UTF-8 input.
- **Breaking Changes:** None. `Cargo.toml`, `Cargo.lock`, `main.rs`, `ipc.rs`, `config.rs`, `translator/*`, `platform/*`, and `src/*` were not modified.
