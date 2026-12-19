# TKT-742-49 — Split Wordbook DB, Versioned Migrations, Bounds & Error Redaction

## 📌 Feature Overview
Memecah file monolitik `crates/gliss-core/src/wordbook/db.rs` (sebelumnya 2.519 baris total / 1.461 baris produksi) menjadi 6 modul fokus dengan **setiap file produksi ≤ 500 baris**, mengganti migrasi skema ad-hoc menjadi **migrasi terversi `PRAGMA user_version` transaksional** (`CURRENT_SCHEMA_VERSION = 3`), menambahkan **batas eksplisit** pada bulk delete (`MAX_BULK_DELETE_IDS = 1_000`) dan export (`MAX_EXPORT_ROWS = 50_000`), serta **menyaring (redact) detail internal SQLite** di `db_error()` dengan pencatatan penuh via `tracing::error!`. Seluruh public API dan re-export tetap kompatibel 100% tanpa breaking change.

---

## 🔍 Changes Breakdown

| File | Aksi | ProdLines | TotalLines | Ringkasan Perubahan |
|------|------|----------:|-----------:|---------------------|
| `crates/gliss-core/src/wordbook/mod.rs` | Diubah | 23 | 23 | Mendeklarasikan `db`, `queries`, `schema`, `srs`, `transfer`; menghapus `#[allow(dead_code)]`; me-re-export seluruh API, konstanta, dan helper publik. |
| `crates/gliss-core/src/wordbook/db.rs` | Diubah | 353 | 511 | Dirampingkan menjadi struct `WordbookDb`, konstruktor (`from_env`, `open`, `open_in_memory`), helper bersama (`is_word_term`, `default_db_path`, `truncate_term`, `escape_like_pattern`, `format_date_bucket`, `query_local_clock`, `map_word_row`, `collect_rows`, `normalize_word_lang`), `db_error()` dengan redaksi + `tracing::error!`, serta re-export penuh konstanta/fungsi submodule. |
| `crates/gliss-core/src/wordbook/schema.rs` | Baru | 192 | 533 | DDL skema & pragma (`WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000`), `CURRENT_SCHEMA_VERSION = 3`, fast-path skip jika versi sudah terbaru, serta migrasi transaksional untuk DB fresh, legacy v1 (rebuild tabel), dan legacy v2 (penambahan kolom idempoten + indeks). |
| `crates/gliss-core/src/wordbook/queries.rs` | Baru | 497 | 1,135 | Operasi CRUD (`save_word*`, `query_wordbook*`, `has_word_entry`, `delete_word`, `delete_words`, `list_wordbook_languages`, `update_word_notes`), `MAX_BULK_DELETE_IDS = 1_000`, konversi angka aman via `i64::try_from` / `u64::try_from`, dan seluruh query terparameterisasi. |
| `crates/gliss-core/src/wordbook/srs.rs` | Baru | 228 | 321 | Konstanta `SRS_INTERVALS_DAYS`, scheduler SM-2 Lite (`compute_next_srs_state`), perhitungan streak lokal (`compute_streak_days`), `get_due_review_cards`, `submit_word_review`, dan `query_study_pulse`. |
| `crates/gliss-core/src/wordbook/transfer.rs` | Baru | 306 | 528 | Konstanta `MAX_EXPORT_ROWS = 50_000`, `MAX_IMPORT_JSON_BYTES`, `MAX_IMPORT_ITEMS`, export Anki TSV & JSON dengan `LIMIT ?1`, serta import JSON atomik tervalidasi dengan redaksi error serialisasi via `tracing::error!`. |
| `tickets/TKT-742-49-wordbook-migrations-bounds-split/penjelasan.md` | Baru | — | — | Dokumentasi lengkap hasil tiket. |
| `REVIEW_TKT-742-49.md` | Baru | — | — | Mirror dokumentasi review di root repository. |

---

## 💡 Architectural Rationale ("The Why")

### Keputusan Desain & Catatan Rust
1. **Inherent `impl WordbookDb` terpisah di modul sibling (`queries.rs`, `srs.rs`, `transfer.rs`):** Di Rust, beberapa blok `impl` untuk struct yang sama boleh berada di modul berbeda dalam crate yang sama selama `lock_conn()` dan helper internal diberi visibilitas `pub(crate)`. Ini menjaga `WordbookDb` tetap satu handle bersih bagi pemanggil tanpa wrapper baru maupun breaking change.
2. **Migrasi `PRAGMA user_version` di dalam satu transaksi:** Membungkus DDL (termasuk `ALTER TABLE` dan `CREATE INDEX` di SQLite) dan `PRAGMA user_version = 3` dalam `conn.transaction()` memastikan bahwa bila migrasi gagal di tengah jalan, `Drop` pada `Transaction` melakukan rollback otomatis sehingga kolom maupun `user_version` tidak pernah setengah jadi.
3. **Konversi angka eksplisit dengan `try_from` dan redaksi error:** Batas query/export memakai `i64::try_from(...)` dan akumulasi baris terhapus memakai `u64::try_from(...)` agar tidak ada silent truncation dari `as`. Di `db_error(err)`, detail `rusqlite::Error` dicatat penuh via `tracing::error!(error = ?err, "wordbook database error")`, sedangkan UI hanya menerima `"Wordbook database operation failed."`.

### Base Branch Alignment
Branch `ifnuu01/tkt-742-49-wordbook-migrations-bounds-split` awalnya bercabang dari `f585554` (sebelum commit workspace `TKT-742-47` / `3d3548f`). Sesuai arahan koordinator (`msg_3769400ea067`), branch telah di-rebase ke `main` (`3d3548f`) agar memperoleh root `Cargo.toml` workspace, workspace lints, dan dependensi `tracing`.

### Worker Gap-Finding & Improvements
1. **Redaksi error pembuatan direktori (`WordbookDb::open`):** Sebelumnya `fs::create_dir_all` menyertakan path sistem dan `err` mentah ke pesan UI; kini dicatat via `tracing::error!(error = ?err, dir = %dir.display(), ...)` dan mengembalikan `"Failed to prepare wordbook storage directory."`.
2. **Redaksi error serialisasi JSON (`export_wordbook_json_limited`):** Error `serde_json::to_string_pretty` kini dicatat via `tracing::error!` dan mengembalikan pesan generik tanpa detail internal.
3. **Verifikasi eksplisit `PRAGMA busy_timeout = 5000`:** Test `file_backed_db_configures_wal_and_persists_across_reopen` diperluas untuk menguji `busy_timeout == 5000` di samping `WAL`, `synchronous = NORMAL`, dan `foreign_keys = ON`.
4. **Audit `format!` terhadap risiko SQL injection:** Seluruh `format!` pada query SQL di `wordbook/*.rs` hanya menyisipkan indeks placeholder (`?1`, `?2`, ...), fragmen klausa statis, atau konstanta internal bertipe `i32` pada `PRAGMA user_version = {version};`. Tidak ada nilai user yang diinterpolasi ke SQL.
5. **Test rollback migrasi nyata:** Ditambahkan `migration_failure_rolls_back_schema_and_preserves_user_version` menggunakan konflik nama objek `idx_saved_words_next_review` untuk membuktikan `PRAGMA user_version` tetap `0` dan kolom baru tidak ter-apply ketika migrasi gagal.
6. **Test batas bulk delete & export:** Ditambahkan pengujian `MAX_BULK_DELETE_IDS` (penolakan `1_001` ID dan penerimaan tepat `1_000` ID), `export_handles_empty_db_special_chars_and_respects_row_limit`, `import_wordbook_json_enforces_size_and_item_bounds`, dan `db_error_redacts_internal_sqlite_details`.
7. **Tidak ada warning Clippy baru:** Seluruh modul `wordbook/*` menghasilkan 0 error dan 0 warning pada `cargo clippy -p gliss-core --all-targets`. Warning Clippy yang tersisa berada di luar cakupan tiket (`ipc.rs`, `tech_shield.rs`, `config.rs`, `extractor.rs`).

---

## 🧪 Testing & Verification Evidence

### 1. Jumlah Baris Produksi (sebelum `#[cfg(test)]`)
```text
File        ProdLines TotalLines
----        --------- ----------
db.rs             353        511
mod.rs             23         23
queries.rs        497       1135
schema.rs         192        533
srs.rs            228        321
transfer.rs       306        528
```

### 2. Formatting (`cargo fmt --all` & `cargo fmt --all -- --check`)
```text
FMT_EXIT=0
```

### 3. Unit Tests (`cargo test -p gliss-core`)
```text
test result: ok. 191 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.12s
Doc-tests gliss_core: 0 passed; 0 failed
TEST_EXIT=0
```
Mencakup 22 test wordbook sebelumnya + 8 test baru/tambahan (migrasi fresh/legacy v2/rollback, bulk delete cap, export empty/special chars/row limit, import bounds, streak/study pulse, dan redaksi `db_error`).

### 4. Clippy (`cargo clippy -p gliss-core --all-targets`)
```text
Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 02s
CLIPPY_EXIT=0
```
0 error dan 0 warning pada seluruh file di `crates/gliss-core/src/wordbook/*`.

### 5. Workspace Check (`cargo check --workspace`)
```text
Checking gliss-core v0.1.2 (...)
Checking gliss-native v0.1.2 (...)
Finished `dev` profile [unoptimized + debuginfo] target(s) in 12m 53s
WORKSPACE_CHECK_EXIT=0
```

### 6. Audit `git status --short` & Blast Radius
Hanya file di dalam `crates/gliss-core/src/wordbook/` serta dua file dokumentasi (`tickets/TKT-742-49-wordbook-migrations-bounds-split/penjelasan.md` dan `REVIEW_TKT-742-49.md`) yang dibuat/dimodifikasi. Tidak ada file terlarang (`config.rs`, `translator/*`, `ipc.rs`, `secrets.rs`, `src-tauri/*`, `src/*`, `.github/workflows/*`, maupun `Cargo.toml`) yang disentuh.

---

## 🛡️ Security & Breaking Changes Check
- **Dependensi baru:** Tidak ada.
- **SQL Injection:** Nihil — semua nilai user di-bind melalui parameter `rusqlite` (`params!`, `params_from_iter`).
- **Information disclosure:** Pesan error `rusqlite::Error`, path direktori `create_dir_all`, dan error serialisasi JSON disaring ke pesan generik aman; detail lengkap hanya ditulis ke log `tracing::error!`.
- **Resource bounds / DoS lokal:** `delete_words` dibatasi `MAX_BULK_DELETE_IDS = 1_000`; `export_anki_tsv` dan `export_wordbook_json` dibatasi `LIMIT ?1` dengan `MAX_EXPORT_ROWS = 50_000`; `import_wordbook_json` tetap dibatasi `5 MB` dan `5_000` item.
- **Breaking changes:** Tidak ada. Seluruh public API & konstanta tetap tersedia dari `wordbook` maupun `wordbook::db`.
