# Penjelasan Implementasi: TKT-742-21

## Feature Overview
Menyusun dokumentasi root proyek open-source (`README.md` + `LICENSE` MIT) serta membangun landing page mandiri di `website/` yang terinspirasi langsung oleh estetika minimal `sokudo.dev`, disesuaikan sepenuhnya untuk proyek open-source Windows 11 **Glossa** tanpa bagian harga/pricing.

## Changes Breakdown
- `LICENSE` (root): Lisensi MIT standar atas nama `ifnuu01` (2026).
- `README.md` (root):
  - Branding mark `design-refs/glossa-logo.svg`, ringkasan produk, fitur inti (`Unified Bidirectional Split-Card`, `Tech-Safe Code Shield`, `Selection Mini-Capsule`, `Magnetic Edge Dock`, `Offline Snap OCR`, `Lifelong Local Wordbook`), tabel shortcut, daftar engine terjemahan (Google GTX default + MyMemory fallback + BYOK OpenAI-Compatible / Gemini / Ollama), jaminan privasi (`SetWinEventHook`, `RegisterHotKey`, zero tracking, copy-only, `TrySuspend`), arsitektur dual-edition (`crates/glossa-core`, `src/` + `src-tauri/` primary, `src-native/` experimental on hold), instruksi unduh & build dari source, cara pratinjau landing page (`website/`), perintah verifikasi, dan struktur direktori.
- `website/favicon.svg`, `website/index.html`, `website/styles.css`, `website/app.js`:
  - **Navbar 3-Zona gaya Sokudo**: logo polos `Glossa` di kiri, kapsul kaca `.navbar-glass` terpusat (`Features`, `Workflow`, `Download`) dengan corner specular shine (`mask-composite: exclude`), serta tombol pill biru likuid `.liquid-cta` kanan berikon **GitHub** (`https://github.com/ifnuu01/Glossa-`).
  - **5 Bagian Bersih Tanpa Slop**:
    1. **Hero** (`#hero`): headline tipografi bersih, CTA `Download for Windows 11`, dan pratinjau interaktif Split Card `EN <-> ID` (`Swap`, `Casual | Formal`, `Tech-Safe`, `Copy Translation`, `Save to Wordbook`).
    2. **Engines Strip** (`#engines`): marquee horizontal dengan fade tepi, kontrol `Pause motion` (WCAG 2.2.2), dan grid statis otomatis pada `prefers-reduced-motion: reduce`.
    3. **Features** (`#features`): grid 3x2 kartu kaca gelap seragam untuk 6 kapabilitas inti Glossa.
    4. **Workflow** (`#workflow`): 4 kartu langkah dengan angka gradien besar `.step-number-gradient` (`1`..`4`) di sudut kanan bawah.
    5. **Open Source Download** (`#download`) + **Footer**: tanpa bagian pricing, dilengkapi tombol rilis GitHub, baris perintah `git clone ... && npm run tauri build` dengan tombol `Copy`, serta footer `Glossa` watermark raksasa bergradien pudar.
- `tickets/TKT-742-21-readme-and-sokudo-landing-page/screenshots/*.png`: 3 tangkapan layar verifikasi visual `1x DPI` (`1440x900`, `1440x3200`, `520x900`).

> Catatan worktree: Daemon desktop Orca (`orca-runtime.json`) tidak aktif saat eksekusi sehingga worktree terisolasi dibuat menggunakan `git worktree add` di jalur resmi `C:\Users\rivol\orca\workspaces\Translate\tkt-742-21-readme-and-sokudo-landing-page`.

## Testing & Verification Evidence
Seluruh verifikasi dijalankan ulang di worktree setelah suntingan terakhir:
- WCAG 2.x AA contrast script (`verify_tkt21.py`, 10 pasangan warna termasuk `#FFFFFF` di atas `#0070E0` = `4.78:1`, `#FFFFFF` di atas `#000000` = `21.00:1`, `#9E9E9E` di atas `#141414` = `6.88:1`): **PASS (10/10)**
- Hygiene scan (`README.md`, `LICENSE`, `website/*`): **0 em-dash (`\u2014`), 0 kata pricing/slop**
- `node --check website/app.js`: **PASS**
- `npm run typecheck`: **PASS** (`0` error)
- `npm run test`: **5 files, 49 tests passed**
- `npm run build`: **PASS** (`vite build` dalam `1.81s`)
- Chrome Headless visual QA (`--force-device-scale-factor=1`): `01_desktop_hero.png`, `02_desktop_full.png`, `03_mobile_hero.png` diinspeksi langsung melalui `read_file` — navbar 3-zona, seluruh 5 seksi, baris CLI, dan tata letak responsif tampil bersih tanpa klipping maupun kebocoran `[hidden]`.

## Security & Breaking Changes Check
- Isolasi penuh terjaga: nol modifikasi pada `src/`, `src-tauri/`, `crates/`, `src-native/`, dan `package.json`.
- Zero tracker/analytics eksternal pada `website/`.
- Tidak menyertakan file aturan internal (`.agents/`, `AGENTS.md`, `CLAUDE.md`) saat sinkronisasi ke remote GitHub publik.
