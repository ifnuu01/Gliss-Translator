---
id: TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll
title: GPU Hardware Acceleration (wgpu DX12), VSync Smooth Animations & Zero-Jank Scrolling
status: IN PROGRESS
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 16
depends_on: [TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa]
tags: [performance, wgpu, gpu, vsync, animation, scrolling, native-gui]
---

* **Type**: Native GUI Performance, GPU Rendering & Smooth Animation (`src-native`)
* **Assigned Agent**: `agy`
* **Architectural Mandate**:
  - Keep `src-native` (`glossa-native.exe`) strictly separate from `src-tauri` (`glossa.exe`). Do NOT edit `src/`, `src-tauri/`, or `crates/`. ZERO Settings edition switcher.
* **Verified Root Causes**:
  1. Software-only `tiny-skia` renderer + `opt-level = "s"` forced single-threaded CPU pixel rasterization + GDI blit per scroll/hover frame (~15-25 FPS stutter).
  2. Coarse `45ms` (22 FPS) shimmer timer & un-animated instant switch transitions.
  3. Unconditional `on_scroll` handlers in `WordbookView` and `TranslateView` triggering unnecessary full `update()` + `view()` rebuilds per mouse wheel tick, plus per-icon `Mutex<HashMap>` locking inside `icons.rs`.
* **Seams & Blast Radius**:
  - `src-native/Cargo.toml`
  - `src-native/Cargo.lock`
  - `src-native/src/icons.rs`
  - `src-native/src/components.rs`
  - `src-native/src/app.rs`
  - `src-native/src/views/translate.rs`
  - `src-native/src/views/wordbook.rs`
  - Deliverables: `tickets/TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/{penjelasan.md,screenshots/*.png}`, `REVIEW_TKT-742-20.md`
* **Status**: In Progress

# TKT-742-20: GPU Hardware Acceleration (`wgpu`), VSync Animations & Zero-Jank Scrolling

## 1. Acceptance Criteria
- [ ] 1. `src-native/Cargo.toml` enables `iced` `"wgpu"` alongside `"tiny-skia"` fallback (`features = ["wgpu", "tiny-skia", "tokio", "image", "advanced"]`) and `[profile.release]` `opt-level = 3`.
- [ ] 2. `src-native/src/icons.rs` removes hot-path exclusive `Mutex` contention via lock-free pre-warmed cache / `RwLock` read path.
- [ ] 3. `src-native/src/app.rs` & `components.rs` replace the `45ms` timer with display-VSync `iced::window::frames()` (`AnimationFrame(Instant)`) subscribed ONLY when shimmer or `150ms` cubic ease-out switch thumb glide is active (`0%` idle CPU), without per-frame `window::resize` swapchain thrashing.
- [ ] 4. `WordbookView` & `TranslateView` eliminate redundant `on_scroll` `view()` rebuilds when `!has_more` or short non-overflowing output, and `OutputScrolled` skips no-op state writes.
- [ ] 5. All Rust crates + Clippy (`-D warnings`) + Vite/Vitest pass; `glossa-native.exe` release builds cleanly; live `144 DPI` (`150%`) `PrintWindow` screenshots & RAM/WebView2-child check confirm crisp GPU-accelerated visuals and low memory footprint.
