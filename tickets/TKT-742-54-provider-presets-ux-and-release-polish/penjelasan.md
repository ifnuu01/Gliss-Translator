# TKT-742-54 — 1-Click Provider Presets, Test Connection, Provider Badge & Release Workflow Polish

## 📌 Feature Overview
Menambahkan katalog **8 preset provider 1-klik** (`DeepL`, `Groq`, `Gemini`, `DeepSeek`, `OpenRouter`, `OpenAI`, `Ollama`, `Google GTX`), opsi **DeepL** beserta penyembunyian otomatis input `Model` dan catatan kunci `:fx`, toggle **Auto-fallback to Google GTX** (`fallbackToGtx`), tombol **Test Connection** dengan proteksi double-click dan tampilan latensi/sampel output, badge halus `translate-provider-badge` di `TranslateView.tsx` (termasuk status `GTX (fallback)`), serta pembaruan `.github/workflows/release.yml` agar release dipublikasikan langsung (`releaseDraft: false`) sehingga endpoint auto-updater `/releases/latest/download/latest.json` aktif otomatis.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `src/lib/types.ts` | Diubah | Menambahkan `"deepl"` pada `TranslationProvider`, field opsional `providerUsed?: string` dan `usedFallback?: boolean` pada `TranslateResponse`, `fallbackToGtx?: boolean` pada `AiProviderConfig` (default `true` di `createDefaultConfig()`), serta interface `ProviderTestResult`. |
| `src/lib/providerPresets.ts` | Baru | Mendefinisikan `PROVIDER_PRESETS` (8 preset berurutan: DeepL, Groq, Gemini, DeepSeek, OpenRouter, OpenAI, Ollama, Google GTX), `detectActivePresetId(cfg)` dengan normalisasi trailing slash & endpoint resmi alternatif, serta `resolveProviderLabel(cfg)`. |
| `src/lib/ipc.ts` | Diubah | Menambahkan helper `testAiProvider(): Promise<ProviderTestResult>` (IPC `test_ai_provider` di Tauri + mock realistis di mode browser/Vitest), mempertahankan `fallbackToGtx` default `true` pada MockBridge `saveConfig`, dan menyertakan `providerUsed` / `usedFallback: false` pada respons mock `buildMockTranslation`. |
| `src/views/SettingsView.tsx` | Diubah | Menambahkan grid 1-klik **Quick Presets** monokrom dengan `aria-pressed` (tanpa menghapus `hasApiKey`), opsi dropdown `"deepl"` (`DeepL`), menyembunyikan input `Model` & menampilkan catatan `:fx` untuk DeepL, menambahkan switch **Auto-fallback to Google GTX**, serta panel **Test Connection** dengan state loading/disabled, pesan sukses `Connected to <providerLabel> in <latencyMs>ms — "<sampleOutput>"`, dan penanganan error ramah. |
| `src/views/TranslateView.tsx` | Diubah | Menambahkan state `providerUsed` & `usedFallback` (di-reset pada empty input, error, dan Clear) dan menampilkan badge halus `data-testid="translate-provider-badge"` di sebelah target language pill (atau `GTX (fallback)` saat `usedFallback === true`). |
| `.github/workflows/release.yml` | Diubah | Menambahkan `components: clippy` pada toolchain Rust, menjalankan `cargo test -p gliss-core` dan `cargo clippy --workspace --all-targets -- -D warnings` sebelum build, mengubah `releaseDraft: false`, dan memperbarui `releaseBody` dengan ringkasan fitur v0.1.2 serta tautan installer/updater. |
| `src/lib/__tests__/providerPresets.test.ts` | Baru | 3 test untuk seluruh metadata 8 preset, `detectActivePresetId` (termasuk trailing slash & endpoint alternatif resmi), serta endpoint kustom (`null`) dan label fallback. |
| `src/lib/__tests__/ipc.test.ts` | Diubah | Menambahkan test MockBridge & Tauri IPC untuk `testAiProvider()`, default & persistensi `fallbackToGtx`, serta `providerUsed` / `usedFallback` pada `translateText`. |
| `src/views/__tests__/SettingsView.test.tsx` | Diubah | Menambahkan 3 test untuk 8 chip preset + opsi `DeepL`, klik `Groq`/`DeepL` tanpa menghapus `hasApiKey` & penyembunyian `Model` untuk DeepL, endpoint kustom yang melepas highlight, toggle `Auto-fallback to Google GTX`, dan guard double-click/sukses/error `Test Connection`. |
| `src/views/__tests__/TranslateView.test.tsx` | Diubah | Menambahkan test `translate-provider-badge` untuk respons provider normal (`DeepL`), fallback (`GTX (fallback)`), reset saat Clear, dan tanpa badge bila `providerUsed` tidak tersedia. |

Diff stat sebelum penambahan file dokumentasi: `8 files changed, 643 insertions(+), 40 deletions(-)` (+ 2 file baru `src/lib/providerPresets.ts` dan `src/lib/__tests__/providerPresets.test.ts`).

---

## 💡 Architectural Rationale ("The Why")
1. **Token CSS Monokrom Eksisting:** Seluruh chip **Quick Presets** dan `translate-provider-badge` memakai token CSS yang sudah ada (`--chip-active-bg`, `--chip-active-text`, `--capsule-bg`, `--chip-idle-border`, `--pane-border`, `--text-primary`, `--text-muted`, `--row-hover`), sehingga kontras tetap tajam pada tema **Smoked Glass Dark** maupun **Daylight Glass Light** tanpa menambah class CSS baru atau dependensi eksternal.
2. **Keamanan Kredensial Saat Ganti Preset:** `handleApplyPreset` hanya memanggil `updateAiProvider({ provider, endpoint, model })` dan tidak pernah memanggil `clearApiKey()` atau mengosongkan `hasApiKey`, sehingga kunci tersimpan di Windows Credential Manager tetap utuh.
3. **Flush Debounce Sebelum `Test Connection`:** Jika user baru saja mengubah `endpoint`/`model` (yang di-debounce 250ms) lalu langsung menekan **Test Connection**, `handleTestConnection` mengosongkan timer debounce dan meng-`await persistConfig(...)` terlebih dahulu agar backend selalu menguji konfigurasi terbaru.
4. **Tanpa Em-Dash di Chrome Statis:** `src/__tests__/App.integration.test.tsx` memverifikasi bahwa UI statis `SettingsView` tidak mengandung karakter `\u2014`. Seluruh label statis bebas em-dash; em-dash hanya muncul secara dinamis pada pesan sukses `Test Connection` sesuai kontrak Acceptance Criteria #2.
5. **Integrasi CI Release:** Dengan `releaseDraft: false` dan `cargo clippy --workspace --all-targets -- -D warnings`, setiap release tag `v*` akan tervalidasi ketat dan langsung tersedia sebagai `Latest` sehingga endpoint updater `/releases/latest/download/latest.json` aktif seketika.

---

## 🧪 Testing & Verification Evidence

### 1. Frontend Quality Gates (`npm run typecheck`, `npm test`, `npm run build`)
```text
> gliss@0.1.2 typecheck
> tsc --noEmit
(exit code 0)

> gliss@0.1.2 test
> vitest run
 Test Files  10 passed (10)
      Tests  87 passed (87)
   Duration  26.51s
(exit code 0)

> gliss@0.1.2 build
> vite build
✓ 36 modules transformed.
dist/index.html                    0.45 kB │ gzip:  0.30 kB
dist/assets/index-CZ93uOg-.css    42.38 kB │ gzip:  9.17 kB
dist/assets/index-DdOTlRhJ.js    180.11 kB │ gzip: 52.52 kB
✓ built in 8.55s
(exit code 0)
```
Ringkasan suite Vitest:
- `src/lib/__tests__/providerPresets.test.ts` (3 tests) — passed
- `src/lib/__tests__/shortcuts.test.ts` (3 tests) — passed
- `src/lib/__tests__/languages.test.ts` (2 tests) — passed
- `src/lib/__tests__/ipc.test.ts` (9 tests) — passed
- `src/components/__tests__/primitives.test.tsx` (3 tests) — passed
- `src/views/__tests__/SettingsView.test.tsx` (6 tests) — passed
- `src/views/__tests__/Updater.test.tsx` (9 tests) — passed
- `src/views/__tests__/TranslateView.test.tsx` (22 tests) — passed
- `src/__tests__/App.integration.test.tsx` (9 tests) — passed
- `src/views/__tests__/WordbookView.test.tsx` (21 tests) — passed

### 2. Static & Scope Audit (`git status --short`)
- `0` perubahan pada file `.rs`, `Cargo.toml`, `Cargo.lock`, `package.json`, atau `package-lock.json`.
- `0` dependensi npm baru ditambahkan (`npm ci` hanya menginstal `node_modules` dari `package-lock.json` yang sudah ada).

---

## 🛡️ Security & Breaking Changes Check
- **Isolasi API Key:** Frontend tidak pernah mengirim atau menyimpan plaintext API key di `AppConfig`; seluruh mutasi preset hanya mengirim `apiKey: ""`.
- **Backward Compatibility:** `fallbackToGtx`, `providerUsed`, dan `usedFallback` bersifat opsional di TypeScript, sehingga kompatibel penuh dengan respons backend lama maupun baru selama integrasi paralel dengan `TKT-742-53`.
- **Catatan / Gap-Finding untuk Follow-Up:**
  1. `TranslateView.tsx` menampilkan `translate-provider-badge` di baris bawah pane output di samping `tgt-lang-pill-btn` dengan `flex-wrap`; pada lebar jendela minimum (`500px`), badge dapat turun ke baris kedua bila nama bahasa target panjang. Aman secara layout (tidak terpotong/overlap), namun dapat dipantau saat QA visual desktop.
  2. `SettingsView.tsx` sudah memiliki stderr non-fatal di `WordbookView.test.tsx` (`Not implemented: navigation` dari jsdom) yang bersifat pre-existing dan di luar scope tiket ini.
  3. Setelah `TKT-742-53` dan `TKT-742-51` di-merge bersama ke `main`, pastikan `cargo clippy --workspace --all-targets -- -D warnings` di CI Windows lolos bersih (termasuk `src-tauri/build.rs` dan `src-tauri/src/main.rs` yang sebelumnya dicatat di `REVIEW_TKT-742-52.md`).
  4. `handleApplyPreset` saat berpindah ke `openai-compatible` preset dengan `hasApiKey: true` mempertahankan status key tersimpan; sebagai UX follow-up opsional, tooltip/catatan dapat mengingatkan pengguna jika mereka berpindah vendor (mis. dari OpenAI ke Groq) agar mengganti API key yang sesuai.
