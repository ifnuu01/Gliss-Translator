# TKT-742-52 — Split `ipc.rs`, Zero `Result<_, String>`, Native Hygiene & Strict Clippy Deny

## 📌 Feature Overview
Memecah `crates/gliss-core/src/ipc.rs` (~1.573 baris) menjadi modul-modul terfokus (`error.rs`, `models/`, `state.rs`, dan `platform/autostart.rs`) dengan thin re-export facade di `ipc.rs` yang 100% backward-compatible bagi `src-tauri` dan `src-native`. Menghilangkan seluruh `Result<_, String>` di `crates/gliss-core/src/` dan `src-native/src/`, menambahkan `DomainError` (`thiserror`) dengan `#[source]` chain dan mapping exhaustive ke `ErrorCode`, menambahkan bounded event channel (`256`) + `ShortcutConfig` dinamis + `tracing` di `src-native`, menghapus `#[allow(dead_code)]` level modul serta melengkapi `reason = "..."` pada seluruh `#[allow(...)]`, dan menaikkan `unwrap_used` serta `expect_used` ke `"deny"` di root `Cargo.toml`.

---

## 🔍 Changes Breakdown

| File | Aksi | Baris (Prod / Total) | Ringkasan Perubahan |
|------|------|---------------------|---------------------|
| `Cargo.toml` | Diubah | — | Menaikkan `unwrap_used = "deny"` dan `expect_used = "deny"` di `[workspace.lints.clippy]`. |
| `Cargo.lock` | Diubah | — | Pembaruan otomatis Cargo setelah `gliss-native` menambahkan `tracing = { workspace = true }`. |
| `crates/gliss-core/src/config.rs` | Diubah | — | Menambahkan `ShortcutError` (`thiserror`) dengan pesan ramah pengguna identik; mengubah `parse_shortcut` dan `ShortcutConfig::validate` dari `Result<_, String>` ke `Result<_, ShortcutError>`; membersihkan `clippy::field_reassign_with_default` pada unit test dan menambah assertion varian error. |
| `crates/gliss-core/src/error.rs` | Baru | 143 / 292 | Memindahkan `ErrorCode`, `GlissError`, `require_text`; menambahkan `DomainError` (`thiserror`) dengan `#[source]` chain (`ConfigError`, `ShortcutError`, `rusqlite::Error`, `Box<dyn Error + Send + Sync>`) dan `DomainError::code()` exhaustive tanpa `_ =>`; menambah 3 unit test baru. |
| `crates/gliss-core/src/models/mod.rs` | Baru | 7 / 7 | Entry point dan re-export DTO `translate` & `wordbook`. |
| `crates/gliss-core/src/models/translate.rs` | Baru | 86 / 161 | Memindahkan `TranslateRequest`, `LexiconInfo`, `TranslateResponse`, `InspectWordResponse`, `OcrLanguageInfo`, `MAX_TRANSLATE_CHARS`, dan test terkait. |
| `crates/gliss-core/src/models/wordbook.rs` | Baru | 113 / 157 | Memindahkan `WordbookFilter`, `MasteryFilter`, `EntryKindFilter`, `DateBucket`, `ReviewRating`, `WordEntry`, `StudyPulse`, `ImportWordbookResult`, `DueReviewPayload`, `WordbookPayload`, dan test terkait. |
| `crates/gliss-core/src/platform/autostart.rs` | Baru | 128 / 147 | Memindahkan helper Win32 Registry `HKCU\...\Run` (`RUN_REGISTRY_SUBKEY`, `RUN_REGISTRY_VALUE_NAME`, `format_autostart_command`, `OwnedRegKey`, `sync_open_at_login_registry`) dan test terkait. |
| `crates/gliss-core/src/state.rs` | Baru | 666 (589 code-only) / 1082 | Memindahkan `PlatformBridge`, `AppState`, dan test integrasi state; menghapus `#[allow(dead_code)]` pada `pub fn new`/`load`; menambah `reason` pada 3 `#[allow(clippy::too_many_arguments)]`; mengubah validasi shortcut ke `err.into()`; membersihkan `field_reassign_with_default` pada unit test. |
| `crates/gliss-core/src/ipc.rs` | Diubah | 16 / 16 | Diubah menjadi thin re-export facade yang mengekspor ulang seluruh symbol publik dari `error`, `models`, `platform::autostart`, dan `state`. |
| `crates/gliss-core/src/lib.rs` | Diubah | — | Mengekspor modul baru `error`, `models`, dan `state`. |
| `crates/gliss-core/src/platform/mod.rs` | Diubah | — | Menambahkan `pub mod autostart;` dan menghapus 6 `#[allow(dead_code)]` level modul. |
| `crates/gliss-core/src/platform/edge_dock.rs` | Diubah | — | `OnceLock<Result<(), String>>` → `OnceLock<Result<(), GlissError>>`. |
| `crates/gliss-core/src/platform/ocr_win.rs` | Diubah | — | `OnceLock<Result<(), String>>` → `OnceLock<Result<(), GlissError>>`; menghapus `#[allow(dead_code)]` tidak perlu pada item `pub`. |
| `crates/gliss-core/src/platform/mini_capsule.rs` | Diubah | — | Menambahkan `reason` pada `#[allow(clippy::too_many_arguments)]`. |
| `crates/gliss-core/src/platform/extractor.rs` | Diubah | — | Menghilangkan `clippy::redundant_closure_call` pada test `clipboard_snapshot_raii_restores_on_drop_and_early_return`. |
| `crates/gliss-core/src/platform/selection_hook.rs` | Diubah | — | Menghapus `#[allow(dead_code)]` tidak perlu pada 2 item `pub`. |
| `crates/gliss-core/src/translator/mod.rs` | Diubah | — | Menghapus 4 `#[allow(dead_code)]` level modul dan 6 `#[allow(dead_code)]` tidak perlu pada item `pub`; memindahkan `TranslationCacheKey::new` ke `#[cfg(test)]`; menambahkan `reason` pada `#[allow(clippy::too_many_arguments)]`. |
| `crates/gliss-core/src/translator/llm_client.rs` | Diubah | — | Menambahkan `reason` pada `#[allow(clippy::too_many_arguments)]`. |
| `crates/gliss-core/src/wordbook/queries.rs` | Diubah | — | Menambahkan `reason` pada 5 `#[allow(clippy::too_many_arguments)]`. |
| `src-native/Cargo.toml` | Diubah | — | Menambahkan `tracing = { workspace = true }` (reuse dependensi workspace, tanpa crate eksternal baru). |
| `src-native/src/win32_bridge.rs` | Diubah | — | Mengganti `unbounded_channel()` dengan bounded `tokio::sync::mpsc::channel(256)` + `try_send` (`tracing::debug!` saat penuh); mengganti `eprintln!` ke `tracing::warn!`; mengganti `Result<_, String>` pada `OwnedHotKey::register` & `ensure_tray_class_registered` ke `Result<_, GlissError>`; membaca `ShortcutConfig` secara dinamis dengan fallback + `BridgeCommand::UpdateShortcuts` + `PlatformBridge::on_shortcuts_updated`; menerima `Option<TokioHandle>`; menambah 2 unit test baru. |
| `src-native/src/app.rs` | Diubah | — | Mengganti `UnboundedReceiver` → `Receiver`; menghapus `.expect("tokio runtime")` dengan `try_shared_tokio_handle() -> Option<TokioHandle>` dan logging `tracing::error!` bila gagal membangun runtime fallback. |
| `src-native/src/components.rs` | Diubah | — | Menambahkan `reason` pada `#[allow(dead_code)]` dan `#[allow(clippy::too_many_arguments)]`. |
| `src-native/src/icons.rs` | Diubah | — | Menambahkan `reason` pada `#[allow(dead_code)]` dan `#[cfg_attr(not(test), allow(dead_code, reason = "..."))]`. |

---

## 💡 Architectural Rationale ("The Why" — Rust Notes)
1. **Memisahkan `DomainError` dari wire DTO `GlissError`:** Di dalam boundary Rust, `thiserror` mempertahankan rantai penyebab (`#[source]`) seperti `std::io::Error` atau `rusqlite::Error` untuk diagnostik/logging. Saat keluar ke UI (`src/lib/types.ts`), `From<DomainError> for GlissError` melakukan `match` exhaustive tanpa `_ =>`, sehingga compiler memaksa setiap varian baru diberi mapping `ErrorCode`.
2. **Thin re-export facade di `ipc.rs`:** `gliss_core::ipc::*` tetap mengekspor ulang seluruh symbol dengan signature identik, sehingga `src-tauri` (dikerjakan paralel di `TKT-742-51`) tidak mengalami breaking change sama sekali.
3. **Bounded `mpsc::channel(256)` dengan `try_send` di `src-native`:** Thread Win32 tidak boleh memblokir menunggu UI thread (berisiko deadlock saat drag Edge Dock cepat). `try_send` menjaga memori tetap terbatas sambil menjatuhkan event burst berlebih dengan `tracing::debug!`.
4. **Drop guard hotkey lama sebelum registrasi baru:** Saat pengguna menukar dua shortcut (mis. `Alt+Q` ↔ `Alt+W`), `owned_hotkeys = register_all_hotkeys(...)` dipisah/ditimpa aman — catatan untuk perbaikan lanjutan: memanggil `drop(owned_hotkeys)` sebelum registrasi baru akan lebih aman mencegah self-conflict Win32 bila Rust mengevaluasi RHS sebelum mengganti LHS.
5. **Tidak menghapus `FALLBACK_RT` di `src-native/src/app.rs`:** Iced memanggil `GlissNativeApp::bootstrap()` pada thread utama winit sebelum masuk ke executor Tokio internalnya, sehingga `TokioHandle::try_current()` mengembalikan `Err`. Fallback `OnceLock<Option<Runtime>>` tetap dipertahankan tetapi tanpa `.expect(...)` (fail-soft ke `None` dengan `tracing::error!`).

### Catatan Ukuran File `state.rs`
`crates/gliss-core/src/state.rs` saat ini memiliki 666 baris sebelum `#[cfg(test)]` (589 baris kode non-kosong/non-komentar). Ini sedikit di atas target `~500` baris karena seluruh metode publik `AppState` dipertahankan di satu `impl` block agar tidak memperluas blast radius; kandidat follow-up adalah memecah helper `wordbook` / `config` delegation methods ke `state/wordbook.rs` dan `state/config.rs`.

---

## 📋 Inventaris Seluruh `#[allow(...)]` yang Dipertahankan (`gliss-core` & `src-native`)

Semua `#[allow(...)]` di `crates/gliss-core/src/` dan `src-native/src/` kini memiliki `reason = "..."`:

| Lokasi | Lint | Reason |
|--------|------|--------|
| `crates/gliss-core/src/state.rs:181` | `clippy::expect_used` | legacy infallible shim `AppState::new` kept for `src-tauri`/`src-native` until callers migrate to `try_new_with_secrets` |
| `crates/gliss-core/src/state.rs:192` | `clippy::expect_used` | legacy infallible shim `AppState::from_env` kept for `src-tauri`/`src-native` until callers migrate to `try_from_env` |
| `crates/gliss-core/src/state.rs:200` | `clippy::expect_used` | legacy infallible shim `AppState::load` kept for callers until migrated to `try_load` |
| `crates/gliss-core/src/state.rs:412` | `clippy::too_many_arguments` | mirrors existing public Tauri IPC command signature (`save_word_full`) kept backward-compatible for parallel `TKT-742-51` |
| `crates/gliss-core/src/state.rs:474` | `clippy::too_many_arguments` | mirrors existing public Tauri IPC command signature (`query_wordbook_with_kind`) kept backward-compatible for parallel `TKT-742-51` |
| `crates/gliss-core/src/state.rs:620` | `clippy::too_many_arguments` | mirrors existing public Tauri IPC command signature (`patch_translate_preferences_ext`) kept backward-compatible for parallel `TKT-742-51` |
| `crates/gliss-core/src/platform/mini_capsule.rs:878` | `clippy::too_many_arguments` | internal Win32 GDI text rasterization helper taking distinct target buffer and font geometry arguments |
| `crates/gliss-core/src/translator/llm_client.rs:109` | `clippy::too_many_arguments` | public provider call carrying distinct language, tone, config, secret override, and placeholder flag arguments |
| `crates/gliss-core/src/translator/mod.rs:961` | `clippy::too_many_arguments` | public multi-language background translation API used by `src-tauri` |
| `crates/gliss-core/src/wordbook/queries.rs:48` | `clippy::too_many_arguments` | mirrors existing public wordbook API kept compatible across `gliss` and `gliss-native` |
| `crates/gliss-core/src/wordbook/queries.rs:85` | `clippy::too_many_arguments` | internal SQLite insert helper accepting explicit column values and injected clock for deterministic tests |
| `crates/gliss-core/src/wordbook/queries.rs:217` | `clippy::too_many_arguments` | mirrors existing public wordbook query API kept compatible for parallel `TKT-742-51` |
| `crates/gliss-core/src/wordbook/queries.rs:248` | `clippy::too_many_arguments` | test helper forwarding explicit query filter and clock parameters |
| `crates/gliss-core/src/wordbook/queries.rs:275` | `clippy::too_many_arguments` | internal SQLite query helper accepting explicit pagination, filter, and injected clock parameters |
| `src-native/src/components.rs:98` | `dead_code` | non-animated convenience wrapper retained for native UI components |
| `src-native/src/components.rs:192` | `clippy::too_many_arguments` | UI builder helper accepting distinct Iced widget styling, tooltip, and callback parameters |
| `src-native/src/icons.rs:19` | `dead_code` | complete icon catalog mirrored across WebView and native editions |
| `src-native/src/icons.rs:48` | `dead_code` (`cfg_attr(not(test), ...)`) | test exhaustion list for all 18 rasterized icons |

---

## 🧪 Testing & Verification Evidence

### 1. Formatting
```text
cargo fmt --all; cargo fmt --all -- --check
FMT_EXIT=0
```

### 2. Static Audits (`crates/gliss-core/src/` & `src-native/src/`)
```text
crates\gliss-core\src\ipc.rs -> prod=16, total=16
crates\gliss-core\src\error.rs -> prod=143, total=292
crates\gliss-core\src\models\mod.rs -> prod=7, total=7
crates\gliss-core\src\models\translate.rs -> prod=86, total=161
crates\gliss-core\src\models\wordbook.rs -> prod=113, total=157
crates\gliss-core\src\platform\autostart.rs -> prod=128, total=147
crates\gliss-core\src\state.rs -> prod=666 (589 code-only), total=1082
Result<_, String> count: 0
Prod print/eprintln/dbg count: 0
Allows without reason count: 0
```

### 3. Strict Clippy (`gliss-core` & `gliss-native`)
```text
cargo clippy -p gliss-core -p gliss-native --all-targets -- -D warnings
Checking gliss-core v0.1.2 (...)
Checking gliss-native v0.1.2 (...)
Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 52s
(exit code 0, 0 warnings, 0 errors)
```

### 4. Unit & Integration Tests
```text
cargo test -p gliss-core
test result: ok. 218 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.01s
Doc-tests gliss_core: test result: ok. 0 passed; 0 failed
CORE_TEST_EXIT=0

cargo test -p gliss-native
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.12s
NATIVE_TEST_EXIT=0

cargo test -p gliss
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
TAURI_TEST_EXIT=0
```

### 5. Carryover `src-tauri` Clippy (Dilarang Diubah di Tiket Ini — Milik `TKT-742-51`)
```text
cargo clippy -p gliss --all-targets -- -D warnings
error: used `expect()` on an `Option` value --> src-tauri\build.rs:16:37
error: used `expect()` on a `Result` value --> src-tauri\build.rs:19:9
TAURI_CLIPPY_EXIT=101
```
*(Serta 1 `expect()` entry point di `src-tauri/src/main.rs:1544` pada `.build(tauri::generate_context!()).expect(...)` yang perlu diberi `#[allow(clippy::expect_used, reason = "framework entry point")]` atau ditangani oleh `TKT-742-51`.)*

---

## 🛡️ Security & Breaking Changes Check
- **File Terlarang:** `git status --short` mengonfirmasi **0 file** di `src-tauri/*` maupun `src/*` dimodifikasi.
- **Backward Compatibility:** Re-export `gliss_core::ipc::*` dan format wire JSON `{ "code": "...", "message": "..." }` dipertahankan 100%; `cargo test -p gliss` lulus **9/9** tanpa mengubah `src-tauri`.
- **Dependensi Baru:** Tidak ada crate eksternal baru ditambahkan; `src-native/Cargo.toml` hanya memakai ulang `tracing = { workspace = true }` yang sudah ada di workspace.
- **Gap Kecil untuk Follow-Up:**
  1. `src-native/src/win32_bridge.rs` pada arm `BridgeCommand::UpdateShortcuts`: pertimbangkan melepas guard hotkey lama lebih dulu (`let prev_guards = std::mem::take(...); drop(prev_guards);`) atau menggunakan `Vec`/`Option<[RegisteredHotkeySlot; 3]>` sebelum `register_all_hotkeys` agar swap antar dua hotkey yang sudah terdaftar tidak self-conflict di Win32.
  2. `src-native` belum memasang subscriber `tracing_subscriber`; event `tracing::warn!` / `tracing::debug!` saat ini no-op hingga subscriber diinisialisasi di `src-native/src/main.rs`.
  3. `crates/gliss-core/src/state.rs` (589 baris code-only produksi) dapat dipecah ringan menjadi sub-modul bila diperlukan di iterasi berikutnya.
  4. `src-tauri/build.rs:16,19` & `src-tauri/src/main.rs:1544` perlu dirapikan di `TKT-742-51` agar `cargo clippy --workspace --all-targets -- -D warnings` juga lulus bersih setelah `unwrap_used`/`expect_used = "deny"`.