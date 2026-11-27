# TKT-742-04: Win32 Zero-History Extractor, UIPI Admin Check & Selection Capsule

## 1. Feature Overview
Implemented the Windows native selection-capture and floating Selection Mini-Capsule platform layer under `src-tauri/src/platform/`:
- **UIPI Elevation Guard & Zero-History Extractor (`extractor.rs`)**: Detects elevated foreground windows before any input synthesis (`is_foreground_elevated`), attempts COM `IUIAutomationTextPattern::GetSelection` first without touching the clipboard, and falls back to `SendInput(Ctrl+C)` with explicit `VK_MENU` release, 3x 10ms clipboard lock retries, Windows Clipboard History exclusion markers (`ExcludeClipboardContentFromMonitorProcessing` and `CanIncludeInClipboardHistory = DWORD(0)`), `GetClipboardSequenceNumber()` polling up to 180ms, and RAII restoration of the user's prior `CF_UNICODETEXT`. Also exposes `copy_clean_text(text)` for Glossa's copy-only primary action.
- **Out-of-Context Selection Watcher (`selection_hook.rs`)**: Installs `SetWinEventHook` strictly for `EVENT_OBJECT_TEXTSELECTIONCHANGED` and `EVENT_SYSTEM_SCROLLINGSTART` with `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS` (zero `WH_MOUSE_LL`, zero `WH_KEYBOARD_LL`), applies an 80ms debounce window, verifies `GetCursorInfo() == IDC_IBEAM`, filters empty and pure-code-symbol selections, and cleans up hooks and threads via RAII `Drop`.
- **Native Selection Mini-Capsule (`mini_capsule.rs`)**: Renders a 34px Raycast Monochrome Smoked Glass (`#252525 -> #141414`, pure neutral `R == G == B`) layered window (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) displaying `[ G Translate Alt+Q | Save Word ]` anchored 6px below selection/cursor and strictly clamped inside `MonitorFromPoint` `rcWork` (flipping 6px above near bottom edges/taskbar). Clicking `Save Word` flips the label to `Saved` for 900ms without stealing focus or opening the main pop-up; outside click, scroll, typing, and 6s idle dismiss the capsule cleanly.

## 2. Changes Breakdown
- [src-tauri/src/platform/mod.rs](src-tauri/src/platform/mod.rs): Added `#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08` and additive exports `pub mod extractor;`, `pub mod mini_capsule;`, and `pub mod selection_hook;`.
- [src-tauri/src/platform/extractor.rs](src-tauri/src/platform/extractor.rs): Implemented `is_foreground_elevated`, `extract_selected_text`, `try_extract_via_uia`, `copy_clean_text`, pure testable helpers (`is_uipi_restricted`, `guard_elevation`, `evaluate_sequence_poll`, `is_noise_or_empty`, `normalize_extracted_text`, `encode_utf16_nul`, `decode_utf16_nul`, `ClipboardSnapshotState`), and RAII wrappers (`OwnedHandle`, `ComGuard`, `ClipboardLock`, `OwnedGlobalMem`, `GlobalLockGuard`, `ClipboardBackupGuard`), plus 8 unit tests.
- [src-tauri/src/platform/selection_hook.rs](src-tauri/src/platform/selection_hook.rs): Implemented `SelectionHookHandle`, `OwnedWinEventHook`, `SelectionDebouncer`, `is_cursor_ibeam`, `is_ibeam_cursor_match`, `should_surface_selection`, and Win32 thread message loop with clean `WM_QUIT` teardown, plus 4 unit tests.
- [src-tauri/src/platform/mini_capsule.rs](src-tauri/src/platform/mini_capsule.rs): Implemented `MiniCapsuleHandle`, `OwnedHwnd`, `OwnedMemDc`, `OwnedDib`, `SelectedGdiObject`, `OwnedFont`, `CapsuleStateMachine`, `compute_capsule_placement`, `hit_test_capsule`, `rasterize_capsule_chrome`, `draw_premultiplied_text`, and `UpdateLayeredWindow` presentation, plus 7 unit tests.

## 3. Architectural Rationale ("The Why")
- **Early UIPI Detection**: Checking `OpenProcessToken` + `GetTokenInformation(TokenElevation)` (and treating `ERROR_ACCESS_DENIED` from a standard-user process as restricted) immediately returns `ErrorCode::ElevatedWindowRestricted` so Glossa never hangs 180ms waiting on UIPI-blocked `SendInput` and can direct users to `Snap OCR [Alt+Shift+Q]`.
- **Zero-History Clipboard Fallback & Nuances**:
  - `IUIAutomationTextPattern::GetSelection` is attempted first on an STA COM guard (`RPC_E_CHANGED_MODE` handled without unbalanced `CoUninitialize`), keeping the clipboard untouched in native Win32/Edge/UIA controls.
  - Because `SendInput(Ctrl+C)` requires the target application to open the clipboard itself, our clipboard backup lock is released before synthesizing `Ctrl+C`, while `ClipboardBackupGuard` stays armed across the entire extraction scope so even timeouts or errors restore prior `CF_UNICODETEXT` with exclusion markers set.
  - When triggered from `Alt+Q`, releasing `VK_MENU` / `VK_LMENU` / `VK_RMENU` before `Ctrl+C` prevents target apps from interpreting `Ctrl+Alt+C`.
  - Ownership of `HGLOBAL` buffers allocated with `GlobalAlloc(GMEM_MOVEABLE, ...)` is guarded by `OwnedGlobalMem`, which calls `windows::Win32::Foundation::GlobalFree` on drop unless disarmed after `SetClipboardData` succeeds.
- **Zero Global Hooks & Zero Lag**: `selection_hook.rs` uses strictly out-of-context `SetWinEventHook` (`EVENT_OBJECT_TEXTSELECTIONCHANGED`, `EVENT_SYSTEM_SCROLLINGSTART`). Outside-click and typing dismissal in `mini_capsule.rs` run on a transient 25ms `WM_TIMER` active only while the capsule is visible (at most 6s), producing zero global input hooks and 0% idle CPU when hidden.
- **Premultiplied BGRA SDF Rasterizer + GDI Alpha Mask**: In `windows = "0.58"`, `ID2D1DCRenderTarget` and `D2D1_RENDER_TARGET_PROPERTIES` are gated behind `Win32_Graphics_Dxgi_Common`, which is not enabled in the locked `src-tauri/Cargo.toml`. Rasterizing the 248x34 pill chrome with an analytical SDF into a 32-bit top-down `CreateDIBSection` and compositing Segoe UI text via a scratch grayscale alpha mask avoids GDI's alpha-zeroing artifact on `UpdateLayeredWindow`, keeps `Cargo.toml` untouched, keeps Selection Capsule RAM well below 300 KB, renders in sub-millisecond time, and enables headless pixel verification in `cargo test`.

## 4. Testing & Verification Evidence
All verification commands were executed in `C:/Users/rivol/orca/workspaces/Translate/tkt-742-04-win32-selection-pill` against the shared target directory with zero warnings and 100% passing tests.

### `cargo test --manifest-path src-tauri/Cargo.toml platform::`
```text
running 19 tests
test platform::mini_capsule::tests::hit_test_respects_pill_corners_and_center_divider ... ok
test platform::extractor::tests::guard_elevation_returns_elevated_window_restricted_error ... ok
test platform::extractor::tests::copy_clean_text_rejects_empty_input_without_touching_clipboard ... ok
test platform::mini_capsule::tests::placement_clamps_left_and_right_edges_strictly_inside_rc_work ... ok
test platform::mini_capsule::tests::placement_positions_6px_below_anchor_and_centers_horizontally ... ok
test platform::mini_capsule::tests::save_word_click_shows_saved_for_900ms_without_closing_and_idle_dismisses_at_6s ... ok
test platform::extractor::tests::uipi_restricts_only_standard_user_targeting_elevated_or_denied ... ok
test platform::extractor::tests::clipboard_snapshot_raii_restores_on_drop_and_early_return ... ok
test platform::mini_capsule::tests::placement_flips_6px_above_when_near_bottom_edge_or_taskbar ... ok
test platform::extractor::tests::noise_filter_accepts_english_indonesian_and_unicode_words ... ok
test platform::extractor::tests::utf16_roundtrip_preserves_unicode_and_strips_nul ... ok
test platform::extractor::tests::sequence_poll_decision_handles_change_continue_and_timeout ... ok
test platform::mini_capsule::tests::translate_click_and_scroll_typing_dismiss_cleanly ... ok
test platform::extractor::tests::noise_filter_rejects_empty_whitespace_and_pure_code_symbols ... ok
test platform::selection_hook::tests::debouncer_coalesces_events_within_80ms_and_emits_after_threshold ... ok
test platform::selection_hook::tests::ibeam_cursor_check_requires_visible_matching_handle ... ok
test platform::selection_hook::tests::scroll_start_cancels_pending_debounced_selection ... ok
test platform::selection_hook::tests::selection_surface_filter_blocks_empty_and_pure_code_symbols ... ok
test platform::mini_capsule::tests::rasterizer_produces_transparent_corners_and_neutral_smoked_glass_gradient ... ok

test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 22 filtered out; finished in 0.01s
```

### `cargo test --manifest-path src-tauri/Cargo.toml`
```text
running 41 tests
...
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

### `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`
```text
    Checking glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-04-win32-selection-pill\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 8.28s
```

## 5. Security & Breaking Changes Check
- **Zero Low-Level Global Hooks**: Confirmed zero usage of `WH_MOUSE_LL` or `WH_KEYBOARD_LL`; only out-of-context `SetWinEventHook` is used.
- **Zero Process/App Name Tracking**: Confirmed no foreground process name, executable path, or window title is queried or stored in any struct; only PID-to-`TokenElevation` boolean inspection is performed for UIPI safety.
- **Copy-Only Model**: `copy_clean_text` writes clean UTF-16LE text without synthesizing `Ctrl+V` or auto-pasting into external windows.
- **RAII Resource Safety**: Every Win32 `HANDLE`, `HWINEVENTHOOK`, `HWND`, `HDC`, `HBITMAP`, `HFONT`, `HGLOBAL`, clipboard lock, COM STA session, and worker thread is wrapped in a `Drop` guard.
- **Strict Blast Radius & Zero Breaking Changes**: Only `src-tauri/src/platform/{mod,extractor,selection_hook,mini_capsule}.rs` and the ticket documentation files were modified or created. `Cargo.toml`, `main.rs`, `ipc.rs`, `config.rs`, and all frontend files remain untouched.
