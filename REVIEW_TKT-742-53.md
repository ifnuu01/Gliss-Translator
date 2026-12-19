# TKT-742-53 — DeepL Provider, LLM Structured Lexicon, Smart Fallback & `test_ai_provider`

## 📌 Feature Overview
Mengintegrasikan provider terjemahan **DeepL** (Free `:fx` & Pro endpoint, kontrol `formality`, mapping bahasa lengkap, bounded JSON read, retry backoff transien, dan redaksi secret via `SecretString`), menambahkan **structured JSON lexicon** untuk query kata pendek (1–4 kata) pada provider LLM (`Gemini`, `OpenAI-compatible`, `Ollama`) dengan prompt kalimat/paragraf yang lebih idiomatik serta sadar `custom_glossary`, menerapkan **Smart Auto-Fallback** ke Google GTX ketika provider non-GTX gagal (`fallbackToGtx == true`), serta menyediakan command Tauri **`test_ai_provider`** untuk menguji koneksi provider aktif secara langsung tanpa fallback.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `crates/gliss-core/src/config.rs` | Diubah | Menambahkan varian `TranslationProvider::Deepl` (serialized `"deepl"`), field `AiProviderConfig.fallback_to_gtx: bool` (default `true`, wire key `"fallbackToGtx"`), update `Debug` & `redacted()` untuk menjaga `fallback_to_gtx`, serta helper `provider_display_label(&AiProviderConfig)` yang mengenali host `groq.com`, `deepseek.com`, `openrouter.ai`, `openai.com` (dengan domain-boundary check agar suffix seperti `evilgroq.com` tidak salah cocok). Menambah unit test wire JSON & host inference. |
| `crates/gliss-core/src/models/translate.rs` | Diubah | Menambahkan `provider_used: Option<String>` (`"providerUsed"`, omitted bila `None`) dan `used_fallback: bool` (`"usedFallback"`, omitted bila `false`) pada `TranslateResponse`. Menambahkan DTO `ProviderTestResult` (`providerLabel`, `model`, `latencyMs`, `sampleOutput`) dan unit test roundtrip camelCase. |
| `crates/gliss-core/src/ipc.rs` | Diubah | Me-re-export `ProviderTestResult` di facade publik `gliss_core::ipc`. |
| `crates/gliss-core/src/translator/deepl_client.rs` | Baru | Implementasi `DeeplClient`: auto-detect Free (`:fx` → `https://api-free.deepl.com/v2/translate`) vs Pro (`https://api.deepl.com/v2/translate`), validasi endpoint kustom + append `/v2/translate`, auth header `Authorization: DeepL-Auth-Key <secret>` memakai `SecretString` (redacted di `Debug`/log), mapping bahasa sumber/target lengkap + reverse mapping `detected_source_language`, `formality` (`prefer_more`/`prefer_less`) khusus target yang didukung (`DE`, `FR`, `IT`, `ES`, `NL`, `PL`, `PT-BR`, `PT-PT`, `JA`, `RU`), chunking `MAX_CHUNK_CHARS`, `read_json_bounded` (2 MiB), dan retry backoff 200ms→400ms untuk 429/5xx/timeout/connect. Lengkap dengan unit test & mock `TcpListener`. |
| `crates/gliss-core/src/translator/llm_client.rs` | Diubah | Menambahkan `LlmTranslateParams`, `LlmClient::translate_rich`, `build_system_prompt_with_glossary` (idiomatik/natural, menjaga `<__GL_0__>` & paragraf, menyisipkan hingga 25 aturan `custom_glossary`), `build_lexicon_system_prompt` (meminta JSON `{ translation, phonetic, partOfSpeech, definition, synonyms, example, detectedSourceLang }`), `strip_markdown_json_fence`, dan `parse_lexicon_output` (tahan `"synonyms": null`, strip markdown fence ```` ```json ````, fallback mulus ke plain-text tanpa error). Menangani `TranslationProvider::Deepl` secara exhaustive. Menambah unit test lexicon, fence stripping, prose fallback, glossary prompt, dan mock `TcpListener`. |
| `crates/gliss-core/src/translator/mod.rs` | Diubah | Mengekspor `deepl_client`, berbagi **satu `reqwest::Client`** di antara `GtxClient`, `DeeplClient`, dan `LlmClient` di `TranslatorService::build`, memperbarui `provider_cache_tag` secara exhaustive, menambahkan `should_fallback_to_gtx` (tidak pernah fallback pada `Cancelled`, `EmptyInput`, atau `InvalidInput`), `translate_with_fallback_runners`, `run_provider_with_optional_fallback`, `run_provider_direct`, serta `test_provider` (uji `"Hello, world!"` `en`→`id` **tanpa fallback GTX** dan tanpa cache, mengukur `latency_ms` via `std::time::Instant`). Menambah unit test smart fallback (aktif, nonaktif, `Cancelled`, cache isolation) dan `test_provider`. |
| `crates/gliss-core/src/state.rs` | Diubah | Menambahkan `AppState::test_ai_provider(&self) -> Result<ProviderTestResult, GlissError>` (snapshot config diambil dan lock dilepas sebelum `.await`). Menambah unit test bahwa DeepL dengan key kosong gagal jelas dengan `ErrorCode::Config` walau `fallback_to_gtx == true`. |
| `src-tauri/src/commands/config.rs` | Diubah | Menambahkan Tauri command `pub async fn test_ai_provider(state: State<'_, AppState>) -> Result<ProviderTestResult, GlissError>`. |
| `src-tauri/src/lib.rs` | Diubah | Mendaftarkan `commands::config::test_ai_provider` pada `tauri::generate_handler!`. |
| `src-native/src/views/settings.rs` | Diubah | Memperbarui `ProviderChoice`, `PROVIDER_CHOICES` (`[ProviderChoice; 5]`), `endpoint_placeholder`, `model_placeholder`, dan `api_key_placeholder` secara exhaustive tanpa `_ =>` untuk menambahkan `DeepL`. Memperbarui unit test. |
| `src-native/src/app.rs` | Diubah | Memperbarui assertion unit test `provider_choices_cover_all_variants_without_edition_switcher` agar mencantumkan `"DeepL"`. |

---

## 💡 Architectural Rationale ("The Why" — Rust Notes)
1. **Satu `reqwest::Client` bersama (`GtxClient`, `DeeplClient`, `LlmClient`):** `TranslatorService::build` membuat satu `reqwest::Client` (`native-tls`, connect timeout 4s, request timeout 8s, pool idle 10s, keepalive 15s) lalu meng-clone handle murah (`Arc` internal) ke ketiga klien, sehingga TLS session dan connection pool dipakai ulang tanpa overhead koneksi baru per request.
2. **Isolasi cache saat Smart Fallback:** `translate_with_fallback_runners` menjalankan fallback GTX dengan `AiProviderConfig { provider: TranslationProvider::Gtx, ..default }` agar hasil fallback tidak mencemari cache key provider utama dan tetap mendapat post-cache tone styling GTX untuk Bahasa Inggris.
3. **Lock dilepas sebelum `.await`:** `AppState::test_ai_provider` memanggil `self.config_snapshot()` (mengambil & melepaskan `MutexGuard` secara sinkron) sebelum memanggil `self.translator().test_provider(...).await`, sehingga tidak ada guard yang ditahan melewati titik suspend.
4. **Konversi numerik aman & tanpa `unwrap`/`expect` di produksi:** `delay_ms` dan `latency_ms` dikonversi dengan `u64::try_from(...).unwrap_or(u64::MAX)` alih-alih `as u64`. Seluruh `match` pada `TranslationProvider` bersifat exhaustive tanpa `_ =>`.
5. **Tahan terhadap output LLM yang tidak sempurna:** Pada `LlmLexiconPayload`, field `synonyms` memakai `Option<Vec<String>>` supaya `"synonyms": null` dari model lokal tidak menggagalkan deserialisasi JSON; bila respons tetap bukan JSON valid, `parse_lexicon_output` mengembalikan teks mentah sebagai `translated_text` tanpa error.
6. **Tidak mengubah retry 429 pada `LlmClient`:** `DeeplClient` me-retry 429/5xx/timeout/connect sesuai spesifikasi tiket, sementara `LlmClient` mempertahankan perilaku sebelumnya (tidak me-retry 429) sesuai test regresi `retries_transient_5xx_and_does_not_retry_4xx`.

---

## 🧪 Testing & Verification Evidence

### 1. Formatting & Clippy
```text
cargo fmt --all; cargo fmt --all -- --check   -> EXIT 0
cargo clippy --workspace --all-targets -- -D warnings -> EXIT 0 (0 warnings)
cargo clippy -p gliss-native --all-targets -- -D warnings -> EXIT 0 (0 warnings)
```

### 2. Unit & Integration Tests
```text
cargo test -p gliss-core
test result: ok. 232 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.12s
Doc-tests: ok. 0 passed; 0 failed

cargo test -p gliss-native
test result: ok. 33 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.12s

cargo test -p gliss
test result: ok. 13 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
Doc-tests: ok. 0 passed; 0 failed
```
Catatan: `cargo test -p gliss` memunculkan 1 pesan linker mingw bawaan repo (`#[warn(linker_messages)]`: `.rsrc merge failure: multiple non-default manifests`), bukan dari perubahan tiket ini.

### 3. Cakupan Test Baru
- `config.rs`: `deepl_provider_serializes_kebab_case_and_defaults_fallback_to_gtx`, `provider_display_label_infers_openai_compatible_hosts`, dan verifikasi `fallbackToGtx` pada `public_view_clears_api_key_and_preserves_has_api_key` + migrasi config legacy.
- `models/translate.rs`: `provider_test_result_serializes_camel_case_and_round_trips` dan verifikasi `providerUsed`/`usedFallback` pada `translate_response_omits_absent_optionals`.
- `translator/deepl_client.rs`: free vs pro URL + custom endpoint + scheme/injection rejection, empty key → `ErrorCode::Config`, secret redaction di `Debug`, full source/target/reverse language & formality mapping, retry backoff 200ms→400ms, mock server `DeepL-Auth-Key` + retry 429/503 + no retry 403/456 + reject >2 MiB.
- `translator/llm_client.rs`: `parses_structured_lexicon_json_markdown_fences_and_plain_text_fallback`, `sentence_prompt_includes_idiomatic_instruction_and_glossary`, `translate_rich_uses_lexicon_mode_for_short_words_and_idiomatic_mode_for_sentences`.
- `translator/mod.rs`: `smart_fallback_runs_when_enabled_skips_when_disabled_and_never_on_cancel`, `test_provider_never_falls_back_and_measures_latency`.
- `state.rs`: `app_state_test_ai_provider_uses_active_config_without_fallback`.

---

## 🛡️ Security & Breaking Changes Check
- **Zero Secret Leak:** Key DeepL dibungkus `SecretString`, `Debug` hanya mencetak `[REDACTED]`/`Secret(...)`, header `Authorization: DeepL-Auth-Key ...` tidak pernah dicatat di `tracing::*`, dan `config.json` tetap bebas plaintext secret.
- **SSRF / URL Injection Hardening:** Endpoint kustom DeepL menolak skema non-`http`/`https`, whitespace/control char, embedded credentials, query string, dan fragment.
- **Bounded Response Body:** `DeeplClient` memakai `read_json_bounded(..., MAX_HTTP_RESPONSE_BYTES)` (2 MiB).
- **Blast Radius Clean:** Tidak ada perubahan pada `src/*` (frontend), `.github/workflows/release.yml`, maupun dependensi `Cargo.toml`.
- **Backward Compatibility:** `TranslateResponse` menambahkan field optional dengan `#[serde(default, skip_serializing_if = ...)]` dan `AiProviderConfig.fallback_to_gtx` memiliki default `true`, sehingga payload/config lama tetap ter-deserialize mulus.

---

## 🔎 Gap-Finding & Saran Lanjutan
1. **Shared `reqwest::Client`:** Terkonfirmasi — `GtxClient`, `DeeplClient`, dan `LlmClient` kini berbagi satu `reqwest::Client` yang dibuat di `TranslatorService::build`.
2. **Per-provider API key di OS keyring:** Saat ini seluruh provider non-GTX masih berbagi satu account keyring `AI_API_KEY_ACCOUNT`; pengguna yang berpindah antara DeepL dan Gemini perlu menempel ulang key. Tiket lanjutan dapat menyimpan key per provider (`deepl_api_key`, `gemini_api_key`, `openai_api_key`).
3. **SSE Streaming untuk LLM:** Untuk paragraf panjang pada Groq/DeepSeek/Gemini/Ollama, menambahkan endpoint streaming SSE akan menurunkan perceived latency secara signifikan dibanding menunggu respons penuh.
4. **DeepL Glossary v2 API:** Memanfaatkan endpoint glossary resmi DeepL ketika `custom_glossary` diisi dapat meningkatkan akurasi istilah teknis pada DeepL setara prompt LLM.
5. **Menjaga UI `src-native`:** `src-native/src/views/settings.rs` baru menambahkan pilihan `DeepL` dan placeholder; toggle `Fallback to Google GTX` dan tombol `Test Provider` di shell native dapat ditambahkan sebagai follow-up terpisah (shell WebView Tauri dikerjakan paralel di `TKT-742-54`).
