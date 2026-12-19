# TKT-742-47 — Cargo Workspace, Lints, Version Sync, Tracing & CI

## 📌 Feature Overview
Menggabungkan 3 crate Rust yang sebelumnya terpisah (`crates/gliss-core`, `src-tauri`, `src-native`) menjadi satu **Cargo Workspace** di root repositori dengan satu `Cargo.lock`, satu `/target/`, konfigurasi `[workspace.lints]` + `clippy.toml`, profil release/dev terpusat, sinkronisasi versi ke **`0.1.2`**, observabilitas **`tracing`** dengan rolling daily file appender ke `%APPDATA%\Gliss\logs\`, serta pipeline CI otomatis **`.github/workflows/rust.yml`** pada `windows-latest`.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `Cargo.toml` | Baru | Root workspace (`resolver = "2"`, 3 members), `[workspace.dependencies]` (`serde`, `serde_json`, `thiserror`, `tokio`, `tokio-util`, `windows`, `tracing`), `[workspace.lints.rust]`, `[workspace.lints.clippy]`, `[profile.release]` (`opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`), dan `[profile.dev.package."*"] opt-level = 2`. |
| `clippy.toml` | Baru | Mengaktifkan `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests`, dan `allow-dbg-in-tests` (`true`). |
| `Cargo.lock` | Baru | Lockfile tunggal hasil resolusi workspace di root (menggantikan 3 lockfile terpisah). |
| `crates/gliss-core/Cargo.lock` | Dihapus | Dihapus agar tidak terjadi duplikasi lockfile. |
| `src-tauri/Cargo.lock` | Dihapus | Dihapus agar tidak terjadi duplikasi lockfile. |
| `src-native/Cargo.lock` | Dihapus | Dihapus agar tidak terjadi duplikasi lockfile. |
| `.gitignore` | Diubah | Menambahkan `/target/` untuk mengabaikan output build workspace root. |
| `crates/gliss-core/Cargo.toml` | Diubah | Bump versi `0.1.0` → `0.1.2`, migrasi shared dependencies ke `{ workspace = true }`, tambah `tracing = { workspace = true }`, dan `[lints] workspace = true`. |
| `src-tauri/Cargo.toml` | Diubah | Bump versi `0.1.1` → `0.1.2`, migrasi shared dependencies ke `{ workspace = true }`, tambah `tracing`, `tracing-subscriber` (`env-filter`), `tracing-appender = "0.2"`, hapus `[profile.release]` duplikat, tambah `[lints] workspace = true`. |
| `src-native/Cargo.toml` | Diubah | Bump versi `0.1.0` → `0.1.2`, migrasi shared dependencies ke `{ workspace = true }`, hapus `[profile.release]` duplikat, tambah `[lints] workspace = true`. |
| `src-tauri/tauri.conf.json` | Diubah | Sinkronisasi `"version": "0.1.1"` → `"0.1.2"`. |
| `package.json` | Diubah | Sinkronisasi `"version": "0.1.1"` → `"0.1.2"`. |
| `crates/gliss-core/src/ipc.rs` | Diubah | Menambahkan `#[allow(clippy::panic, reason = "temporary until TKT-742-48/52 converts AppState constructors to Result")]` pada `AppState::new` dan `AppState::with_wordbook`; mengganti 5 `eprintln!` ke `tracing::warn!` / `tracing::error!`. |
| `src-tauri/src/platform/window_shell_tauri.rs` | Diubah | Mengganti 2 `eprintln!` (`handler_invoke` dan `try_suspend_webview`) ke `tracing::warn!` terstruktur (`hr`, `ok`). |
| `src-tauri/src/main.rs` | Diubah | Menambahkan `resolve_log_dir_from`, `try_build_daily_file_appender`, dan `init_tracing` (rolling daily file log `gliss.YYYY-MM-DD.log` di `%APPDATA%\Gliss\logs\`, fallback aman ke stderr tanpa panic jika `APPDATA` kosong atau direktori tidak dapat ditulis), menahan `_tracing_guard` di scope `main()`, mengganti `eprintln!` di `ShellRuntime::emit_status_warning` ke `tracing::warn!`, serta menambah unit test `tracing_log_dir_resolves_appdata_gliss_logs_and_fails_gracefully`. |
| `.github/workflows/rust.yml` | Baru | Workflow CI `windows-latest` (`on: [push, pull_request]`): checkout, `dtolnay/rust-toolchain@stable` (`clippy, rustfmt`), `Swatinem/rust-cache@v2`, membuat `dist/`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, dan `cargo test --workspace`. |
| `crates/**/*.rs`, `src-tauri/**/*.rs`, `src-native/**/*.rs` | Diubah (fmt only) | Hasil `cargo fmt --all` agar gate `cargo fmt --all -- --check` di CI langsung lulus tanpa selisih format. |

---

## 💡 Architectural Rationale ("The Why") & Improvements/Gaps Identified

### Architectural Rationale
1. **`RollingFileAppender::builder()` alih-alih `tracing_appender::rolling::daily()`:** Fungsi helper `rolling::daily()` dapat panic secara internal bila folder log read-only atau tidak dapat dibuat. Menggunakan `.builder().rotation(Rotation::DAILY).filename_prefix("gliss").filename_suffix("log").build(log_dir).ok()` memastikan kegagalan I/O jatuh aman ke stderr tanpa menjatuhkan aplikasi desktop.
2. **Menahan `_tracing_guard` (`WorkerGuard`) di `main()`:** Writer `tracing_appender::non_blocking` mem-buffer log pada thread terpisah; menyimpan `_tracing_guard` sepanjang lifetime `main()` menjamin seluruh log ter-flush saat aplikasi keluar.
3. **Tidak menyetel `unsafe_code = "deny"` di `[workspace.lints.rust]`:** Ketiga crate memiliki bridge FFI Win32 dan COM yang sah memakai `unsafe` (termasuk `RawComGuard`, hotkey, registry, dan hook). Memasang `unsafe_code = "deny"` akan merusak kompilasi di seluruh workspace.
4. **`unwrap_used` dan `expect_used` pada level `"warn"` (bukan `"deny"`):** Sesuai spesifikasi tiket, level `"warn"` memungkinkan workspace tetap lulus CI sebelum tiket Wave 2/3 (`TKT-742-48` & `TKT-742-52`) membersihkan pemakaian `expect()` di kode produksi.
5. **Menjaga `[profile.release]` terpusat di root:** Cargo hanya membaca profil dari root workspace; menghapus duplikasi di `src-tauri/Cargo.toml` dan `src-native/Cargo.toml` menghilangkan peringatan/kebingungan konfigurasi (`opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`).

### 💡 Improvements & Gaps Identified
1. **`src-native/src/win32_bridge.rs:340` masih memakai `eprintln!`:** Di luar daftar file target tiket ini (`ipc.rs`, `src-tauri/src/main.rs`, `window_shell_tauri.rs`), sehingga Clippy menampilkan 1 warning `clippy::print_stderr`. Direkomendasikan menggantinya ke `tracing::warn!` pada tiket lanjutan untuk `gliss-native` (serta menambahkan `tracing` subscriber pada binary `src-native`).
2. **Temporary `#[allow(clippy::panic)]` pada `AppState::new` dan `AppState::with_wordbook`:** Perlu dihapus setelah `TKT-742-48/52` mengubah konstruktor `AppState` menjadi `Result`.
3. **Daftar warning Clippy non-blocking yang terdeteksi untuk dibersihkan di Wave 2/3:**
   - `src-tauri/build.rs:16,19` (`expect_used` — 2 warning)
   - `crates/gliss-core/src/ipc.rs:451,463` (`expect_used` — 2 warning)
   - `crates/gliss-core/src/translator/tech_shield.rs:240,274,303` (`expect_used` — 3 warning)
   - `src-native/src/app.rs:270` (`expect_used` — 1 warning)
   - `src-tauri/src/main.rs:1417-1499` (`expect_used` pada `tauri::Builder::build()` — 1 warning, kandidat `#[allow(..., reason = "framework entry point")]`)
   - Test code style di `gliss-core`: 6 `field_reassign_with_default` (`config.rs`, `ipc.rs`) dan 1 `redundant_closure_call` (`extractor.rs`).
4. **Satu `Cargo.lock` dan tidak ada `eprintln!`/`println!`/`dbg!` tersisa di `gliss-core` & `src-tauri`:** Terverifikasi bersih.

---

## 🧪 Testing & Verification Evidence

### 1. Audit Lockfile & Print Macros
- `Get-ChildItem -Recurse -Filter Cargo.lock -Force`:
  ```text
  C:\Users\rivol\orca\workspaces\Translate\tkt-742-47-workspace-lints-tracing-ci\Cargo.lock
  ```
- Audit `(eprintln!|println!|dbg!)` di `crates/gliss-core/src` dan `src-tauri/src`: **0 temuan** (kosong).

### 2. Formatting (`cargo fmt --all` & `cargo fmt --all -- --check`)
```text
FMT_EXIT=0
```

### 3. Workspace Check (`cargo check --workspace --all-targets`)
```text
    Checking gliss-core v0.1.2 (...)
    Checking gliss-native v0.1.2 (...)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 5m 20s
Command exited with code 0.
```

### 4. Clippy (`cargo clippy --workspace --all-targets`)
```text
warning: `gliss` (build script) generated 2 warnings
warning: `gliss-core` (lib) generated 5 warnings
warning: `gliss-native` (bin "gliss-native") generated 2 warnings
warning: `gliss-core` (lib test) generated 12 warnings (5 duplicates)
warning: `gliss-native` (bin "gliss-native" test) generated 2 warnings (2 duplicates)
warning: `gliss` (bin "gliss") generated 1 warning
warning: `gliss` (bin "gliss" test) generated 1 warning (1 duplicate)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 13.08s
Command exited with code 0.
```
(0 error `deny`; semua temuan hanya level `warn` sesuai rencana.)

### 5. Unit & Workspace Tests
- `cargo test -p gliss-core`:
  ```text
  test result: ok. 183 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.16s
  Doc-tests gliss_core: 0 passed; 0 failed
  GLISS_CORE_TEST_EXIT=0
  ```
- `cargo test -p gliss`:
  ```text
  test tests::tracing_log_dir_resolves_appdata_gliss_logs_and_fails_gracefully ... ok
  test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
  GLISS_TEST_EXIT=0
  ```
- `cargo test --workspace`:
  ```text
  gliss:        test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
  gliss-core:   test result: ok. 183 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.16s
  gliss-native: test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.15s
  Doc-tests gliss_core: 0 passed; 0 failed
  WORKSPACE_TEST_EXIT=0
  ```

---

## 🛡️ Security & Breaking Changes Check
- **Dependensi baru:** Hanya `tracing = "0.1"`, `tracing-subscriber = { version = "0.3", features = ["env-filter"] }`, dan `tracing-appender = "0.2"` sesuai daftar izin tiket. Tidak ada upgrade versi mayor/pre-release (`iced 0.13`, `reqwest 0.12`, `rusqlite 0.32`, `windows 0.58`, `tauri 2` tetap).
- **Kebocoran data / secrets:** Logging `tracing` yang ditambahkan tidak mencatat API key, isi clipboard, ataupun teks terjemahan pengguna — hanya metadata error/status, path config/backup, dan `HRESULT`.
- **Non-panicking path:** `init_tracing` menangani `APPDATA` kosong dan kegagalan pembuatan direktori log secara aman tanpa `unwrap`/`expect`/`panic!`.
- **Breaking changes:** Tidak ada perubahan API IPC, skema SQLite, konfigurasi pengguna, atau frontend `src/`. `edition = "2021"` dipertahankan di seluruh crate.
- **Catatan profil release `gliss-native`:** Sebelumnya `src-native` menggunakan `opt-level = 3`; setelah disatukan ke root workspace, ia mengikuti `opt-level = "s"` (mengutamakan ukuran biner).
