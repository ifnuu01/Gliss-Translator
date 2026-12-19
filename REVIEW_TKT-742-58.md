# TKT-742-58 — Dynamic Model Picker, Provider UX Fixes, and v0.1.3 Bump

## 📌 Feature Overview
Menghapus seluruh nama model statis hardcoded dari preset provider dan mengimplementasikan **dynamic searchable model picker** di `SettingsView.tsx` yang terhubung langsung ke IPC command `list_provider_models` (kontrak backend `TKT-742-57`). Selain itu, tiket ini menyinkronkan penyimpanan API key per-provider pada mock bridge dan state parent, memastikan `Test Connection` menunggu flush edit model yang masih di-debounce, merelabel kontrol provider menjadi `"API Protocol"`, menambahkan placeholder auto-routing DeepL, serta menaikkan versi frontend & Tauri ke `0.1.3`.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `src/lib/types.ts` | Diubah | Menambahkan `ProviderModelInfo` dan `ProviderModelsResult`; mengosongkan default `aiProvider.endpoint` dan `aiProvider.model` di `createDefaultConfig()`. |
| `src/lib/providerPresets.ts` | Diubah | Menghapus field `model` dari `ProviderPreset` dan seluruh 8 entri `PROVIDER_PRESETS`; mengubah `deepl.endpoint` menjadi `""`; mengekspor helper `canListModelsWithoutApiKey(cfg)`. |
| `src/lib/ipc.ts` | Diubah | Mengekspor `listProviderModels()` (memanggil `invoke("list_provider_models")` di runtime Tauri dan menyediakan katalog realistis per-preset di mock mode, kosong untuk `gtx`/`deepl`). Memperbarui `MockBridgeState` dengan peta `apiKeys: Record<string, string>` per-provider pada `getConfig`, `saveConfig`, `setApiKey`, dan `clearApiKey`. |
| `src/views/SettingsView.tsx` | Diubah | Mengimplementasikan live searchable model picker (`settings-refresh-models-btn`, `settings-model-dropdown-toggle`, `settings-model-dropdown`, `settings-models-error`, `settings-model-stale-notice`, `settings-model-stale-switch-btn`), sequence counter `modelsReqSeq` untuk membuang respons async stale, `persistConfig` mengembalikan `Promise<AppConfig | null>` dan memanggil `props.onConfigChange`, `flushPendingAiSave()` async sebelum `testAiProvider`/`listProviderModels`/`setApiKey`/`clearApiKey`, auto-fetch saat mount / ganti preset / ganti protocol / simpan API key, penutupan dropdown via klik luar dan `Escape` pertama, relabel `"API Protocol"` dan opsi `"OpenAI-Compatible (Groq, DeepSeek, OpenRouter, OpenAI)"`, placeholder model generik `"Select or type a model ID"`, serta placeholder auto-routing DeepL. |
| `package.json` | Diubah | Bump `"version": "0.1.2"` → `"0.1.3"`. |
| `src-tauri/tauri.conf.json` | Diubah | Bump `"version": "0.1.2"` → `"0.1.3"`. |
| `src/lib/__tests__/providerPresets.test.ts` | Diubah | Memverifikasi 8 preset tanpa properti `model`, `deepl.endpoint === ""`, `detectActivePresetId`, `resolveProviderLabel`, dan `canListModelsWithoutApiKey` (termasuk hostname spoof `notopenrouter.ai` dan URL invalid). |
| `src/lib/__tests__/ipc.test.ts` | Diubah | Memverifikasi default `endpoint`/`model` kosong, isolasi `hasApiKey` per-provider di MockBridge, `listProviderModels()` mock & IPC `invoke("list_provider_models", undefined)`. |
| `src/views/__tests__/SettingsView.test.tsx` | Diubah | Memperbarui tes preset/label/DeepL serta menambah tes auto-fetch & auto-select saat ganti preset, auto-fetch setelah `handleSaveApiKey`, manual Refresh + error non-destruktif, pencarian & pemilihan dropdown, stale model notice + 1-click switch, flush debounce sebelum `Test Connection`, `Escape` berjenjang, dan discard respons out-of-order. |
| `src/views/__tests__/Updater.test.tsx` | Diubah | Memperbarui mock versi aplikasi dari `"0.1.2"` menjadi `"0.1.3"`. |
| `tickets/TKT-742-58-dynamic-model-picker-ux-and-v0-1-3-release/penjelasan.md` | Baru | Dokumentasi penyelesaian tiket. |
| `REVIEW_TKT-742-58.md` | Baru | Mirror dokumentasi review untuk TKT-742-58. |

Diff stat pada 10 file kode & konfigurasi:
```text
 package.json                              |   2 +-
 src-tauri/tauri.conf.json                 |   2 +-
 src/lib/__tests__/ipc.test.ts             |  76 ++++-
 src/lib/__tests__/providerPresets.test.ts | 107 +++++-
 src/lib/ipc.ts                            | 112 ++++++-
 src/lib/providerPresets.ts                |  36 +-
 src/lib/types.ts                          |  15 +-
 src/views/SettingsView.tsx                | 532 ++++++++++++++++++++++++++----
 src/views/__tests__/SettingsView.test.tsx | 314 +++++++++++++++++-
 src/views/__tests__/Updater.test.tsx      |   8 +-
 10 files changed, 1072 insertions(+), 132 deletions(-)
```

---

## 💡 Architectural Rationale ("The Why")
1. **Zero Hardcoded Model Names:** Nama model LLM berubah cepat; menghapus `model` dari preset dan default config menghilangkan risiko user terjebak pada model yang sudah deprecated/retired dan langsung mengambil katalog aktual dari provider.
2. **Stale Response Protection & Debounce Consistency:** Counter monotonik `modelsReqSeq` mencegah race condition saat pengguna berpindah preset secara cepat, sementara `pendingAiSavePromise` + `flushPendingAiSave()` async memastikan `testAiProvider()`, `listProviderModels()`, `setApiKey()`, dan `clearApiKey()` selalu membaca konfigurasi terbaru yang sudah tersimpan.
3. **Per-Provider `hasApiKey` Synchronization:** Mengembalikan `Promise<AppConfig | null>` dari `persistConfig()` dan memanggil `props.onConfigChange?.(cloneConfig(saved))` menjaga state parent (`App.tsx`) selalu selaras dengan status keyring per-provider dari backend.
4. **Non-Blocking Stale Model Handling:** Jika model tersimpan tidak ada di katalog live, UI menampilkan peringatan ringkas dengan tombol 1-klik ke model pertama tanpa memaksa menghapus ID custom pengguna.
5. **UX & Accessibility Compatibility:** Label visual diperjelas menjadi `"API Protocol"` dan opsi `"OpenAI-Compatible (Groq, DeepSeek, OpenRouter, OpenAI)"`, namun `aria-label="Translation Engine"` tetap dipertahankan. Penekanan `Escape` menutup dropdown model terlebih dahulu sebelum menavigasi kembali dari Settings.

---

## 🧪 Testing & Verification Evidence

### 1. Typecheck (`npm run typecheck`)
```text
> gliss@0.1.3 typecheck
> tsc --noEmit

TYPECHECK_EXIT=0
```

### 2. Unit & Integration Tests (`npm test`)
```text
> gliss@0.1.3 test
> vitest run

 RUN  v3.2.7 C:/Users/rivol/orca/workspaces/Translate/tkt-742-58

 ✓ src/lib/__tests__/languages.test.ts (2 tests) 8ms
 ✓ src/lib/__tests__/shortcuts.test.ts (3 tests) 8ms
 ✓ src/lib/__tests__/providerPresets.test.ts (4 tests) 15ms
 ✓ src/lib/__tests__/ipc.test.ts (10 tests) 26ms
 ✓ src/components/__tests__/primitives.test.tsx (3 tests) 157ms
 ✓ src/views/__tests__/Updater.test.tsx (9 tests) 645ms
 ✓ src/views/__tests__/SettingsView.test.tsx (11 tests) 1027ms
 ✓ src/views/__tests__/TranslateView.test.tsx (22 tests) 956ms
 ✓ src/__tests__/App.integration.test.tsx (9 tests) 1144ms
   ✓ Gliss App E2E Integration > navigates cleanly across Translate, Wordbook, and Settings with 100% English chrome  451ms
 ✓ src/views/__tests__/WordbookView.test.tsx (21 tests) 2041ms
   ✓ WordbookView > streams 60 words via 25-item infinite scroll with skeletons, zero pagination buttons, and below-fold wb-row-deferred  348ms

 Test Files  10 passed (10)
      Tests  94 passed (94)
   Duration  8.93s (transform 7.74s, setup 0ms, collect 20.25s, tests 6.03s, environment 28.14s, prepare 5.60s)

TEST_EXIT=0
```
*(Catatan: stderr `Not implemented: navigation (except hash changes)` di `WordbookView.test.tsx` adalah perilaku bawaan jsdom yang sudah ada sebelumnya dan seluruh 21 test tetap lulus.)*

### 3. Production Build (`npm run build`)
```text
> gliss@0.1.3 build
> vite build

vite v6.4.6 building for production...
transforming...
✓ 36 modules transformed.
rendering chunks...
computing gzip size...
dist/index.html                    0.45 kB │ gzip:  0.30 kB
dist/assets/index-BykdZmdV.css    42.80 kB │ gzip:  9.25 kB
dist/assets/dist-js-C3pM6HeT.js    0.18 kB │ gzip:  0.15 kB
dist/assets/image-DORhYjwn.js      0.61 kB │ gzip:  0.32 kB
dist/assets/dist-js-jiKJZq3l.js    1.14 kB │ gzip:  0.51 kB
dist/assets/event-a28ioMao.js      1.38 kB │ gzip:  0.67 kB
dist/assets/app-sTq7wBuq.js        1.42 kB │ gzip:  0.57 kB
dist/assets/window-BTa8eov5.js    13.08 kB │ gzip:  3.17 kB
dist/assets/index-hJiesCWO.js    188.50 kB │ gzip: 54.98 kB
✓ built in 2.32s
BUILD_EXIT=0
```

---

## 🛡️ Security & Breaking Changes Check
- **Strict File Boundary:** Tidak ada perubahan pada file `.rs`, `Cargo.toml`, `Cargo.lock`, maupun `package-lock.json`. Zero overlap dengan `TKT-742-57`.
- **Credential Hygiene:** `apiKey` tetap dikosongkan pada setiap payload `saveConfig`, tidak pernah dicetak ke log, dan status `hasApiKey` diisolasi per-provider di mock maupun sync dari backend.
- **URL Validation on Keyless Fetch:** `canListModelsWithoutApiKey` menggunakan `new URL(...)` dan pencocokan hostname eksak/subdomain (`.openrouter.ai`), sehingga hostname seperti `notopenrouter.ai` ditolak.
- **Breaking Changes Note:** Field `model` dihapus dari interface `ProviderPreset` (hanya dipakai internal di `providerPresets.ts` dan `SettingsView.tsx`). Tidak ada breaking change pada API publik komponen atau `aria-label` aksesibilitas.
- **English Chrome Verification:** Seluruh teks UI baru menggunakan bahasa Inggris tanpa em-dash (`\u2014`) dan lulus tes integrasi `App.integration.test.tsx`.
