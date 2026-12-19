# TKT-742-48 — Keyring Secrets, SecretString, Shared HTTP Client & Input Bounds

## 📌 Feature Overview
Mengamankan penyimpanan dan penanganan API key LLM menggunakan **OS Credential Manager (`keyring` v3 `windows-native`)** dan **`secrecy::SecretString`**, memigrasikan key plaintext lama dari `config.json` secara otomatis tanpa mengirim secret mentah ke frontend (`hasApiKey: bool`), menyatukan penggunaan **`reqwest::Client`** di `TranslatorService` dan helper top-level, membatasi ukuran respons HTTP (`MAX_HTTP_RESPONSE_BYTES = 2 MiB`) dan panjang input (`MAX_TRANSLATE_CHARS = 50_000`), menambahkan validasi URL/model ketat serta retry backoff transien pada `LlmClient`, menambahkan `#[serde(deny_unknown_fields)]` pada `TranslateRequest`, dan menghilangkan panic path pada `tech_shield.rs` serta konstruktor fallible `AppState::try_from_env()` / `AppState::try_load()`.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `Cargo.toml` | Diubah | Menambahkan workspace dependencies `keyring = { version = "3", features = ["windows-native"] }` dan `secrecy = { version = "0.10", features = ["serde"] }`. |
| `crates/gliss-core/Cargo.toml` | Diubah | Mengimpor `keyring` dan `secrecy` dari workspace dependencies. |
| `Cargo.lock` | Diubah | Lockfile workspace diperbarui untuk `keyring v3.6.3`, `secrecy v0.10.3`, dan dependency transitif Windows. |
| `crates/gliss-core/src/lib.rs` | Diubah | Mengekspor modul baru `pub mod secrets;`. |
| `crates/gliss-core/src/secrets.rs` | Baru | Menambahkan `KEYRING_SERVICE_NAME` (`"Gliss"`), `AI_API_KEY_ACCOUNT` (`"ai-provider-api-key"`), trait `SecretStore: Send + Sync`, `KeyringSecretStore` (menangani `NoEntry` secara aman), dan `MemorySecretStore` (dengan custom `Debug` yang tidak membocorkan nilai secret) beserta 4 unit test. |
| `crates/gliss-core/src/config.rs` | Diubah | Menambahkan `has_api_key: bool` (`#[serde(default)]`) pada `AiProviderConfig`, custom `Debug` yang mencetak `"[REDACTED]"` untuk key non-kosong (`""` bila kosong), helper `redacted()` / `public_view()` pada `AiProviderConfig` dan `AppConfig`, serta redaksi otomatis di `ConfigStore::save()` (tanpa `deny_unknown_fields` pada `AppConfig`). Menambahkan 4 unit test. |
| `crates/gliss-core/src/translator/tech_shield.rs` | Diubah | Mengganti seluruh 3× `.expect("valid utf-8 boundary")` dengan `get(i..).and_then(\|s\| s.chars().next())` + `else { break; }` dan menambah unit test Unicode/emoji multi-byte. |
| `crates/gliss-core/src/translator/gtx_client.rs` | Diubah | Menambahkan `MAX_HTTP_RESPONSE_BYTES` (2 MiB), `read_bytes_bounded` / `read_json_bounded` (cek `Content-Length` + streaming `response.chunk()`), `shared_http_client()` (`OnceLock<Client>`), `GtxClient::with_client` / `with_client_and_mirrors`, validasi scheme `http`/`https` + host untuk endpoint GTX & MyMemory, batas `validate_text_length(text)`, serta mengganti helper top-level `translate()` agar memakai `shared_http_client()`. Menambahkan 3 unit test. |
| `crates/gliss-core/src/translator/llm_client.rs` | Diubah | Mengubah `PreparedLlmRequest.bearer_token` dan `gemini_api_key` menjadi `Option<SecretString>`, menambah `LlmClient::with_client`, `prepare_request_langs_with_secret`, `translate_with_tone_langs_with_secret`, `retry_backoff_delay` (maks 3 attempts: `200ms -> 400ms` hanya untuk timeout/connect/HTTP 5xx, bukan 4xx/config/too-large), validasi `validate_url` (hanya `http`/`https`, tolak userinfo/query/fragment/whitespace/control chars), `validate_gemini_model` (tolak `/`, `\`, `..`, `?`, `#`, whitespace, control chars), batas body 2 MiB & panjang input 50k chars, serta reuse `shared_http_client()` di helper top-level `translate_with_tone()`. Menambahkan 5 unit test. |
| `crates/gliss-core/src/translator/mod.rs` | Diubah | Menambahkan `MAX_TRANSLATE_CHARS = 50_000` dan `validate_text_length`, menyatukan satu `reqwest::Client` di `TranslatorService::build` untuk `GtxClient` dan `LlmClient`, menyambungkan `Option<Arc<dyn SecretStore>>` melalui `TranslatorService::with_secret_store` (termasuk path `translate_background` dan `inspect_single_word`), custom `Debug` untuk `TranslatorService`, dan validasi batas panjang di pipeline utama & background. Menambahkan 2 unit test. |
| `crates/gliss-core/src/ipc.rs` | Diubah | Menambahkan `#[serde(deny_unknown_fields)]` pada `TranslateRequest`, re-export `MAX_TRANSLATE_CHARS`, integrasi `secrets: Arc<dyn SecretStore>` di `AppState`, konstruktor zero-panic `try_new_with_secrets`, `try_load`, `try_load_with_secrets`, `try_from_env`, migrasi otomatis plaintext key lama saat load (`finalize_loaded_config`), `config_snapshot()` yang mengembalikan `public_view()`, preservasi key lama saat `replace_config` menerima `api_key == ""`, method eksplisit `clear_api_key()`, serta validasi batas 50k chars di `translate_request`. Shim `new`/`load`/`from_env` dipertahankan untuk kompatibilitas `src-tauri`/`src-native`. Seluruh test memakai `MemorySecretStore`. Menambahkan 5 unit test. |

---

## 💡 Architectural Rationale ("The Why")
1. **Satu `SecretStore` trait dengan `KeyringSecretStore` & `MemorySecretStore`:** Memungkinkan seluruh unit test (`ipc.rs`, `translator/mod.rs`, `secrets.rs`) menguji migrasi, preservasi key, penghapusan eksplisit, dan kegagalan keyring secara deterministik tanpa pernah menyentuh Windows Credential Manager mesin pengembang/CI.
2. **Wiring `SecretStore` ke `TranslatorService`:** Karena `AppState::config_snapshot()` kini selalu meredaksi `api_key` menjadi `""`, `src-tauri/src/main.rs` yang memanggil `state.translator().translate_background(..., &cfg.ai_provider, ...)` tetap bisa menyelesaikan request LLM dengan aman tanpa menyentuh `src-tauri/*` (di luar cakupan tiket ini).
3. **Preservasi secret saat frontend mengirim `api_key == ""`:** Karena frontend hanya menerima `public_view()` (`apiKey: ""`, `hasApiKey: true`), menyimpan perubahan pengaturan lain tidak boleh menghapus secret yang tersimpan; penghapusan hanya terjadi lewat `AppState::clear_api_key()` (atau `set_secret` eksplisit dengan string kosong).
4. **Migrasi tanpa kehilangan data saat keyring sementara gagal:** Jika `config.json` lama memiliki `api_key` plaintext namun `secrets.set_secret()` gagal saat startup, `api_key` tetap dikosongkan di memori (`has_api_key = false`), warning dicatat lewat `tracing::warn!`, dan file disk **tidak** ditimpa sehingga key lama tidak hilang secara diam-diam.
5. **Streaming bounded body reader (`read_bytes_bounded`):** Pengecekan `content_length()` saja dapat dilewati oleh respons `Transfer-Encoding: chunked` atau header yang dipalsukan; membaca via `response.chunk().await` dengan batas akumulasi `2 MiB` melindungi kedua skenario sekaligus memakai `usize::try_from` tanpa cast `as` yang memotong.

---

## 💡 Improvements & Gaps Identified
1. **Batas respons HTTP pada `GtxClient` dan `MyMemory`:** Kedua client fallback kini juga menggunakan `read_json_bounded(..., MAX_HTTP_RESPONSE_BYTES)` sehingga respons berlebih langsung dihentikan tanpa retry ke mirror.
2. **Hardening URL injection menyeluruh:** Selain validasi segmen `model` Gemini, `validate_url` pada OpenAI, Ollama, dan Gemini menolak skema non-`http`/`https`, host kosong, embedded credentials (`user:pass@`), query string (`?`), fragment (`#`), serta karakter whitespace/control. `build_google_url_with_client` dan `build_mymemory_url_langs` juga memvalidasi skema `http`/`https` dan keberadaan host.
3. **Audit logging `tracing`:** Seluruh panggilan `tracing::` di `crates/gliss-core/src` telah diaudit; tidak ada satu pun yang mencatat header `Authorization`, `x-goog-api-key`, API key mentah, ataupun body request LLM. Log retry hanya memuat `provider`, `status` (jika ada), `attempt`, `max_attempts`, dan `delay_ms`.
4. **Tindak lanjut lintas crate (di luar cakupan tiket ini):**
   - `src-tauri/src/main.rs` dan `src-native/src/app.rs` saat ini masih memanggil shim `AppState::from_env()`; sebaiknya dimigrasikan ke `AppState::try_from_env()` pada tiket tindak lanjut (TKT-742-50/52) serta mengekspos command Tauri `clear_api_key` untuk tombol hapus key di UI.
   - `src-native/src/app.rs` dan `src/lib/types.ts` perlu menyesuaikan UI agar menampilkan status `hasApiKey` dan input key opsional (write-only).
   - `crates/gliss-core/src/translator/llm_client.rs` mengonversi `delay.as_millis() as u64` hanya untuk field log `tracing::warn!` (nilai maksimal `200 * 2^8 = 51_200 ms`, aman dari overflow).

---

## 🧪 Testing & Verification Evidence

### 1. Formatting
- `cargo fmt --all` → exit 0
- `cargo fmt --all -- --check` → `FMT EXIT=0`

### 2. Unit Tests
- `cargo test -p gliss-core`:
  ```text
  test result: ok. 207 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.17s
  Doc-tests gliss_core: 0 passed; 0 failed
  TEST EXIT=0
  ```
  (Naik dari 183 menjadi **207** test: +24 unit test baru mencakup `secrets`, `config` redaction/serialization/disk safety, `tech_shield` Unicode/emoji, `gtx_client` scheme/shared client/oversized stream+content-length, `llm_client` `SecretString` redaction/URL injection/Gemini model traversal/retry 5xx vs 4xx/oversized body, `translator` 50k limit & `SecretStore` resolution, serta `ipc` migrasi legacy key/preservasi key kosong/`clear_api_key`/failing secret store/`deny_unknown_fields`/50k limit.)
- `cargo test --workspace`:
  ```text
  gliss:        test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
  gliss-core:   test result: ok. 207 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.21s
  gliss-native: test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.13s
  Doc-tests gliss_core: 0 passed; 0 failed
  WORKSPACE TEST EXIT=0
  ```

### 3. Clippy
- `cargo clippy -p gliss-core --all-targets` → `CLIPPY CORE EXIT=0`
  - **0 error** dan **0 warning baru** di kode produksi maupun test baru.
  - 7 warning yang muncul di `gliss-core` (lib test) seluruhnya adalah temuan pre-existing (`field_reassign_with_default` pada test lama di `config.rs`/`ipc.rs` dan `redundant_closure_call` di `platform/extractor.rs`).
- `cargo clippy --workspace --all-targets` → `WORKSPACE CLIPPY EXIT=0`
  - Tidak ada error atau warning baru pada `gliss` (`src-tauri`) maupun `gliss-native` (`src-native`).

### 4. Scope Guardrail Check
`git diff --name-only main` + file untracked baru:
- `Cargo.toml`, `Cargo.lock`, `crates/gliss-core/Cargo.toml`
- `crates/gliss-core/src/lib.rs`, `crates/gliss-core/src/secrets.rs` (baru), `crates/gliss-core/src/config.rs`, `crates/gliss-core/src/ipc.rs`
- `crates/gliss-core/src/translator/{mod.rs, gtx_client.rs, llm_client.rs, tech_shield.rs}`
- `tickets/TKT-742-48-secrets-keyring-http-bounds/penjelasan.md`, `REVIEW_TKT-742-48.md`
- **File terlarang (`crates/gliss-core/src/wordbook/*`, `src-tauri/*`, `src/*`, `src-native/*`, `.github/workflows/release.yml`) tidak disentuh sama sekali.**

---

## 🛡️ Security & Breaking Changes Check
- **Credential storage:** API key baru dan legacy kini disimpan di Windows Credential Manager via `keyring` (`service = "Gliss"`, `account = "ai-provider-api-key"`). `ConfigStore::save()` dan `AppState::config_snapshot()` selalu mengosongkan `api_key`.
- **Debug / log redaction:** `AiProviderConfig`, `AppConfig`, `PreparedLlmRequest`, dan `MemorySecretStore` memiliki redaksi penuh pada `Debug`; tidak ada secret di log `tracing` maupun pesan error.
- **SSRF / URL injection / DoS hardening:** Skema dibatasi hanya `http`/`https`, segmen model Gemini & URL injection ditolak, ukuran respons HTTP dibatasi 2 MiB (streaming), panjang input dibatasi 50.000 karakter, dan `TranslateRequest` menolak field asing (`deny_unknown_fields`).
- **Backwards compatibility:** `AppConfig` tetap menerima file JSON dari versi lama maupun versi baru (tanpa `deny_unknown_fields`). Shim `AppState::new`, `AppState::load`, dan `AppState::from_env` dipertahankan sehingga `src-tauri` dan `src-native` tetap kompilasi & lulus seluruh test tanpa perubahan.
- **Dependensi baru:** Hanya `keyring = "3"` (`windows-native`) dan `secrecy = "0.10"` (`serde`), sesuai daftar izin tiket.
