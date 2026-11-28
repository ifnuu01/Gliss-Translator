# Penjelasan Implementasi: TKT-742-20

## Feature Overview
Mengaktifkan akselerasi GPU hardware (`wgpu` dengan fallback `tiny-skia`) dan optimasi release `opt-level = 3` pada `glossa-native.exe`, menghilangkan kontensi `Mutex` per-frame pada cache ikon, mengganti timer shimmer kasar `45ms` dengan animasi sinkron VSync layar (`iced::window::frames()`) serta transisi switch cubic ease-out `150ms`, dan menghilangkan rebuild `view()` berulang saat scroll di `WordbookView` maupun `TranslateView`.

## Changes Breakdown
- `src-native/Cargo.toml` & `src-native/Cargo.lock`:
  - Mengaktifkan fitur `iced` `"wgpu"` bersama `"tiny-skia"`, `"tokio"`, `"image"`, dan `"advanced"`.
  - Mengubah `[profile.release]` `opt-level = "s"` menjadi `opt-level = 3` (tetap mempertahankan `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, dan `strip = "symbols"`).
- `src-native/src/icons.rs`:
  - Mengganti `Mutex<HashMap<(IconKind, u32), image::Handle>>` di `cached_icon_handle` menjadi `std::sync::RwLock` dengan read-lock fast path untuk cache hit sehingga tidak ada exclusive write contention antar-frame.
  - Menambahkan unit test `cached_icon_handle_reuses_handle_on_read_fast_path`.
- `src-native/src/components.rs`:
  - Menambahkan `cubic_out`, `SwitchAnim` (`150ms` cubic ease-out dengan pembalikan arah mulus saat diklik cepat), dan `monochrome_switch_animated(p, progress)` dengan offset padding kiri `2.0 + t * 14.0` yang bebas panic, sambil mempertahankan `monochrome_switch(p, checked)` untuk kompatibilitas API.
  - Menambahkan 3 unit test di `components::tests`.
- `src-native/src/views/settings.rs`:
  - Menambahkan `SettingsSwitchProgress` pada `SettingsViewProps` agar keempat toggle Settings (`Open at Login`, `Enable Edge Dock`, `Idle Edge Peek`, `Enable Selection Capsule`) merender progres animasi VSync `monochrome_switch_animated`.
- `src-native/src/views/translate.rs`:
  - Menambahkan `should_track_output_scroll(is_loading, translated_text)` dan memasang `.on_scroll(...)` pada `output_scrollable` hanya ketika output tidak sedang loading, tidak kosong, dan panjangnya `> 80` atau mengandung `\n`.
  - Menambahkan unit test `should_track_output_scroll_skips_short_and_loading_outputs`.
- `src-native/src/views/wordbook.rs`:
  - Menambahkan `pub has_more: bool` pada `WordbookViewProps` dan helper `should_attach_wordbook_scroll_listener(has_more, loading, loading_more)`.
  - Memasang `.on_scroll(...)` pada `list_scrollable` hanya saat `has_more && !loading && !loading_more` sehingga scrolling tanpa halaman berikutnya berjalan penuh di Iced/GPU tanpa rebuild `view()`.
  - Memperluas unit test Wordbook untuk `should_attach_wordbook_scroll_listener`.
- `src-native/src/app.rs`:
  - Mengganti `SHIMMER_TICK_MS` (`45ms`) `iced::time::every` dengan `window::frames()` (`Message::AnimationFrame(Instant)`) yang hanya di-subscribe ketika ada animasi aktif (`has_active_animation()`: loading shimmer atau salah satu dari 5 `SwitchAnim` aktif), sehingga konsumsi CPU idle `0%`.
  - Menghitung `dt` independen-refresh-rate (`last_anim_instant: Option<Instant>`, clamp maksimal `0.05s`) untuk shimmer (`dt * 1.45`) dan `SwitchAnim`, serta mereset `last_anim_instant` begitu animasi berhenti.
  - Menghindari penulisan state no-op di `Message::OutputScrolled` ketika `show_top_fade` dan `show_bottom_fade` tidak berubah.
  - Mempertahankan `window::resize` tetap single-shot tanpa animasi resize per-frame agar tidak memicu swapchain resize thrashing DXGI.
- `tickets/TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/screenshots/*.png`:
  - 5 tangkapan layar live `144 DPI` (`150%`) via `PrintWindow`.

## Architectural Rationale ("The Why")
1. **GPU Hardware Rendering (`wgpu`) + `opt-level = 3`**: Memindahkan rasterisasi dan komposisi UI ke GPU (DX12 melalui `wgpu`, dengan `tiny-skia` tetap tersedia sebagai fallback) menghilangkan bottleneck blitting CPU `tiny-skia` saat scroll dan animasi pada display `144 DPI`.
2. **Lock-Free Read Fast Path pada `icons.rs`**: Setiap `view()` membaca belasan ikon; mengganti `Mutex` dengan `RwLock` memastikan seluruh cache hit hanya memakai shared read lock tanpa exclusive contention.
3. **On-Demand `window::frames()` VSync**: Berlangganan `window::frames()` hanya saat `has_active_animation()` bernilai `true` menghasilkan animasi 60-144 FPS mulus saat dibutuhkan dan nol overhead frame saat diam.
4. **Zero-Jank Conditional `on_scroll`**: Menghilangkan listener `on_scroll` ketika pagination tidak diperlukan (`!has_more`) atau output singkat mencegah round-trip `Message -> update() -> view()` pada setiap tick roda mouse.

## Testing & Verification Evidence
Seluruh pengujian dijalankan di worktree `C:/Users/rivol/orca/workspaces/Translate/tkt-742-20-native-gpu-wgpu-vsync-smooth-scroll` dengan target `stable-x86_64-pc-windows-gnu` dan WinLibs GCC di `PATH`:
- Em-dash (`\u2014`) check di `src-native/src/`: **0 matches**
- `cargo test --manifest-path crates/glossa-core/Cargo.toml`: **159 passed, 0 failed**
- `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-tauri/Cargo.toml`: **7 passed, 0 failed**
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-native/Cargo.toml`: **31 passed, 0 failed**
- `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings`: **0 warnings**
- `npm run typecheck`: **Passed**
- `npm run test`: **5 files, 49 tests passed**
- `npm run build`: **Passed (`built in 1.78s`)**
- `cargo build --release --manifest-path src-native/Cargo.toml`: **Passed**, `src-native/target/release/glossa-native.exe` = **12,614,144 bytes** (~12.03 MB)
- **Live 144 DPI (`150%`) `PrintWindow` QA** (isolated `%APPDATA%` dengan SQLite 30 kata):
  - `01_translate_compact_dark.png`: `1020x510`, `DPI=144`, `WorkingSet64=176,099,328` B (~167.94 MB), `PrivateMemorySize64=198,139,904` B (~188.96 MB), `WEBVIEW_CHILDREN=0`
  - `02_translate_expanded_dark.png`: `1020x732`, `DPI=144`, `WorkingSet64=175,857,664` B (~167.71 MB), `PrivateMemorySize64=198,287,360` B (~189.10 MB), `WEBVIEW_CHILDREN=0`
  - `03_wordbook_seeded_dark.png`: `1020x732`, `DPI=144`, `WorkingSet64=176,558,080` B (~168.38 MB), `PrivateMemorySize64=199,581,696` B (~190.34 MB), `WEBVIEW_CHILDREN=0`
  - `04_settings_dark.png`: `1020x732`, `DPI=144`, `WorkingSet64=176,549,888` B (~168.37 MB), `PrivateMemorySize64=199,569,408` B (~190.32 MB), `WEBVIEW_CHILDREN=0`
  - `05_translate_light.png`: `1020x510`, `DPI=144`, `WorkingSet64=175,779,840` B (~167.64 MB), `PrivateMemorySize64=198,901,760` B (~190.00 MB), `WEBVIEW_CHILDREN=0`
  - Inspeksi visual seluruh 5 PNG mengonfirmasi rendering GPU `wgpu` bersih tanpa kotak hitam, tanpa artefak, dan seluruh ikon serta switch tergambar tajam.

## Security & Breaking Changes Check
- Isolasi penuh terjaga: nol perubahan pada `src/`, `src-tauri/`, dan `crates/`.
- Tidak ada edition switcher WebView2 vs Native di `Settings`.
- Tidak ada tracking nama proses/aplikasi aktif dan tidak ada low-level hook (`WH_MOUSE_LL` / `WH_KEYBOARD_LL`).
- Seluruh UI chrome 100% berbahasa Inggris, nol em-dash, dan `WEBVIEW_CHILDREN=0`.
