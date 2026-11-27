# TKT-742-08 Completion Report: Windows.Media.Ocr Snap, System Tray, E2E Wiring & Release

## 1. Feature Overview

Completed Wave 4 final integration and Windows 11 release packaging for Glossa:

- **Offline Snap OCR (`src-tauri/src/platform/ocr_win.rs`)**: Implemented a DPI-aware Win32 virtual desktop capture and interactive selection overlay (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW`, crosshair cursor, darkened frozen backdrop with bright selection cutout, `Esc` / right-click / zero-area cancellation returning `ErrorCode::OcrCancelled`) wired to local Windows `Windows.Media.Ocr` (`OcrEngine::TryCreateFromUserProfileLanguages` with `en-US` fallback) running on an MTA worker thread with zero bundled Tesseract binaries.
- **Full IPC Wiring & Open at Login (`src-tauri/src/ipc.rs`)**: Replaced all remaining Wave 1 stubs by wiring `AppState` directly to `TranslatorService` (async `translate_text` + `cancel_translation` via `CancellationRegistry`), `WordbookDb` (`%APPDATA%\Glossa\wordbook.db` with safe temp fallback), `platform::extractor::copy_clean_text`, `platform::ocr_win::trigger_snap_ocr` (`tokio::task::spawn_blocking`), live `PlatformBridge` updates for `EdgeDock` / `WindowCoordinator` / DWM theme, and Windows Startup Registry sync (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Glossa`).
- **System Tray, Hotkeys & Native Win32 Lifecycle (`src-tauri/src/main.rs`)**: Configured hidden boot (`visible: false`, DWM rounded/Acrylic shell), `glossa-tray` System Tray with 100% English menu (`Open Translate`, `Open Wordbook`, `Toggle Edge Dock`, `Settings`, `Quit`), non-fatal global hotkey registration (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`), `EdgeDock` + `ZOrderKeeper` + `SelectionHook` + `MiniCapsule` orchestration, silent background `Save Word` (without waking/showing main WebView2), `150ms` blur anti-double-toggle guard, `180s` idle `ICoreWebView2_3::TrySuspend` watcher, and RAII cleanup on `Quit`.
- **Unified SolidJS Single-WebView Router (`src/App.tsx`)**: Replaced the Wave 1 Foundation Shell with a unified router connecting `TranslateView`, `WordbookView`, `SettingsView`, and `StatusNoticeView` (`ready` and `elevated`), synchronizing `document.documentElement[data-theme]`, subscribing to Tauri events (`glossa://open-translate`, `glossa://open-wordbook`, `glossa://open-settings`, `glossa://elevated-restricted`, `glossa://word-saved`, `glossa://status-warning`) strictly inside `isTauriRuntime()`, and routing Elevated Window Notice Snap OCR results directly into `TranslateView` for immediate translation.
- **E2E Integration Tests & Release Packaging (`src/__tests__/App.integration.test.tsx`)**: Added E2E integration tests covering full view navigation, live theme switching, Settings persistence, Elevated -> Snap OCR -> Translate flow, Ready notice flow, global shortcuts, and 100% English UI chrome, then built both portable `glossa.exe` and Windows 11 NSIS installer `Glossa_0.1.0_x64-setup.exe`.

## 2. Changes Breakdown

- **Created** `src-tauri/src/platform/ocr_win.rs`: Virtual desktop GDI capture, interactive selection overlay, opaque BGRA cropper, WinRT `OcrEngine` recognition, and 7 headless unit tests.
- **Modified** `src-tauri/src/platform/mod.rs`: Registered `pub mod ocr_win;` and replaced module-wide `#![allow(dead_code)]` with targeted submodule allowances for Wave 2 library helpers while enforcing strict lints on `ocr_win`.
- **Modified** `src-tauri/src/translator/mod.rs` and `src-tauri/src/wordbook/mod.rs`: Removed crate/module-wide `#![allow(dead_code)]` allowances and narrowed re-exports to active symbols.
- **Modified** `src-tauri/src/ipc.rs`: Wired `AppState` to `TranslatorService`, `WordbookDb`, `PlatformBridge`, `copy_clean_text`, `trigger_snap_ocr`, and `sync_open_at_login_registry`; updated and expanded unit tests (including end-to-end Wordbook CRUD, `PlatformBridge` forwarding, and autostart command formatting).
- **Modified** `src-tauri/src/main.rs`: Implemented `ShellRuntime`, `OwnedHotKey` RAII guard, System Tray setup, Win32 platform message-pump thread (`EdgeDock`, `ZOrderKeeper`, `WM_HOTKEY`), `SelectionHook` + `MiniCapsule` router threads, silent background `Save Word`, `WindowCoordinator` blur/pin/move/close handling, and idle `TrySuspend` watcher.
- **Modified** `src/App.tsx`: Implemented unified router (`translate`, `wordbook`, `settings`, `ready`, `elevated`), live theme sync, `isTauriRuntime()` event listener wiring, keyboard shortcuts, and Snap OCR routing.
- **Created** `src/__tests__/App.integration.test.tsx`: Added 5 E2E integration tests verifying full application flows and 100% English UI Chrome.

## 3. Architectural Rationale ("The Why")

- **Pre-captured frozen desktop DIB for Snap OCR**: Capturing the virtual desktop via `BitBlt(..., SRCCOPY | CAPTUREBLT)` before showing the overlay guarantees zero overlay border bleed into OCR pixels, supports negative multi-monitor coordinates cleanly, and avoids a second screen capture race after dismissal.
- **Opaque alpha forcing + MTA WinRT worker thread**: Desktop GDI `BitBlt` often leaves the alpha byte at `0x00`. Forcing every cropped pixel's alpha byte to `0xFF` in `crop_bgra_opaque` ensures `SoftwareBitmap::CreateCopyFromBuffer(..., Bgra8, w, h)` feeds crisp opaque glyphs to `Windows.Media.Ocr`, while executing WinRT `RecognizeAsync().get()` on a dedicated `COINIT_MULTITHREADED` thread eliminates STA re-entrancy deadlock risk.
- **Single Win32 message-pump thread for Edge Dock, ZOrderKeeper, and Global Hotkeys**: `EdgeDock`, `ZOrderKeeper` (`SetWinEventHook`), and thread-level `RegisterHotKey` all require a Win32 message loop. Co-locating them on `glossa-platform-shell` minimizes thread count, keeps idle memory low, and guarantees deterministic RAII teardown order on `Quit`.
- **Strict `isTauriRuntime()` event guard**: Dynamically importing `@tauri-apps/api/event` only when `__TAURI_INTERNALS__` is present keeps Vitest/jsdom E2E tests fast, isolated, and free of Tauri IPC mock hacks while preserving full native event delivery in the desktop app.

## 4. Testing & Verification Evidence

### Frontend (`npm run typecheck`, `npm run test`, `npm run build`)

```text
> glossa@0.1.0 typecheck
> tsc --noEmit

> glossa@0.1.0 test
> vitest run

 RUN  v3.2.7 C:/Users/rivol/orca/workspaces/Translate/tkt-742-08-ocr-e2e-release

 ✓ src/lib/__tests__/ipc.test.ts (6 tests) 31ms
 ✓ src/components/__tests__/primitives.test.tsx (3 tests) 282ms
 ✓ src/views/__tests__/TranslateView.test.tsx (10 tests) 764ms
 ✓ src/__tests__/App.integration.test.tsx (5 tests) 931ms
 ✓ src/views/__tests__/WordbookView.test.tsx (12 tests) 1263ms

 Test Files  5 passed (5)
      Tests  36 passed (36)

> glossa@0.1.0 build
> vite build

dist/index.html                  0.50 kB | gzip:  0.32 kB
dist/assets/index-i2mjPCWX.css  36.99 kB | gzip:  8.07 kB
dist/assets/event-BheC5_G1.js    1.38 kB | gzip:  0.67 kB
dist/assets/index-BOjX6iuA.js   84.97 kB | gzip: 25.67 kB
✓ built in 1.88s
```

### Backend (`cargo test` and `cargo clippy -- -D warnings`)

```text
running 123 tests
...
test platform::ocr_win::tests::clamps_region_to_multi_monitor_virtual_bounds ... ok
test platform::ocr_win::tests::crop_bgra_extracts_exact_pixels_and_forces_opaque_alpha ... ok
test platform::ocr_win::tests::dpi_scaling_scales_regions_and_clamps_below_base_dpi ... ok
test platform::ocr_win::tests::normalize_ocr_lines_joins_non_empty_and_rejects_blank ... ok
test platform::ocr_win::tests::normalizes_drag_coordinates_in_any_direction_and_negative_monitors ... ok
test platform::ocr_win::tests::win32_rect_conversion_preserves_coordinates ... ok
test platform::ocr_win::tests::zero_area_and_cancelled_outcomes_map_to_ocr_cancelled ... ok
test ipc::tests::autostart_command_quotes_executable_path_cleanly ... ok
test ipc::tests::pinned_flag_and_platform_bridge_notifications_forward_cleanly ... ok
test ipc::tests::wired_wordbook_and_clipboard_validation_work_end_to_end ... ok
...
test result: ok. 123 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s

Checking glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-08-ocr-e2e-release\src-tauri)
Finished `dev` profile [unoptimized + debuginfo] target(s) in 6.33s
```

### Release Binary & Windows 11 NSIS Installer (`CARGO_TARGET_DIR=C:/Users/rivol/Kantor/Translate/src-tauri/target`)

```text
CARGO_RELEASE_EXIT=0
TAURI_BUILD_EXIT=0

FullName : C:\Users\rivol\Kantor\Translate\src-tauri\target\release\glossa.exe
Length   : 7600640
MB       : 7.249

FullName : C:\Users\rivol\Kantor\Translate\src-tauri\target\release\bundle\nsis\Glossa_0.1.0_x64-setup.exe
Length   : 2726153
MB       : 2.6
```

## 5. Security & Breaking Changes Check

- **Zero low-level global hooks**: Confirmed zero occurrences of `WH_MOUSE_LL` or `WH_KEYBOARD_LL`; uses only out-of-context `SetWinEventHook` and Win32 `RegisterHotKey`.
- **Zero foreground app-name tracking**: No foreground process/window executable names are queried or persisted.
- **No arbitrary shell execution**: `Open at Login` writes only the quoted current executable path directly to `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Glossa` via Win32 Registry APIs with RAII `RegCloseKey`.
- **Documented `unsafe` invariants & RAII guards**: Every Win32/GDI/COM/Registry handle in `ocr_win.rs`, `ipc.rs`, and `main.rs` is wrapped in an RAII Drop guard (`ScreenDcGuard`, `MemoryDcGuard`, `DibSectionGuard`, `PenGuard`, `MtaComGuard`, `OwnedRegKey`, `OwnedHotKey`) with explicit `// SAFETY:` comments.
- **Strict Hygiene**: Verified 100% English UI Chrome (including System Tray items), zero `any` / `@ts-ignore` / `@ts-expect-error`, zero em-dashes (`U+2014`), zero decorative emojis, and zero breaking changes to the Wave 1-3 IPC contract.
