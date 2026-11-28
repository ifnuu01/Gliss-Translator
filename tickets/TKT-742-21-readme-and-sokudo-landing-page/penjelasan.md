# Penjelasan Implementasi: TKT-742-21

## Feature Overview
Menyusun dokumentasi root proyek open-source (`README.md` + `LICENSE` MIT) serta membangun landing page mandiri di `website/` dengan tata letak minimalis ala `sokudo.dev` yang disesuaikan 100% ke palet **Raycast Monochrome Smoked Glass** (tanpa aksen biru dan tanpa bagian pricing) serta pratinjau interaktif 1:1 yang identik dengan aplikasi desktop **Glossa**.

## Changes Breakdown
- `LICENSE` (root): Lisensi MIT standar atas nama `ifnuu01` (2026).
- `README.md` (root):
  - Branding mark `design-refs/glossa-logo.svg`, ringkasan produk, fitur inti (`Unified Bidirectional Split-Card`, `Tech-Safe Code Shield`, `Selection Mini-Capsule`, `Magnetic Edge Dock`, `Offline Snap OCR`, `Lifelong Local Wordbook`), tabel shortcut, daftar engine terjemahan, jaminan privasi (`SetWinEventHook`, `RegisterHotKey`, zero tracking, copy-only, `TrySuspend`), arsitektur dual-edition (`glossa-core`, `src-tauri` primary, `src-native` on hold), panduan unduh/build, pratinjau `website/`, dan perintah tes.
- `website/favicon.svg`, `website/index.html`, `website/styles.css`, `website/app.js`:
  - **100% Pure Monochrome Smoked Glass (Zero Blue)**: Menghapus seluruh aksen biru; memakai `#000000` canvas, `#252525 -> #191919 -> #141414` smoked glass, `#3B3B3B` active pill, `#666666` rim, `#9E9E9E` muted, dan `#F5F5F5` / `#141414` tombol pill CTA ber-specular corner shine.
  - **Navbar 3-Zona gaya Sokudo**: Logo `Glossa` di kiri, kapsul kaca `.navbar-glass` (`Features`, `Workflow`, `Download`) di tengah, dan tombol monokrom `.liquid-cta` berikon **GitHub** (`https://github.com/ifnuu01/Glossa-`) di kanan.
  - **Pratinjau Aplikasi Glossa 1:1**: Replika tepat dari `HeaderBar` (`English to Indonesian` / `Indonesian to English`, sliding `Casual | Formal` drawer saat `id-en`, switch `Tech-Safe`, tombol `Pin`), `Split Card` (`--pane-bg`, split hairline dengan tombol cakram swap `28x28` berputar `180deg`, tombol Clear `X`, tombol Speaker, pill `English` / `Indonesian`), `Quick Actions` collapsible (`Save to Wordbook`, `Open Wordbook`, `Swap Languages`), dan `BottomCapsuleBar` (`Show Quick Actions`, `Settings`, `Hide Window` + kapsul `Copy Translation [↵] | Save [Ctrl] [S]`).
  - **5 Seksi Ringkas**: Hero + 1:1 Preview, marquee `Works out of the box` (`Pause motion` WCAG 2.2.2 + `prefers-reduced-motion`), grid 3x2 fitur kaca gelap, 4 kartu `Workflow` bernomor sudut (`1`..`4`), seksi `Free and open source` (tanpa pricing, link GitHub Releases + CLI build bar), dan footer watermark `Glossa`.
- `tickets/TKT-742-21-readme-and-sokudo-landing-page/screenshots/*.png`: 3 tangkapan layar verifikasi visual `1x DPI` (`1440x900`, `1440x3200`, `520x900`).

> Catatan worktree: Daemon desktop Orca (`orca-runtime.json`) tidak aktif saat eksekusi sehingga worktree terisolasi dibuat menggunakan `git worktree add` di jalur resmi `C:\Users\rivol\orca\workspaces\Translate\tkt-742-21-readme-and-sokudo-landing-page`.

## Testing & Verification Evidence
Seluruh verifikasi dijalankan ulang di worktree setelah suntingan terakhir:
- Zero-blue & hygiene check (`README.md`, `LICENSE`, `website/*`): **0 token biru, 0 em-dash (`\u2014`), 0 kata pricing/slop**
- WCAG 2.x AA contrast check (`verify_tkt21.py`, 10 pasangan monokrom termasuk `#141414` di `#F5F5F5` = `16.90:1`, `#F5F5F5` di `#141414` = `16.90:1`, `#9E9E9E` di `#141414` = `6.88:1`, `#666666` di `#141414` = `3.21:1` & di `#191919` = `3.06:1`): **PASS (10/10)**
- `node --check website/app.js`: **PASS**
- `npm run typecheck`: **PASS** (`0` error)
- `npm run test`: **5 files, 49 tests passed**
- `npm run build`: **PASS** (`vite build` dalam `1.57s`)
- Chrome Headless visual QA (`--force-device-scale-factor=1`): `01_desktop_hero.png`, `02_desktop_full.png`, `03_mobile_hero.png` diinspeksi langsung melalui `read_file` — zero blue, pratinjau aplikasi Glossa 1:1 akurat di desktop dan responsif tanpa klipping di mobile.

## Security & Breaking Changes Check
- Isolasi penuh terjaga: nol modifikasi pada `src/`, `src-tauri/`, `crates/`, `src-native/`, dan `package.json`.
- Zero tracker eksternal pada `website/`.
- Tidak menyertakan `.agents/`, `AGENTS.md`, maupun `CLAUDE.md` ke remote GitHub publik.
