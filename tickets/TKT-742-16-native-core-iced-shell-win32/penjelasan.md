# TKT-742-16: Shared `glossa-core` Extraction & Standalone Native Iced Shell (`glossa-native.exe`)

## Feature Overview
Extracted all Tauri-independent Glossa backend and Win32 platform modules into a standalone shared crate (`crates/glossa-core`) consumed by both the existing Tauri v2 + WebView2 edition (`src-tauri/` -> `glossa.exe`) and a brand-new standalone pure-Rust native GUI edition (`src-native/` -> `glossa-native.exe`) built with `iced 0.13` (`tiny-skia` software renderer).

Both editions remain strictly separate standalone binaries with zero edition-switcher UI or Settings option mentioning Native vs WebView2.

## Changes Breakdown

### Part A: `crates/glossa-core` Extraction & `src-tauri` Thin Integration
- **`.gitignore`**: Added `crates/glossa-core/target/` and `src-native/target/`.
- **`crates/glossa-core/Cargo.toml` & `crates/glossa-core/src/lib.rs`**: Standalone library crate exporting `config`, `ipc`, `platform`, `translator`, and `wordbook` with zero `tauri` dependencies.
- **Moved modules (`git mv` from `src-tauri/src/`)**:
  - `crates/glossa-core/src/config.rs`
  - `crates/glossa-core/src/translator/*` (`mod.rs`, `gtx_client.rs`, `lang_detect.rs`, `llm_client.rs`, `sanitizer.rs`, `tech_shield.rs`, `tone_style.rs`)
  - `crates/glossa-core/src/wordbook/*` (`mod.rs`, `db.rs`)
  - `crates/glossa-core/src/platform/{edge_dock,extractor,mini_capsule,ocr_win,selection_hook,z_order_keeper}.rs`
- **Split `window_shell.rs`**:
  - `crates/glossa-core/src/platform/window_shell.rs`: Pure Win32/DWM styling (`apply_dwm_window_shell`), `MonitorMetrics`, `compute_popup_anchor`, `WindowCoordinator`, and 12 unit tests.
  - `src-tauri/src/platform/window_shell_tauri.rs`: Tauri-specific `apply_dwm_to_webview_window`, `try_suspend_webview`, `resume_webview`, `ICoreWebView2_3` COM vtable bridge, and its unit test.
  - `src-tauri/src/platform/mod.rs`: Re-exports `glossa_core::platform` modules and merges `window_shell` (`glossa_core::platform::window_shell::*` + `window_shell_tauri::*`).
- **Split `ipc.rs`**:
  - `crates/glossa-core/src/ipc.rs`: Shared wire DTOs, `ErrorCode`, `GlossaError`, `PlatformBridge`, `AppState` (including shared checked helpers `translate_request`, `save_word_checked`, `query_wordbook_page`, `delete_word_checked`, `save_config_with_sync`), Windows Run registry autostart helpers, and 12 unit tests.
  - `src-tauri/src/ipc.rs`: Re-exports `glossa_core::ipc::*` and keeps thin `#[tauri::command]` wrappers.
- **`src-tauri/Cargo.toml` & `src-tauri/src/main.rs`**: Updated to depend on `glossa-core = { path = "../crates/glossa-core" }` with identical runtime behavior and zero frontend edits.

### Part B: Standalone Native Edition (`src-native/` -> `glossa-native.exe`)
- **`src-native/Cargo.toml`**: Standalone `glossa-native` binary crate using `iced = "0.13"` (`default-features = false`, `["tiny-skia", "tokio", "svg", "advanced"]`), `glossa-core`, `tokio`, `serde`, `serde_json`, `windows = "0.58"`, and release size optimization (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`).
- **`src-native/src/theme.rs`**: Raycast Monochrome Dark (`#252525` -> `#191919` -> `#141414`, pure `R == G == B`) and Light (`#FFFFFF` -> `#FAFAFB` -> `#F5F5F7`) token palette, widget style closures, and unit tests verifying `R == G == B` neutrality and WCAG AA contrast (`>= 4.5:1`).
- **`src-native/src/icons.rs`**: 16 embedded monochrome vector SVGs (`LogoG`, `Swap`, `Pin`, `PinFilled`, `Bookmark`, `Wordbook`, `Settings`, `MinimizeBar`, `Speaker`, `CloseX`, `Trash`, `Search`, `ChevronLeft`, `ChevronDown`, `Check`, `AlertTriangle`) with unit tests verifying valid SVG structure.
- **`src-native/src/clipboard.rs`**: Native Win32 UTF-16 (`CF_UNICODETEXT`) clipboard writer backed by `glossa_core::platform::extractor::copy_clean_text`.
- **`src-native/src/tts.rs`**: Non-blocking Windows SAPI5 (`ISpVoice`) speaker helper running on a dedicated COM STA worker thread with `SPF_ASYNC | SPF_PURGEBEFORESPEAK` and graceful fallback.
- **`src-native/src/win32_bridge.rs`**: Dedicated background Win32 platform thread running `RegisterHotKey` (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`), native Win32 System Tray (`Shell_NotifyIconW` + `CreatePopupMenu` with `Open Glossa`, `Wordbook`, `Settings`, `Dock Left`, `Dock Right`, `Quit` and programmatic 32x32 Folded Monolith `G` `HICON`), `EdgeDock`, `ZOrderKeeper`, `SelectionHookHandle`, `MiniCapsuleHandle`, `ocr_win::trigger_snap_ocr`, and silent wordbook saves, bridged into Iced via `tokio::sync::mpsc::UnboundedSender<NativeShellEvent>`.
- **`src-native/src/main.rs` & `src-native/src/app.rs`**:
  - `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.
  - Frameless transparent `680x340` compact window (`min 500x320`, `max 1080x820`, `undecorated_shadow: false`, `exit_on_close_request: false`, `visible: false` at boot).
  - Raw Win32 `HWND` acquisition via `iced::window::get_oldest()` + `iced::window::run_with_handle`, applying `WS_EX_TOOLWINDOW`, `apply_dwm_window_shell`, `HWND_TOPMOST` pinning, deterministic `WindowCoordinator` anchoring (`Pinned > Edge Dock > Selection / Cursor` inside `rcWork`), drag-to-move, and smooth hide/show without process exit on blur or close.
  - Complete Header (`G` mark, dynamic title, `Casual`/`Formal` tone pills on `ID->EN`, `Tech-Safe` toggle, `Pin` toggle), Body router (`Translate`, `Wordbook`, `Settings`, `StatusNotice`), Footer (`Wordbook`, `Settings`, `Hide Window`, `Copy Translation [Enter] | Save [Ctrl+S]`), and keyboard shortcuts (`Esc`, `Enter`, `Ctrl+S`, `Alt+S`, `Alt+W`).

## Architectural Rationale ("The Why")
1. **No Root Cargo Workspace**: Connecting `src-tauri` and `src-native` via `glossa-core = { path = "../crates/glossa-core" }` keeps independent `Cargo.lock` graphs and avoids `tauri` / `iced` feature unification or build-script conflicts while sharing 100% of business logic and Win32 hooks.
2. **Direct Win32 `HWND` + `tiny-skia`**: Using `iced 0.13` with `tiny-skia` avoids GPU driver/WebView2 memory overhead, while `iced::window::run_with_handle` exposes the underlying Win32 `HWND` so `glossa-core`'s DWM corner/border suppression, `WS_EX_TOOLWINDOW`, `HWND_TOPMOST`, and `rcWork`-clamped anchoring work identically to the Tauri edition.
3. **Dedicated SAPI5 STA Worker & Tray Owner Window**: Keeping COM `ISpVoice` on a single dedicated STA thread and `Shell_NotifyIconW` on the Win32 platform message-loop thread ensures the Iced UI loop never blocks on COM initialization or Win32 popup menus.

## Testing & Verification Evidence
All commands were executed inside `C:/Users/rivol/orca/workspaces/Translate/tkt-742-16-native-core-iced-shell-win32` with `stable-x86_64-pc-windows-gnu` (WinLibs GCC) after the final edit:

- `cargo test --manifest-path crates/glossa-core/Cargo.toml`: **159 passed, 0 failed**
- `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings`: **0 warnings, exit 0**
- `cargo test --manifest-path src-tauri/Cargo.toml`: **7 passed, 0 failed** (159 + 7 = 166 total, matching exact pre-extraction baseline)
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: **0 warnings, exit 0**
- `cargo test --manifest-path src-native/Cargo.toml`: **10 passed, 0 failed**
- `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings`: **0 warnings, exit 0**
- `npm run typecheck`: **exit 0**
- `npm run test`: **5 test files, 49 passed, 0 failed**
- `npm run build`: **built in 1.80s, exit 0**
- Em-dash (`\u2014`) grep across `src-native/src/*.rs`, `crates/glossa-core/src/**/*.rs`, `src-tauri/src/**/*.rs`: **0 matches**

## Security & Breaking Changes Check
- Zero `WH_MOUSE_LL` or `WH_KEYBOARD_LL` low-level hooks (`SetWinEventHook` + `RegisterHotKey` only).
- Zero foreground process/application name tracking.
- Copy-only action model (`Copy Translation [Enter]`), zero `Ctrl+V` injection.
- Zero changes to `src/` SolidJS frontend or `glossa.exe` Settings.
- Zero edition switcher or mention of WebView2 vs Native in either edition.
- Zero `unsafe` regressions: all new Win32/COM calls in `src-native` (`Shell_NotifyIconW`, `CreateIconIndirect`, `CoInitializeEx`, `ISpVoice`, `SetWindowPos`, `ShowWindow`, `GetWindowRect`) are wrapped in RAII `Drop` guards and annotated with `// SAFETY:` comments.
