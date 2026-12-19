# TKT-742-56 — Align `@tauri-apps/api` and `@tauri-apps/cli` to `2.13.x`

## 📌 Feature Overview
Menyelaraskan dependensi NPM Tauri (`@tauri-apps/api` dan `@tauri-apps/cli`) dari `2.12.x` ke `2.13.x` agar cocok dengan major/minor crate Rust `tauri` (`2.13.1`) di `Cargo.lock`. Perubahan ini mengatasi kegagalan `tauri build` pada GitHub Actions release build `v0.1.2` (run `50471615977`) yang sebelumnya gagal karena mismatch `tauri (v2.13.1) : @tauri-apps/api (v2.12.5)`.

---

## 🔍 Changes Breakdown

| File | Aksi | Ringkasan Perubahan |
|------|------|---------------------|
| `package.json` | Diubah | Memperbarui `@tauri-apps/api` (`^2.0.0` → `^2.13.0`) di `dependencies` dan `@tauri-apps/cli` (`^2.0.0` → `^2.13.1`) di `devDependencies`. |
| `package-lock.json` | Diubah | Mengunci `@tauri-apps/api` (`2.12.5` → `2.13.0`), `@tauri-apps/cli` (`2.12.6` → `2.13.1`), dan seluruh 11 optional binary lintas platform `@tauri-apps/cli-*` ke `2.13.1`. |
| `tickets/TKT-742-56-align-tauri-npm-versions/penjelasan.md` | Baru | Dokumentasi penyelesaian tiket (fitur, perubahan, alasan arsitektur, bukti verifikasi, dan pemeriksaan keamanan). |
| `REVIEW_TKT-742-56.md` | Baru | Mirror dokumentasi review untuk TKT-742-56. |

Diff stat pada file dependensi:
```text
 package-lock.json | 104 +++++++++++++++++++++++++++---------------------------
 package.json      |   4 +--
 2 files changed, 54 insertions(+), 54 deletions(-)
```

---

## 💡 Architectural Rationale ("The Why")
1. **Memenuhi Pemeriksaan Versi Tauri CLI:** Saat `tauri build` berjalan, Tauri memvalidasi bahwa rilis major/minor `@tauri-apps/api` sejajar dengan crate `tauri` di `Cargo.lock` (`2.13.1`).
2. **Menjaga Plugin & Runner Lintas Platform Tetap Sinkron:** `@tauri-apps/plugin-process` (`2.4.0`) dan `@tauri-apps/plugin-updater` (`2.14.1`) tidak diubah karena sudah cocok dengan `Cargo.lock`, sementara 11 optional dependencies `@tauri-apps/cli-*` ikut diperbarui ke `2.13.1` sehingga `npm ci` di runner Linux, macOS, dan Windows tetap valid.
3. **Minimal Blast Radius:** Hanya `package.json` dan `package-lock.json` yang berubah; tidak ada modifikasi pada file `.rs`, `Cargo.toml`, `Cargo.lock`, maupun `src/`.

---

## 🧪 Testing & Verification Evidence

### 1. Audit Versi `package-lock.json` vs `Cargo.lock`
```text
node_modules/@tauri-apps/api 2.13.0
node_modules/@tauri-apps/cli 2.13.1
node_modules/@tauri-apps/plugin-process 2.4.0
node_modules/@tauri-apps/plugin-updater 2.14.1
cli optionalDeps: 11
  @tauri-apps/cli-darwin-arm64 opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-darwin-x64 opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-linux-arm-gnueabihf opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-linux-arm64-gnu opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-linux-arm64-musl opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-linux-riscv64-gnu opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-linux-x64-gnu opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-linux-x64-musl opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-win32-arm64-msvc opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-win32-ia32-msvc opt= 2.13.1 lock= 2.13.1
  @tauri-apps/cli-win32-x64-msvc opt= 2.13.1 lock= 2.13.1
```
Perbandingan dengan `Cargo.lock`:
- `tauri`: `2.13.1` ↔ `@tauri-apps/api`: `2.13.0`, `@tauri-apps/cli`: `2.13.1`
- `tauri-plugin-process`: `2.4.0` ↔ `@tauri-apps/plugin-process`: `2.4.0`
- `tauri-plugin-updater`: `2.14.1` ↔ `@tauri-apps/plugin-updater`: `2.14.1`

### 2. Typecheck (`npm run typecheck`)
```text
> gliss@0.1.2 typecheck
> tsc --noEmit

EXIT=0
```

### 3. Unit & Integration Tests (`npm test`)
```text
> gliss@0.1.2 test
> vitest run

 RUN  v3.2.7 C:/Users/rivol/orca/workspaces/Translate/tkt-742-56-align-tauri-npm-versions

 Test Files  10 passed (10)
      Tests  87 passed (87)
   Duration  7.31s

EXIT=0
```
*(Catatan: stderr `Not implemented: navigation (except hash changes)` pada `WordbookView.test.tsx` adalah perilaku bawaan jsdom yang sudah ada sebelumnya dan seluruh 21 test tetap lulus.)*

### 4. Production Build (`npm run build`)
```text
> gliss@0.1.2 build
> vite build

vite v6.4.6 building for production...
transforming...
✓ 36 modules transformed.
dist/index.html                    0.45 kB │ gzip:  0.30 kB
dist/assets/index-CZ93uOg-.css    42.38 kB │ gzip:  9.17 kB
dist/assets/dist-js-BEyfMBen.js    0.18 kB │ gzip:  0.15 kB
dist/assets/image-Blx9WDh5.js      0.61 kB │ gzip:  0.32 kB
dist/assets/dist-js-CEKC0zTq.js    1.14 kB │ gzip:  0.51 kB
dist/assets/event-Boh6dD01.js      1.38 kB │ gzip:  0.67 kB
dist/assets/app-DNI1WldA.js        1.63 kB │ gzip:  0.63 kB
dist/assets/window-DE7cOcwf.js    13.33 kB │ gzip:  3.24 kB
dist/assets/index-2eVUcc1c.js    180.11 kB │ gzip: 52.52 kB
✓ built in 2.25s

EXIT=0
```

---

## 🛡️ Security & Breaking Changes Check
- **Zero Forbidden File Changes:** Tidak ada perubahan pada file `.rs`, `Cargo.toml`, `Cargo.lock`, maupun direktori `src/`.
- **Zero Breaking Changes pada Kode Frontend:** Seluruh typecheck, 87 unit/integration test, dan Vite production build lulus tanpa perubahan kode aplikasi.
- **Lockfile Audit & Warnings:** `npm install` melaporkan 3 kerentanan transitif yang sudah ada sebelumnya (`1 moderate, 2 critical`); tidak dijalankan `npm audit fix --force` agar blast radius tetap terkendali pada penyelarasan versi Tauri. Selain itu `esbuild@0.25.12` memunculkan peringatan standar `allowScripts` dari npm v11.
- **Pending Verification:** Validasi end-to-end `tauri build` lintas platform dilakukan saat release workflow GitHub Actions berikutnya dijalankan setelah branch di-merge.
