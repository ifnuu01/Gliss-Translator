# TKT-742-57 — Provider Bugfixes, Dynamic Model Discovery, Per-Provider Keyring, and v0.1.3 Bump

## 📌 Feature Overview
Menyelesaikan seluruh perbaikan bug backend provider terjemahan hasil audit Des 2026 serta menambahkan **dynamic live model discovery** (`list_provider_models`) agar Gliss tidak lagi bergantung pada daftar model statis yang mudah usang ketika provider menghentikan dukungan model tertentu (mis. HTTP 404 pada `llama-3.3-70b-versatile` di Groq). Perubahan mencakup:
- **Dynamic Model Discovery (`list_provider_models`)**: DTO `ProviderModelInfo` & `ProviderModelsResult` (`camelCase`), parser & resolver URL terpisah di `model_discovery.rs`, `LlmClient::list_models` (timeout 10 detik, pembacaan JSON dibatasi 2 MiB), wiring `TranslatorService::list_provider_models`, `AppState::list_provider_models`, dan command Tauri `list_provider_models`.
- **Per-Provider Keyring Accounts**: Isolasi kredensial OS Credential Manager per provider/preset (`secret_account_for_config`) dengan migrasi satu kali dari `api_key` plaintext maupun akun legacy `ai-provider-api-key` tanpa kebocoran antar provider.
- **DeepL Free/Pro Auto-Routing**: Endpoint kosong maupun default DeepL (`api-free.deepl.com` / `api.deepl.com`, case-insensitive & trailing slash) otomatis diarahkan berdasarkan suffix `:fx`, sementara proxy kustom dipertahankan apa adanya.
- **Gemini Thinking Fix**: Memfilter bagian respons dengan `thought: true` agar jejak penalaran internal tidak bocor ke hasil terjemahan, dan menyisipkan `generationConfig.thinkingConfig.thinkingLevel = "low"` untuk model `gemini-3*` (dengan atau tanpa prefix `models/`).
- **Informative Sanitized HTTP Errors**: Menampilkan label provider aktual (`Groq`, `DeepSeek`, `OpenRouter`, `OpenAI`, `Gemini`, `Ollama`, `DeepL`), membaca maksimal 4 KiB body respons non-2xx, mengekstrak `error.message` → `message` → `error` (atau UTF-8 lossy), merapikan whitespace/karakter kontrol, dan memotong hingga 200 karakter Unicode tanpa membocorkan header/secret.
- **Per-Provider Timeouts**: Timeout per-request eksplisit untuk Ollama (25s), cloud LLM & DeepL (15s), model listing (10s), serta Google GTX tetap 6s/8s.
- **Static Default Model Removal & v0.1.3 Bump**: `AiProviderConfig::default().model` menjadi string kosong, placeholder model di `src-native/src/views/settings.rs` menjadi generik `"Select or type a model ID"`, dan versi Cargo di-bump dari `0.1.2` ke `0.1.3`.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `crates/gliss-core/src/translator/model_discovery.rs` | Baru | Menambahkan resolver URL dan parser respons pihak ketiga untuk OpenAI-compatible (`/models`, filter non-chat, skip `active == false`, fallback jika kosong, sort `created` desc lalu `id` asc, dedup), Gemini (`/v1beta/models?pageSize=100`, filter `generateContent`, strip `models/`, exclude non-text, sort versi terbaru & `flash` sebelum `pro`), dan Ollama (`/api/tags`, format label `parameter_size`, prioritas model terjemahan `translategemma`/`aya`/`nllb`). |
| `crates/gliss-core/src/models/translate.rs` | Diubah | Menambahkan `ProviderModelInfo` dan `ProviderModelsResult` (`serde(rename_all = "camelCase")`, `owned_by` opsional di-skip saat `None`) beserta unit test round-trip JSON. |
| `crates/gliss-core/src/ipc.rs` | Diubah | Re-export `ProviderModelInfo` dan `ProviderModelsResult`. |
| `crates/gliss-core/src/config.rs` | Diubah | Mengosongkan `AiProviderConfig::default().model` menjadi `String::new()` dan memperbarui unit test default. |
| `crates/gliss-core/src/secrets.rs` | Diubah | Menambahkan `secret_account_for_config(cfg)` untuk akun keyring terisolasi (`ai-key-gtx`, `ai-key-deepl`, `ai-key-gemini`, `ai-key-ollama`, `ai-key-groq`, `ai-key-deepseek`, `ai-key-openrouter`, `ai-key-openai`, `ai-key-openai-compatible`) sambil mempertahankan `AI_API_KEY_ACCOUNT` untuk migrasi satu kali. |
| `crates/gliss-core/src/state.rs` | Diubah | Memperbarui `finalize_loaded_config` (migrasi plaintext & akun legacy sekali pakai, skip GTX), `replace_config` (simpan ke akun target, hitung ulang `has_api_key` saat `incoming_key` kosong), `clear_api_key` (hapus akun aktif), serta menambahkan `AppState::list_provider_models`. |
| `crates/gliss-core/src/translator/gtx_client.rs` | Diubah | Menambahkan `MAX_HTTP_ERROR_BODY_BYTES` (4096), `MAX_HTTP_ERROR_DETAIL_CHARS` (200), `format_sanitized_http_error`, dan `read_sanitized_http_error` beserta unit test sanitasi & batas 4 KiB. |
| `crates/gliss-core/src/translator/deepl_client.rs` | Diubah | Menambahkan `DEEPL_TIMEOUT_SECS` (15s), auto-routing `:fx` pada endpoint kosong/default DeepL (case-insensitive, trailing slash), penggunaan `map_reqwest_error_with_timeout` dan `read_sanitized_http_error`, serta unit test tambahan. |
| `crates/gliss-core/src/translator/llm_client.rs` | Diubah | Menambahkan konstanta timeout (`LLM_CLOUD_TIMEOUT_SECS = 15`, `OLLAMA_TIMEOUT_SECS = 25`, `MODEL_LIST_TIMEOUT_SECS = 10`), `provider_timeout_secs`, `LlmClient::list_models`, `provider_label: String` & `timeout_secs: u64` pada `PreparedLlmRequest`, Gemini `thought: true` filter & `thinkingConfig.thinkingLevel = "low"` untuk `gemini-3*`, error HTTP tersanitasi, serta unit test lengkap. |
| `crates/gliss-core/src/translator/mod.rs` | Diubah | Mendaftarkan modul `pub(crate) mod model_discovery`, memperbarui `resolve_runtime_api_key` (prioritas akun terisolasi dengan fallback read-only ke akun legacy), menambahkan `TranslatorService::list_provider_models`, dan menyelaraskan timeout `tokio::time::timeout` dengan `provider_timeout_secs`. |
| `src-tauri/src/commands/config.rs` | Diubah | Menambahkan command `#[tauri::command] pub async fn list_provider_models` dan memperbarui unit test untuk memakai `secret_account_for_config`. |
| `src-tauri/src/lib.rs` | Diubah | Mendaftarkan `commands::config::list_provider_models` di `tauri::generate_handler!`. |
| `src-native/src/views/settings.rs` | Diubah | Mengganti placeholder model spesifik menjadi konstanta `MODEL_ID_PLACEHOLDER = "Select or type a model ID"` untuk Ollama/Gemini/OpenAI-compatible dan memperbarui unit test. |
| `crates/gliss-core/Cargo.toml` | Diubah | Bump versi `0.1.2` → `0.1.3`. |
| `src-tauri/Cargo.toml` | Diubah | Bump versi `0.1.2` → `0.1.3`. |
| `src-native/Cargo.toml` | Diubah | Bump versi `0.1.2` → `0.1.3`. |
| `Cargo.lock` | Diubah | Sinkronisasi versi paket workspace ke `0.1.3` (tanpa dependensi baru). |

Diff stat sebelum penambahan file dokumentasi: `16 files changed, 1310 insertions(+), 124 deletions(-)` (+ 1 file baru `crates/gliss-core/src/translator/model_discovery.rs`, 571 baris).

---

## 💡 Architectural Rationale ("The Why")
1. **Isolasi Keyring Per Provider & Migrasi Sekali Pakai**: Sebelumnya semua provider berbagi satu akun `ai-provider-api-key`, sehingga kunci Groq dapat terkirim ke Gemini/DeepL atau status `has_api_key` basi saat berganti preset. Dengan `secret_account_for_config` dan penghapusan akun legacy setelah migrasi sukses di `finalize_loaded_config`, setiap vendor terisolasi penuh; `replace_config` juga selalu menghitung ulang `has_api_key` dari keyring provider tujuan.
2. **Tanpa `deny_unknown_fields` pada DTO Respons Katalog Eksternal**: API pihak ketiga (OpenAI-compatible, Gemini, Ollama) sering menambah field metadata baru. Membiarkan field tak dikenal diabaikan pada struct deserialisasi di `model_discovery.rs` mencegah kegagalan parse ketika provider memperbarui skema respons mereka.
3. **Pembacaan Error Terbatas 4 KiB & Transport Secret Aman**: Non-2xx body dibatasi maksimal 4096 byte dan detail error dirapikan serta dipotong 200 karakter Unicode agar pesan diagnostik informatif tanpa risiko pemborosan memori. Untuk Gemini, API key selalu dikirim melalui header `x-goog-api-key` dan tidak pernah dimasukkan ke query string URL.
4. **Override Timeout Per-Request**: Alih-alih membuat banyak `reqwest::Client`, seluruh request tetap memakai connection pool yang sama dan mengatur `.timeout(Duration::from_secs(...))` per request (`provider_timeout_secs`: Ollama 25s, cloud LLM/DeepL 15s, model list 10s, GTX 6s/8s), sementara `tokio::time::timeout` di `TranslatorService` menyesuaikan nilai tersebut agar tidak memutus panggilan Ollama lebih cepat.
5. **Pemisahan `model_discovery.rs`**: Menempatkan resolver URL, aturan filter non-chat/non-text, dan komparator pengurutan di modul `pub(crate) mod model_discovery` menjaga `llm_client.rs` tetap fokus pada eksekusi HTTP & parsing terjemahan serta memudahkan unit testing parser secara murni tanpa I/O jaringan.

---

## 🧪 Testing & Verification Evidence

Semua pemeriksaan kualitas dan test suite lulus dengan exit code `0`:

```text
cargo fmt --all -- --check
FMT_EXIT=0

cargo clippy --workspace --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.35s
CLIPPY_EXIT=0

cargo test -p gliss-core
test result: ok. 249 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.22s
Doc-tests gliss_core: 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
TEST_CORE_EXIT=0

cargo test -p gliss-native
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.14s
TEST_NATIVE_EXIT=0

cargo test -p gliss
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
unittests src\main.rs: 0 passed; 0 failed; 0 ignored
Doc-tests gliss_lib: 0 passed; 0 failed; 0 ignored
TEST_GLISS_EXIT=0
```

Catatan build non-fatal: saat menautkan test binary `gliss` (MinGW `ld.exe`), terdapat 1 warning bawaan linker `.rsrc merge failure: multiple non-default manifests` (bukan error Clippy maupun warning kode Rust).

Cakupan unit test baru yang diverifikasi:
- OpenAI-compatible `list_models`: stripping `/chat/completions`, filter non-chat, skip `active == false`, fallback jika filter mengosongkan hasil, sort `created` desc lalu `id` asc, deduplikasi, `401` tanpa key → `ErrorCode::Config`, dan pengiriman header `Bearer`.
- Gemini `list_models`: filter `generateContent`, stripping prefix `models/`, exclude non-text, error `Config` bila API key kosong, pengiriman header `x-goog-api-key` (tanpa bocor ke query string).
- Ollama `list_models`: stripping `/api/chat` & `/api/generate` ke `/api/tags`, format label dengan `parameter_size`, prioritas model terjemahan (`aya`, `translategemma`, `nllb`).
- DeepL & GTX `list_models`: mengembalikan `Vec` kosong tanpa request jaringan.
- Isolasi keyring per provider (Groq → Gemini → Groq, clear Groq menjaga Gemini, GTX selalu `has_api_key == false`), migrasi plaintext & migrasi sekali pakai akun legacy tanpa bleed.
- Auto-routing DeepL `:fx` vs Pro untuk endpoint kosong, default free/pro (case-insensitive, trailing slash), serta pelestarian proxy kustom.
- Gemini `thought: true` filtering (termasuk respons thought-only dianggap error) & `thinkingConfig.thinkingLevel = "low"` untuk `gemini-3*`.
- Format error HTTP tersanitasi (`error.message` / `message` / `error` string / plain UTF-8, whitespace collapse, batas 200 char Unicode, batas baca 4 KiB, tanpa membocorkan API key).
- Konstanta timeout per provider (`Ollama` 25s, cloud LLM/DeepL 15s, `list_models` 10s, GTX 6s).

---

## 🛡️ Security & Breaking Changes Check
- **Zero-Panic & Hygiene Produksi**: Audit diff memastikan tidak ada `unwrap()`, `expect()`, `panic!()`, `eprintln!()`, maupun `Result<_, String>` baru pada kode produksi (seluruh `expect`/`unwrap` yang muncul pada diff berada di modul `#[cfg(test)]`).
- **Perlindungan Secret**: API key tidak pernah dicatat di log, `Debug`, pesan error HTTP, maupun query string URL (Gemini memakai header `x-goog-api-key`, OpenAI-compatible memakai `Authorization: Bearer`).
- **Batas File Ketat**: Zero perubahan pada `src/**`, `package.json`, maupun `src-tauri/tauri.conf.json` (domain paralel `TKT-742-58`). Tidak ada dependensi baru yang ditambahkan.
- **Kompatibilitas Mundur**: Config lama dengan plaintext `api_key` maupun akun keyring legacy `ai-provider-api-key` tetap termigrasi otomatis dan aman saat aplikasi dimuat; `TranslatorService::resolve_runtime_api_key` menjaga fallback read-only untuk caller langsung/test yang belum termigrasi.
