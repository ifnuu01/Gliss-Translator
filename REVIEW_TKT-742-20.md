# Review Report: TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll

## Scope & Isolation
- Worktree: `C:/Users/rivol/orca/workspaces/Translate/tkt-742-20-native-gpu-wgpu-vsync-smooth-scroll`
- Branch: `ifnuu01/tkt-742-20-native-gpu-wgpu-vsync-smooth-scroll`
- Modified source files:
  - `src-native/Cargo.toml`
  - `src-native/src/icons.rs`
  - `src-native/src/theme.rs`
  - `src-native/src/components.rs`
  - `src-native/src/app.rs`
  - `src-native/src/views/settings.rs`
  - `src-native/src/views/translate.rs`
  - `src-native/src/views/wordbook.rs`
- Untouched boundaries: `src/`, `src-tauri/`, and `crates/` have zero modifications.

## RAM Benchmark Comparison (`wgpu` vs Optimized `tiny-skia`)
- `wgpu-dx12` (AMD Radeon 680M): `445.82 MB`
- `wgpu-gl` (AMD Radeon 680M): `166.52 MB`
- `wgpu-vulkan` (AMD Radeon 680M): `125.22 MB`
- **Optimized `tiny-skia` (`opt-level = 3`, solid SIMD fills, `32x32` SSAA icons)**: **`24.34 - 27.09 MB` WorkingSet64 / `10.29 - 12.68 MB` PrivateMemorySize64** (under `< 35 MB` WorkingSet and `< 20 MB` Private targets)

## Acceptance Criteria Checklist
1. `iced` uses `["tiny-skia", "tokio", "image", "advanced"]` (`wgpu` reverted; `cargo tree -p wgpu` empty) and `[profile.release]` keeps `opt-level = 3`: **PASS**
2. `theme.rs` & `app.rs` replace full-window/modal gradients and CPU Gaussian blur shadows with solid SIMD surface fills (`header_surface_style`, `window_shell_style`, `modal_card_style`, `swap_disc_button_style`, `tooltip_style`): **PASS**
3. `icons.rs` eliminates `Mutex` contention via `std::sync::RwLock` read-lock fast path and uses `32x32` (`4x4` SSAA) raster cache: **PASS**
4. `app.rs` & `components.rs` use on-demand `iced::window::frames()` (`AnimationFrame(Instant)`) with frame-rate-independent `dt`, `150ms` cubic ease-out `SwitchAnim`, zero idle frames, and single-shot `window::resize`: **PASS**
5. `wordbook.rs` removes per-row `tooltip(...)` wrappers and conditionally attaches `.on_scroll(...)` (`has_more`); `translate.rs` conditionally attaches `.on_scroll(...)` (`should_track_output_scroll`); `OutputScrolled` skips no-op writes: **PASS**
6. All tests, Clippy (`-D warnings`), frontend checks, release build (`8,338,944` bytes), and live `144 DPI` (`150%`) `PrintWindow` visual + memory (`< 35 MB` WS, `< 20 MB` Private, `WEBVIEW_CHILDREN=0`) verification pass: **PASS**

## Verification Summary
- `crates/glossa-core`: 159 tests passed, clippy 0 warnings
- `src-tauri`: 7 tests passed, clippy 0 warnings
- `src-native`: 31 tests passed, clippy 0 warnings
- Frontend (`npm run typecheck`, `npm run test`, `npm run build`): 5 test files / 49 tests passed, Vite build passed (`1.73s`)
- Release binary: `src-native/target/release/glossa-native.exe` (`8,338,944` bytes)
- Live `144 DPI` (`150%`) QA (`tickets/TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/screenshots/`): all 5 PNGs visually inspected via `read_file`, crisp `32x32` icons and solid depth layers confirmed
