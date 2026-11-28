# Penjelasan Implementasi: TKT-742-19

## Feature Overview
Menyelesaikan perbaikan menyeluruh antarmuka grafis native `glossa-native.exe` (`src-native/`) untuk rendering HiDPI `144 DPI` (`150%`), konsistensi shell monokrom opaq, pelurusan label/ikon tombol kapsul, perbaikan bug interaksi/fokus, serta verifikasi visual langsung menggunakan `PrintWindow` pada 6 skenario nyata (Dark/Light, Translate Compact/Expanded, Seeded Wordbook 30 kata, dan Settings).

## Root Cause Findings & Architectural Rationale ("The Why")

### 1. Upstream `iced_tiny_skia 0.13.0` HiDPI Double-Scaling (`svg` & `canvas`) -> Supersampled Vector-to-RGBA `image` Cache
- **Temuan Empiris**:
  - `iced::widget::svg` di `iced_tiny_skia-0.13.0` (`vector.rs:47`, `layer.rs:146`, `engine.rs:596`) mengalikan koordinat dan dimensi dengan `scale_factor` dua kali pada monitor `150%` (`144 DPI`), sehingga `G` melompat ke atas teks header, `Swap` tergeser ke bawah `"Indonesian"`, dan `Pin`, ikon footer, `Search`, `Speaker`, `Trash`, serta `CloseX` terpotong keluar viewport.
  - Uji live `PrintWindow` menggunakan `iced::widget::canvas` juga membuktikan bug upstream kedua di `iced_tiny_skia-0.13.0/src/lib.rs:158,170`: backend menerapkan `group.clip_bounds() * scale_factor` tanpa menerjemahkan origin `(x, y)` serta `group.transformation() * Transformation::scale(scale_factor)` (urutan perkalian matriks membuat translasi posisi widget tidak ikut diskalakan `1.5x`). Akibatnya ikon di bagian tengah/bawah tetap bergeser atau terpotong pada `144 DPI`.
  - **Solusi**: Mengganti fitur `"svg"` di `src-native/Cargo.toml` menjadi `"image"` dan meraster semua 18 ikon vektor monokrom (termasuk `ReturnArrow` baru untuk menggantikan glyph `□`) dengan `4x4` supersampled anti-aliasing (kanvas `64x64`) di `src-native/src/icons.rs`, di-cache sekali per `(IconKind, r, g, b, a)` ke `iced::widget::image::Handle`. Pipeline `Image::Raster` (`iced_tiny_skia/src/raster.rs:40-57`) mentranslasikan dan menskalakan koordinat secara akurat pada `144 DPI` tanpa bergantung pada bug transformasi `vector`/`canvas` backend.

### 2. Eliminasi Dirty-Rect Alpha Dimming & Translucent Frame Artifacts
- **Temuan**: `transparent: true` digabung dengan warna alpha (`0.98`, `rgba(...)`) dan absennya `.style(...)` pada `iced::application` menyebabkan redraw sebagian (`tiny-skia` + `softbuffer`) menggelapkan area hover/shimmer dan menimbulkan kotak bayangan hantu.
- **Solusi**:
  - `src-native/src/main.rs`: Mengaktifkan `transparent: false` dan menambahkan `.style(GlossaNativeApp::app_style)` yang mengembalikan warna latar opaq `win_bg_mid` dan teks `text_primary`.
  - `src-native/src/theme.rs`: Menghapus `rgba8`; menjadikan seluruh token shell dan surface (`win_bg_*`, `win_border`, `pane_bg`, `pane_border`, `divider`, `arrow_disc`, `row_hover`, `row_active`, `capsule_bg`, `interactive_rim`, `keycap_bg`, `focus_rim`), `switch_track_style`, `skeleton_bar_style` (interpolasi RGB opaq), dan `elevated_alert_style` 100% opaq (`alpha = 1.0`) sambil mempertahankan kesetaraan RGB netral (`R == G == B`) untuk tema gelap dan rasio kontras WCAG AA.
  - `window_shell_style` menggunakan `radius: 8.0` yang selaras dengan Windows 11 `DwmCornerStyle::Round` (`DWMWCP_ROUND`) dan `Shadow::default()`.
  - `segmented_item_style` menghilangkan `Shadow` pada tab aktif dan spacing `Settings` (`sections.spacing(12)`, `top: 12.0`) disesuaikan agar kontrol `Dock Left | Dock Right` tidak melewati garis pemisah footer.

### 3. Perbaikan Alignment Pill, Glyph `ReturnArrow`, Interaksi, & Focus Race
- **Missing Glyph `□`**: Menambahkan `IconKind::ReturnArrow` dan helper `return_keycap(p)` di `src-native/src/components.rs` agar tombol `Copy Translation`, `Start Typing`, dan `Snap OCR` menampilkan ikon panah `↵` vektor tajam.
- **Top-Aligned Pill Text**: Membungkus isi seluruh tombol pill/kapsul bertinggi tetap (`Tech-Safe`, `Select`/`Done`, `English`/`Indonesian`, `Retry`, footer capsules, `Select All`/`Clear`/`Delete Selected`, modal `Cancel`/`Delete`, dan `segmented_pill`) dalam `container(...).height(Length::Fill).align_x(Horizontal::Center).align_y(Vertical::Center)`.
- **Interaksi & Focus**:
  - `src-native/src/app.rs`: Memisahkan `brand_btn` sebagai sibling sebelum `drag_title = mouse_area(...)` agar klik logo `G` tidak tertelan drag header.
  - `src-native/src/views/wordbook.rs`: Mengganti baris `button` bersarang menjadi `container` (`wordbook_row_container_style`) dengan `checkbox`, tombol teks utama (saat mode pilih), serta sibling `Speaker` dan `Trash` independen; memisahkan scrim dan kartu modal konfirmasi hapus dengan `stack![backdrop, centered_card]`.
  - `src-native/src/app.rs`: Menambahkan `last_show_ms` + `was_focused_since_show` untuk grace window `250ms` terhadap race `Unfocused`, `BringWindowToTop` + `AttachThreadInput` + `SetForegroundWindow` + `window::gain_focus` pada `position_and_show`, pencegahan newline saat menekan `Enter` (menyalin terjemahan) dengan tetap mempertahankan `Shift+Enter` untuk baris baru di `text_editor`, serta wrapping 2-baris pada `StatusNotice` (`src-native/src/views/status_notice.rs`) agar muat di lebar `500px`.

## Changes Breakdown
- `src-native/Cargo.toml`: Mengganti fitur `iced` `"svg"` -> `"image"`.
- `src-native/src/icons.rs`: Implementasi rasterizer vektor supersampled `4x4` (`64x64` RGBA cached) untuk 18 ikon monokrom (`LogoG` 17-vertex hingga `ReturnArrow`) + unit test cakupan piksel.
- `src-native/src/main.rs`: `transparent: false` + `.style(GlossaNativeApp::app_style)`.
- `src-native/src/theme.rs`: Token opaq Dark/Light, `window_shell_style` radius `8.0`, penghapusan shadow di `segmented_item_style`, penambahan `wordbook_row_container_style`, `footer_surface_style`, dan test `shell_and_surface_tokens_are_fully_opaque`.
- `src-native/src/components.rs`: Pemusatan vertikal `segmented_pill` & `keycap`, serta penambahan `return_keycap`.
- `src-native/src/views/status_notice.rs`: Wrapping pesan `Ready` agar pas di lebar `500px` dan `Length::Fill` pada `Elevated`.
- `src-native/src/views/translate.rs`: Pemusatan vertikal pill `English`/`Indonesian` dan `Retry`.
- `src-native/src/views/wordbook.rs`: Perbaikan un-nesting tombol baris Wordbook, isolasi modal `stack![]`, dan pemusatan vertikal semua pill Wordbook.
- `src-native/src/app.rs`: `app_style`, `ModifiersChanged` (`Enter` vs `Shift+Enter`), pemisahan `brand_btn` dari drag area, `AttachThreadInput`/`BringWindowToTop`/`window::gain_focus` + grace `250ms` & `was_focused_since_show`, `DwmCornerStyle::Round`, `return_keycap`, dan clipping container.
- `src-native/src/views/settings.rs`: Penyesuaian `.spacing(12)` & `top: 12.0` agar kartu `Edge Dock` tampil rapi tanpa menabrak divider footer.
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/`: 6 tangkapan layar live `144 DPI` (`PrintWindow`).

## Testing & Verification Evidence
Seluruh verifikasi dijalankan ulang setelah edit terakhir di worktree `C:/Users/rivol/orca/workspaces/Translate/tkt-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa`:
- `cargo test --manifest-path crates/glossa-core/Cargo.toml`: **159 passed, 0 failed**
- `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-tauri/Cargo.toml`: **7 passed, 0 failed**
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-native/Cargo.toml`: **26 passed, 0 failed**
- `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings`: **0 warnings**
- `npm run typecheck`: **Passed**
- `npm run test`: **5 files, 49 tests passed**
- `npm run build`: **Passed (`built in 1.69s`)**
- Em-dash (`\u2014`) grep di `src-native/src/`: **0 matches**
- `cargo build --release --manifest-path src-native/Cargo.toml`: **Passed**, ukuran `src-native/target/release/glossa-native.exe` = **6,142,464 bytes (~5.86 MB)**
- **Live 144 DPI (`150%`) `PrintWindow` QA** (APPDATA terisolasi dengan SQLite 30 kata):
  - `01_translate_compact_dark.png` (`1020x510`, WS `25,821,184` B / `24.62 MB`, Private `11,190,272` B / `10.67 MB`, `CHILDREN=0`)
  - `02_translate_expanded_dark.png` (`1020x732`, WS `26,873,856` B / `25.63 MB`, Private `12,492,800` B / `11.91 MB`, `CHILDREN=0`)
  - `03_wordbook_seeded_dark.png` (`1020x732`, WS `28,184,576` B / `26.88 MB`, Private `13,606,912` B / `12.98 MB`, `CHILDREN=0`)
  - `04_settings_dark.png` (`1020x732`, WS `27,279,360` B / `26.02 MB`, Private `12,972,032` B / `12.37 MB`, `CHILDREN=0`)
  - `05_translate_light.png` (`1020x510`, WS `25,833,472` B / `24.64 MB`, Private `11,309,056` B / `10.79 MB`, `CHILDREN=0`)
  - `06_settings_light.png` (`1020x732`, WS `27,820,032` B / `26.53 MB`, Private `13,258,752` B / `12.64 MB`, `CHILDREN=0`)

## Security & Breaking Changes Check
- Isolasi penuh terjaga: nol perubahan pada `src/`, `src-tauri/`, dan `crates/`.
- Tidak ada edition switcher WebView2 vs Native di `Settings`.
- Tidak ada tracking nama proses/aplikasi aktif, tidak ada low-level hook (`WH_MOUSE_LL`/`WH_KEYBOARD_LL`), seluruh UI 100% berbahasa Inggris, nol em-dash, dan nol WebView2 child process (`CHILDREN=0`).
