---
id: TKT-742-03-sqlite-wordbook-engine
title: SQLite Wordbook Engine, Upsert & Chronological Date Buckets
status: DONE
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 2
depends_on: [TKT-742-01-foundation-tauri-solid-tokens]
tags: [rust, sqlite, rusqlite, wordbook, database]
---

* **Type**: Backend / Database
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/wordbook/mod.rs`, `src-tauri/src/wordbook/db.rs`
* **Status**: Done

# TKT-742-03: SQLite Wordbook Engine, Upsert & Chronological Date Buckets

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Audit `src/lib/types.ts` (`WordEntry`, `WordbookPayload`, `WordbookFilter`, `DateBucket`) and `design-refs/ARCHITECTURE.md` Section 4.A SQLite schema.
- [ ] **Step 2:** Implement `WordbookDb` connection manager supporting both `%APPDATA%\Glossa\wordbook.db` and isolated `:memory:` / tempdir DBs for tests, with `WAL` journal mode and indexed `saved_words` schema.
- [ ] **Step 3:** Implement `save_word` (240-char cap, empty validation, duplicate `term_lower` upsert that refreshes `saved_date` and `saved_at_epoch` to today).
- [ ] **Step 4:** Implement `query_wordbook(query, filter)` (`All` vs `Today`, substring filtering on `term` and `meaning`, limit `300`), chronological bucketing (`"Today"`, `"Yesterday"`, `"Earlier"` with English `dateLabel` like `"Nov 19"`), and `delete_word(id)`.
- [ ] **Step 5:** Write comprehensive unit tests covering upsert, date boundaries, search queries, and empty states; run `cargo test` & `cargo clippy`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Pengguna tidak hanya ingin kamus harian yang hilang besok; pengguna ingin **Wordbook pribadi permanen lintas waktu** yang langsung terbuka di bawah 1 milidetik, bisa dicari secara instan, dan dikelompokkan rapi ke dalam `Today`, `Yesterday`, dan `Earlier` tanpa menyimpan nama aplikasi sumber atau status flashcard yang sudah dibatalkan.
- **End Goal:** Modul `wordbook::WordbookDb` berbasis SQLite (`rusqlite`) yang ringan (< 500 KB RAM), aman terhadap penulisan ganda/duplikat (`upsert`), dan mengembalikan payload eksak sesuai kontrak Frontend SolidJS.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src-tauri/src/wordbook/mod.rs`
  - `src-tauri/src/wordbook/db.rs`
- **Forbidden Files / Directories:**
  - DO NOT modify `src/`, `src-tauri/src/translator/*`, `src-tauri/src/platform/*`, or unrelated files.
- **Dependencies:**
  - Strictly `rusqlite`, `serde`, `thiserror`, `std` (or `time`/`chrono` only if already present in `TKT-742-01` `Cargo.toml`; otherwise use lightweight Windows/local-time helpers in `std`/Win32 or pure `rusqlite` `date('now', 'localtime')` SQL calculations so zero extra crate bloat is added).

## 3. Acceptance Criteria
- [ ] 1. Schema matches `design-refs/ARCHITECTURE.md` exactly: `saved_words(id, term, term_lower UNIQUE, phonetic, part_of_speech, meaning, saved_date, saved_at_epoch)` + `idx_saved_words_date` + `idx_saved_words_epoch`. Zero `source_app` and zero `mastered` columns.
- [ ] 2. `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;` configured cleanly on file-backed connections.
- [ ] 3. `save_word` trims whitespace, rejects empty `term` or `meaning` (`GlossaError::InvalidInput`), truncates `term` safely on UTF-8 char boundaries at `240` chars max, and executes `ON CONFLICT(term_lower) DO UPDATE` updating `meaning`, optional `phonetic`/`pos` (when non-empty), `saved_date`, and `saved_at_epoch` so re-saved words surface back into `"Today"`.
- [ ] 4. `query_wordbook(query, filter)` returns `{ items: Vec<WordEntry>, total_count: usize }` ordered `saved_at_epoch DESC`, filtering cleanly by `saved_date == today_local` when `filter == WordbookFilter::Today`, and matching case-insensitive substring across `term` and `meaning` when `query` is non-empty (safely escaping `%` and `_` SQL LIKE wildcards).
- [ ] 5. Chronological date grouping maps `saved_date == today` -> `group: "Today", dateLabel: "Today"`; `saved_date == yesterday` -> `group: "Yesterday", dateLabel: "Yesterday"`; older -> `group: "Earlier", dateLabel: "<Mon> <D>"` (e.g., `"Nov 19"`).
- [ ] 6. `delete_word(id)` deletes cleanly and returns clear `NotFound` or idempotent result without corrupting `total_count`.

## 4. Edge Cases & Failure Scenarios
1. **Duplicate Word Across Different Days / Casing:** Saving `"Idempotent"` today when `"idempotent"` was saved last week MUST NOT create two rows; it updates in-place and lifts it into `"Today"`.
2. **SQL LIKE Injection / Wildcard Query (`100%`, `_test`):** Searching `%` or `_` must behave as literal characters using `ESCAPE '\'`, never matching all rows unintentionally.
3. **240-Char UTF-8 Truncation:** Saving multi-byte UTF-8 text > 240 chars must slice along valid `char_indices()`, never panicking mid-codepoint.
4. **Thread-Safe Access:** Wrapping `Connection` inside `Mutex<Connection>` handles concurrent calls from `Selection Capsule` quick-save and `WordbookView` search safely.

## 5. Worker Gap-Finding & Improvement Protocol
- Avoid pulling heavy `chrono` crate if SQLite `date('now','localtime')` + local date formatter keeps binary size smaller; document choice clearly in `penjelasan.md`.
- Record test scenarios in `tickets/TKT-742-03-sqlite-wordbook-engine/penjelasan.md`.

## 6. Verification Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml wordbook::
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-03-sqlite-wordbook-engine/penjelasan.md` (and mirror to `REVIEW_TKT-742-03.md`).
