# Penjelasan Implementasi: TKT-742-20

## Feature Overview
Mengoptimalkan performa rendering, animasi, scrolling, dan jejak memori `glossa-native.exe` (`src-native/`) agar tetap berada di bawah target RAM ultra-ringan (`< 35 MB` WorkingSet, `< 20 MB` Private) sambil menghadirkan animasi VSync `window::frames()` (`60-144 FPS`), cache ikon bebas-kontensi `RwLock` (`32x32` 4x4 SSAA), optimasi `opt-level = 3`, penghapusan gradient/Gaussian blur CPU yang mahal di `tiny-skia`, serta scrolling zero-jank tanpa rebuild `view()` berulang.

## Benchmark Comparison: `wgpu` vs Optimized `tiny-skia` (`opt-level = 3`)

| Backend / Konfigurasi | WorkingSet64 | PrivateMemorySize64 | Catatan Evaluasi |
| :--- | :--- | :--- | :--- |
| `wgpu-dx12` (benchmark AMD Radeon 680M) | 445.82 MB | - | Melebihi batas RAM target (`< 35 MB`) |
| `wgpu-gl` (benchmark AMD Radeon 680M) | 166.52 MB | - | Melebihi batas RAM target (`< 35 MB`) |
| `wgpu-vulkan` (benchmark AMD Radeon 680M) | 125.22 MB | - | Melebihi batas RAM target (`< 35 MB`) |
| `wgpu` (hasil ukur lokal Worktree, 5 skenario) | 175.78 - 176.56 MB | 198.14 - 199.58 MB | Driver/swapchain DX12 overhead tinggi |
| **Optimized `tiny-skia` (`opt-level = 3`)** | **24.34 - 27.09 MB** | **10.29 - 12.68 MB** | **Lulus `< 35 MB` WS & `< 20 MB` Private** |

## Changes Breakdown
- `src-native/Cargo.toml` & `src-native/Cargo.lock`:
  - Menggunakan `iced = { version = "0.13", default-features = false, features = ["tiny-skia", "tokio", "image", "advanced"] }` (menghapus `"wgpu"` dari dependency graph aktif; terverifikasi `cargo tree -p wgpu` dan `cargo tree -p iced_wgpu` kosong).
  - Mempertahankan `[profile.release]` `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, dan `strip = "symbols"`.
- `src-native/src/theme.rs` & `src-native/src/app.rs`:
  - Mengganti `Background::Gradient(Gradient::Linear(...))` di `window_shell_style` menjadi `Background::Color(p.win_bg_mid)` (`#191919` dark / `#FAFAFB` light).
  - Menambahkan `header_surface_style(p)` (`#212121` dark / `#FFFFFF` light dengan radius atas `8.0`, bawah `0.0`) dan membungkus `header` di `app.rs` sehingga kedalaman visual top-to-bottom (`#212121 -> #191919 -> #141414`) tetap terjaga menggunakan SIMD solid fill cepat.
  - Mengganti `modal_card_style` gradient + `blur_radius: 28.0` menjadi solid `p.win_bg_mid` + `1px` `p.win_border` + `Shadow::default()`.
  - Menghapus CPU Gaussian blur shadow (`blur_radius`) dari `swap_disc_button_style` dan `tooltip_style` (`Shadow::default()`).
- `src-native/src/icons.rs`:
  - Mengganti `Mutex` di `cached_icon_handle` menjadi `std::sync::RwLock` dengan read-lock fast path untuk cache hit.
  - Mengubah `RASTER_PX` dari `64` ke `32` (`32x32` dengan `4x4` SSAA) sehingga resampling per frame 4x lebih cepat sambil tetap tajam pada ikon `13-19px` di `144 DPI`.
  - Menambahkan unit test `cached_icon_handle_reuses_handle_on_read_fast_path`.
- `src-native/src/components.rs` & `src-native/src/views/settings.rs`:
  - Menambahkan `cubic_out`, `SwitchAnim` (`150ms` cubic ease-out dengan pembalikan mulus mid-flight), `monochrome_switch_animated(p, progress)` dengan offset padding kiri `2.0 + t * 14.0`, dan `SettingsSwitchProgress` pada `SettingsViewProps`.
- `src-native/src/views/translate.rs` & `src-native/src/views/wordbook.rs` & `src-native/src/app.rs`:
  - Mengganti `45ms` `iced::time::every` dengan `iced::window::frames()` (`Message::AnimationFrame(Instant)`) yang hanya di-subscribe saat `has_active_animation()` aktif (`0%` CPU idle).
  - Memasang `.on_scroll(...)` pada `WordbookView` hanya saat `has_more && !loading && !loading_more` dan pada `TranslateView` hanya saat `should_track_output_scroll(is_loading, translated_text)`, serta melewati update no-op di `OutputScrolled`.
  - Menghapus wrapper `tooltip(...)` per baris pada tombol `Speaker` dan `Trash` di `wordbook_entry_row` untuk memangkas overhead overlay saat scrolling Wordbook.
- `tickets/TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/screenshots/*.png`:
  - 5 tangkapan layar live `144 DPI` (`150%`) via `PrintWindow`.

## Testing & Verification Evidence
Seluruh verifikasi dijalankan ulang setelah edit terakhir di worktree `C:/Users/rivol/orca/workspaces/Translate/tkt-742-20-native-gpu-wgpu-vsync-smooth-scroll`:
- Active dependency graph check (`cargo tree -p wgpu`, `cargo tree -p iced_wgpu`): **0 active `wgpu` crates**
- Em-dash (`\u2014`) check di `src-native/src/`: **0 matches**
- `cargo test --manifest-path crates/glossa-core/Cargo.toml`: **159 passed, 0 failed**
- `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-tauri/Cargo.toml`: **7 passed, 0 failed**
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-native/Cargo.toml`: **31 passed, 0 failed** (`0.13s`)
- `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings`: **0 warnings**
- `npm run typecheck`: **Passed**
- `npm run test`: **5 files, 49 tests passed**
- `npm run build`: **Passed (`built in 1.73s`)**
- `cargo build --release --manifest-path src-native/Cargo.toml`: **Passed**, `src-native/target/release/glossa-native.exe` = **8,338,944 bytes** (~7.95 MB)
- **Live 144 DPI (`150%`) `PrintWindow` QA** (isolated `%APPDATA%` dengan SQLite 30 kata):
  - `01_translate_compact_dark.png`: `1020x510`, `DPI=144`, `WorkingSet64=26,341,376` B (**25.12 MB**), `PrivateMemorySize64=11,452,416` B (**10.92 MB**), `WEBVIEW_CHILDREN=0`
  - `02_translate_expanded_dark.png`: `1020x732`, `DPI=144`, `WorkingSet64=27,414,528` B (**26.14 MB**), `PrivateMemorySize64=12,730,368` B (**12.14 MB**), `WEBVIEW_CHILDREN=0`
  - `03_wordbook_seeded_dark.png`: `1020x732`, `DPI=144`, `WorkingSet64=28,409,856` B (**27.09 MB**), `PrivateMemorySize64=13,291,520` B (**12.68 MB**), `WEBVIEW_CHILDREN=0`
  - `04_settings_dark.png`: `1020x732`, `DPI=144`, `WorkingSet64=27,652,096` B (**26.37 MB**), `PrivateMemorySize64=12,697,600` B (**12.11 MB**), `WEBVIEW_CHILDREN=0`
  - `05_translate_light.png`: `1020x510`, `DPI=144`, `WorkingSet64=25,518,080` B (**24.34 MB**), `PrivateMemorySize64=10,788,864` B (**10.29 MB**), `WEBVIEW_CHILDREN=0`
  - Inspeksi visual 5 PNG memastikan `32x32` ikon, header/body/footer solid depth, switch positions, dan border disc swap tampil tajam tanpa artefak.

## Security & Breaking Changes Check
- Isolasi penuh terjaga: nol perubahan pada `src/`, `src-tauri/`, dan `crates/`.
- Tidak ada edition switcher WebView2 vs Native di `Settings`.
- Tidak ada tracking nama proses/aplikasi aktif, tidak ada low-level hook (`WH_MOUSE_LL` / `WH_KEYBOARD_LL`), seluruh UI chrome 100% berbahasa Inggris, nol em-dash, dan `WEBVIEW_CHILDREN=0`.
