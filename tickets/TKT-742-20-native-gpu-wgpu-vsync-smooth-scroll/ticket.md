---
id: TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll
title: High-FPS Native Rendering (Optimized tiny-skia, opt-level = 3), VSync Smooth Animations & Zero-Jank Scrolling
status: IN REVIEW
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 16
depends_on: [TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa]
tags: [performance, tiny-skia, vsync, animation, scrolling, memory, native-gui]
---

* **Type**: Native GUI Performance, Memory Efficiency, VSync Animation & Zero-Jank Scrolling (`src-native`)
* **Assigned Agent**: `agy`
* **Architectural Mandate**:
  - Keep `src-native` (`glossa-native.exe`) strictly separate from `src-tauri` (`glossa.exe`). Do NOT edit `src/`, `src-tauri/`, or `crates/`. ZERO Settings edition switcher.
* **Verified Root Causes & Benchmark Pivot**:
  1. Empirical AMD Radeon 680M benchmarks showed `wgpu` defeats the lightweight RAM goal (`wgpu-dx12`: `445.82 MB`, `wgpu-gl`: `166.52 MB`, `wgpu-vulkan`: `125.22 MB`), whereas `tiny-skia` at `opt-level = 3` keeps WorkingSet under `28 MB` (`24.34 - 27.09 MB` WS, `10.29 - 12.68 MB` Private).
  2. CPU `tiny-skia` per-pixel linear gradients, Gaussian blur drop shadows, `64x64` icon resampling, and per-row `WordbookView` `tooltip(...)` overlays added unnecessary frame cost during scroll/hover.
  3. Coarse `45ms` (22 FPS) shimmer timer, un-animated instant switch transitions, unconditional `on_scroll` handlers triggering redundant `view()` rebuilds, and per-icon `Mutex<HashMap>` locking degraded smoothness.
* **Seams & Blast Radius**:
  - `src-native/Cargo.toml`
  - `src-native/src/icons.rs`
  - `src-native/src/theme.rs`
  - `src-native/src/components.rs`
  - `src-native/src/app.rs`
  - `src-native/src/views/settings.rs`
  - `src-native/src/views/translate.rs`
  - `src-native/src/views/wordbook.rs`
  - Deliverables: `tickets/TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/{penjelasan.md,screenshots/*.png}`, `REVIEW_TKT-742-20.md`
* **Status**: In Review

# TKT-742-20: High-FPS Native Rendering (`tiny-skia` + `opt-level = 3`), VSync Animations & Zero-Jank Scrolling

## 1. Acceptance Criteria
- [x] 1. `src-native/Cargo.toml` uses `iced` `"tiny-skia"` (`features = ["tiny-skia", "tokio", "image", "advanced"]`, `wgpu` reverted) and `[profile.release]` `opt-level = 3`.
- [x] 2. `src-native/src/theme.rs` & `app.rs` replace full-window/modal linear gradients and CPU Gaussian blur shadows with solid SIMD surface fills (`header_surface_style`, `window_shell_style`, `modal_card_style`, `swap_disc_button_style`, `tooltip_style`).
- [x] 3. `src-native/src/icons.rs` removes hot-path exclusive `Mutex` contention via `RwLock` read-lock fast path and uses `32x32` (`4x4` SSAA) raster caching.
- [x] 4. `src-native/src/app.rs`, `components.rs`, and `views/settings.rs` replace the `45ms` timer with display-VSync `iced::window::frames()` (`AnimationFrame(Instant)`) subscribed ONLY when shimmer or `150ms` cubic ease-out switch thumb glide is active (`0%` idle CPU), without per-frame `window::resize` swapchain thrashing.
- [x] 5. `WordbookView` removes per-row `tooltip(...)` overlays and conditionally attaches `on_scroll` (`has_more`); `TranslateView` conditionally attaches `on_scroll` (`should_track_output_scroll`), and `OutputScrolled` skips no-op state writes.
- [x] 6. All Rust crates + Clippy (`-D warnings`) + Vite/Vitest pass; `glossa-native.exe` release builds cleanly (`8,338,944` bytes); live `144 DPI` (`150%`) `PrintWindow` screenshots & RAM (`WorkingSet64 < 35 MB`, `PrivateMemorySize64 < 20 MB`, `WEBVIEW_CHILDREN == 0`) confirm crisp visuals and lightweight footprint.
