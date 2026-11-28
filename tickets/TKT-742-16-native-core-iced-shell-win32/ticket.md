---
id: TKT-742-16-native-core-iced-shell-win32
title: Extract Shared glossa-core & Build Standalone Native Iced Shell + Win32 Bridge
status: IN PROGRESS
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 12
depends_on: [TKT-742-15-reselect-paste-gtx-resilience]
tags: [native-gui, iced, tiny-skia, glossa-core, win32, raycast-monochrome, dual-edition]
---

* **Type**: Core Architecture Extraction & Standalone Pure Native Rust GUI Shell (`glossa-native.exe`)
* **Assigned Agent**: `agy`
* **Architectural Mandate**:
  - Maintain **two strictly separate standalone editions/binaries**:
    - Edition 1 (unchanged): `src-tauri/` -> `glossa.exe` (Tauri v2 + SolidJS + WebView2).
    - Edition 2 (new standalone crate): `src-native/` -> `glossa-native.exe` (`iced 0.13` with `tiny-skia` software renderer, ZERO WebView2).
  - **ZERO edition switcher / ZERO dual option in Settings**: Neither edition may expose any toggle, dropdown, or mention of switching between Native and WebView2 inside Settings.
  - No root Cargo workspace `Cargo.toml`; connect packages via `glossa-core = { path = "../crates/glossa-core" }`.
* **Seams & Blast Radius**:
  - `.gitignore`
  - `crates/glossa-core/Cargo.toml`
  - `crates/glossa-core/src/lib.rs`
  - `crates/glossa-core/src/config.rs` (moved from `src-tauri/src/config.rs`)
  - `crates/glossa-core/src/ipc.rs` (non-`#[tauri::command]` DTOs, `PlatformBridge`, `AppState`, registry helpers & unit tests extracted from `src-tauri/src/ipc.rs`)
  - `crates/glossa-core/src/translator/*` (moved from `src-tauri/src/translator/*`)
  - `crates/glossa-core/src/wordbook/*` (moved from `src-tauri/src/wordbook/*`)
  - `crates/glossa-core/src/platform/{mod.rs,edge_dock.rs,extractor.rs,mini_capsule.rs,ocr_win.rs,selection_hook.rs,z_order_keeper.rs,window_shell.rs}` (pure Win32/DWM/coordinator code without `tauri::WebviewWindow`)
  - `src-tauri/Cargo.toml` (depends on `glossa-core`)
  - `src-tauri/src/ipc.rs` (`pub use glossa_core::ipc::*;` + thin `#[tauri::command]` wrappers)
  - `src-tauri/src/platform/mod.rs` & `src-tauri/src/platform/window_shell_tauri.rs` (re-export `glossa_core::platform::*` + 3 `tauri::WebviewWindow` helpers)
  - `src-tauri/src/main.rs` (update imports to `glossa_core::*` / re-exports cleanly with zero behavior change)
  - `src-native/Cargo.toml` (`iced 0.13` `default-features = false` `["tiny-skia", "tokio", "svg", "advanced"]`)
  - `src-native/src/{main.rs,app.rs,theme.rs,icons.rs,tts.rs,clipboard.rs,win32_bridge.rs}`
  - Deliverables: `tickets/TKT-742-16-native-core-iced-shell-win32/penjelasan.md`, `REVIEW_TKT-742-16.md`
* **Status**: In Progress

# TKT-742-16: Shared `glossa-core` & Standalone `src-native` Iced Shell + Win32 Bridge

## 1. Acceptance Criteria
- [ ] 1. `crates/glossa-core` contains all shared config, translation pipeline, SQLite wordbook, pure `ipc::AppState`/`PlatformBridge`/DTOs, and Win32 platform logic (`EdgeDock`, `Extractor`, `MiniCapsule`, `SelectionHook`, `OcrWin`, `ZOrderKeeper`, `WindowCoordinator`), compiling cleanly with zero Tauri dependency and passing all extracted unit tests.
- [ ] 2. `src-tauri` consumes `crates/glossa-core` cleanly; `glossa.exe` Tauri + WebView2 edition retains 100% identical behavior, zero UI/Settings changes, and passes all Rust & Vitest/Vite verification gates.
- [ ] 3. Standalone `src-native` builds with `iced 0.13` (`tiny-skia`, `tokio`, `svg`, `advanced`), uses `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, renders a frameless `680x340` compact transparent Raycast Monochrome Dark/Light window (`500..1080 x 320..820`, zero black corners), and embeds vector SVGs, Windows SAPI5 TTS (`tts.rs`), and Win32 `CF_UNICODETEXT` clipboard (`clipboard.rs`).
- [ ] 4. `src-native/src/win32_bridge.rs` runs `EdgeDockWindow`, `MiniCapsuleWindow`, `SelectionHook`, `ZOrderKeeper`, global hotkeys (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`), Snap OCR trigger, and native Win32 System Tray (`Shell_NotifyIconW` + context menu) cleanly bridged to `iced::Subscription`.
- [ ] 5. Neither `src-tauri` (`src/`) nor `src-native` adds any Settings option switching between WebView2 and Native editions; 100% English UI Chrome, zero em-dashes (`U+2014`), zero decorative emojis, zero clippy warnings.

## 2. Verification Commands
```powershell
cargo test --manifest-path crates/glossa-core/Cargo.toml
cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-native/Cargo.toml
cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings
npm run typecheck
npm run test
npm run build
```

## 3. Deliverable Documentation
- Create `tickets/TKT-742-16-native-core-iced-shell-win32/penjelasan.md` (and mirror to `REVIEW_TKT-742-16.md`).
