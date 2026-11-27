# TKT-742-05: Win32 Magnetic Edge Dock, Z-Order Keeper & Window Shell

## 1. Feature Overview

Implemented the native Windows 11 platform layer for Glossa inside `src-tauri/src/platform/`:

- **Magnetic Edge Dock (`src-tauri/src/platform/edge_dock.rs`)**: Native `44x44` DIP Win32 Layered Window (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) scaled cleanly per monitor/window DPI (`GetDpiForMonitor` / `GetDpiForWindow`). Renders only the Smoked Glass (`#2A2A2A` -> `#171717`, pure neutral `R == G == B`) surface and the Folded Monolith `G` mark (`#F5F5F5`) with zero text labels and zero extra WebViews. Supports `<4px` DIP toggle clicks without moving the dock, `>=4px` DIP circular puck (`9999px`) dragging, magnetic `460ms` `cubic-bezier(0.22, 1, 0.36, 1)` snap to the nearest horizontal half of `MonitorFromPoint` `rcWork` (`0 9999px 9999px 0` on Left, `9999px 0 0 9999px` on Right), vertical `Y` clamping with normalized `y_ratio` reuse via `crate::config::clamp_dock_y_ratio`, `6px` DIP Idle Edge Peek after `3s` idle (restoring to `0px` on hover/drag), and `WM_DISPLAYCHANGE` / `WM_DPICHANGED` re-clamping.
- **Z-Order Keeper (`src-tauri/src/platform/z_order_keeper.rs`)**: Out-of-context `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` watcher (zero `WH_MOUSE_LL`, zero `WH_KEYBOARD_LL`, zero foreground process-name inspection) that re-asserts `SetWindowPos(dock_hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)` on external foreground transitions with strict RAII `Drop` cleanup (`UnhookWinEvent` and registry removal).
- **Window Shell (`src-tauri/src/platform/window_shell.rs`)**: Windows 11 DWM rounded corner, immersive dark mode, and optional system backdrop styling (`DwmSetWindowAttribute`), deterministic Pop-up anchoring (`Pinned` > `Edge Dock` `12` DIP inward > `Selection / Cursor` `10` DIP below with flip-above when bottom-clipped, always clamped to `rcWork`), `WindowCoordinator` state machine with `150ms` `last_blur_hide_ms` anti-double-toggle guard (`pinned == true` blocks blur auto-hide), and safe `ICoreWebView2_3::TrySuspend` / `Resume` helpers after `180s` hidden.

## 2. Changes Breakdown

Commit: `bebc79a` (`feat(platform): implement win32 magnetic edge dock, z-order keeper, and window shell`)

| File | Action | Summary |
| :--- | :--- | :--- |
| `src-tauri/src/platform/mod.rs` | Modified | Added `#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08` and exported `pub mod edge_dock;`, `pub mod window_shell;`, and `pub mod z_order_keeper;`. |
| `src-tauri/src/platform/edge_dock.rs` | Created | Native Win32 layered Edge Dock window, RAII `HwndGuard` / `MemoryDcGuard` / `DibSurfaceGuard`, 4x4 supersampled premultiplied BGRA Smoked Glass + Folded Monolith `G` rasterizer, `PointerDragState`, `SnapAnimation` (`cubic-bezier(0.22, 1, 0.36, 1)`), `edge_peek_offset`, `reclamp_for_display_change`, and 11 unit tests. |
| `src-tauri/src/platform/z_order_keeper.rs` | Created | Out-of-context `EVENT_SYSTEM_FOREGROUND` hook, RAII `WinEventHookGuard` and `ZOrderKeeper`, `reassert_topmost`, pure `should_reassert_topmost` predicate, and 5 unit tests. |
| `src-tauri/src/platform/window_shell.rs` | Created | Shared `PointPx`/`SizePx`/`RectPx`, `monitor_metrics_for_point`, `apply_dwm_window_shell`, `apply_dwm_to_webview_window`, `compute_popup_anchor`, `clamp_popup_to_work_area`, `WindowCoordinator`, RAII COM `RawComGuard` + `TrySuspendHandlerObject` for `ICoreWebView2_3::TrySuspend`/`Resume`, and 11 unit tests. |

No forbidden files were modified (`Cargo.toml`, `Cargo.lock`, `main.rs`, `ipc.rs`, `config.rs`, `translator/*`, `wordbook/*`, and `src/*` remain untouched).

## 3. Architectural Rationale ("The Why") & Gap Findings

1. **Headless Pure Math Separation**: All DPI scaling, magnetic half-screen snapping, `cubic-bezier(0.22, 1, 0.36, 1)` easing, `4px` click-vs-drag transitions, `6px` Idle Edge Peek shifts, Pop-up clamping/flipping, `150ms` blur cooldowns, `180s` suspend transitions, and pixel rasterization are implemented as pure deterministic functions independent of live HWNDs so `cargo test` validates every invariant reliably in headless CI.
2. **Gap Finding 1 (`Win32_Graphics_Dxgi_Common` & `Win32_UI_Controls` omitted in frozen `Cargo.toml`)**:
   - In `windows = "0.58"`, `ID2D1Factory::CreateDCRenderTarget` and `D2D1_PIXEL_FORMAT` are feature-gated behind `Win32_Graphics_Dxgi_Common`, and `WM_MOUSEHOVER`/`WM_MOUSELEAVE` are gated behind `Win32_UI_Controls`. Because `src-tauri/Cargo.toml` is frozen across parallel Wave 2 tickets:
     - `edge_dock.rs` renders the `44x44` DIP premultiplied 32-bit BGRA DIB directly using a 4x4 supersampled SDF + Folded Monolith `G` polygon rasterizer (`rasterize_dock_bgra`) presented via `UpdateLayeredWindow(ULW_ALPHA)`. This eliminates Direct2D GPU context overhead (keeping Edge Dock memory well under `50 KB` vs the `300 KB` budget), avoids device-lost edge cases on RDP/monitor hotplug, and enables direct pixel-level monochrome/alpha unit tests.
     - `WM_MOUSEHOVER` (`0x02A1`) and `WM_MOUSELEAVE` (`0x02A3`) are defined as standard WinUser constants.
3. **Gap Finding 2 (`webview2-com` transitive dependency for `ICoreWebView2_3::TrySuspend`)**:
   - `tauri::WebviewWindow::with_webview` yields `webview2_com::ICoreWebView2Controller` from a transitive dependency (`webview2-com 0.39.1` / `windows-core 0.62.2`) while `glossa` depends directly on `windows 0.58.0`. Without modifying `Cargo.toml`, `window_shell.rs` uses verified WebView2 COM IIDs (`ICoreWebView2_3` and `ICoreWebView2TrySuspendCompletedHandler`) and vtable offsets (slots 68 and 69) through an RAII `RawComGuard` and a ref-counted COM completion handler. Busy/declined `TrySuspend` calls log and reset state to `Active` cleanly without ever blocking wake-up.
4. **Strict RAII Ownership**: Every Win32/COM resource (`HWND`, `HDC`, `HBITMAP`, `HWINEVENTHOOK`, and raw COM pointers) is wrapped in a `Drop` guard; `EdgeDockWindowState` is reclaimed inside `WM_NCDESTROY` alongside `KillTimer` cleanup.

## 4. Testing & Verification Evidence

All commands were executed inside `C:\Users\rivol\orca\workspaces\Translate\tkt-742-05-win32-edge-dock` using the workspace MinGW toolchain and shared `CARGO_TARGET_DIR`.

### 4.1 `cargo test --manifest-path src-tauri/Cargo.toml platform::`

```text
running 27 tests
test platform::edge_dock::tests::corner_radii_match_left_right_and_dragging_puck_silhouettes ... ok
test platform::edge_dock::tests::display_change_reclamps_saved_position_inside_smaller_work_area ... ok
test platform::edge_dock::tests::dock_size_scales_cleanly_across_dpi_levels ... ok
test platform::edge_dock::tests::idle_edge_peek_shifts_6_dip_toward_edge_and_restores_on_hover ... ok
test platform::edge_dock::tests::docked_x_flushes_to_work_area_edges ... ok
test platform::edge_dock::tests::pointer_at_or_above_4px_drags_and_snaps_magnetically_on_release ... ok
test platform::edge_dock::tests::cubic_bezier_snap_ease_matches_fast_out_curve_and_is_monotonic ... ok
test platform::edge_dock::tests::pointer_below_4px_threshold_clicks_without_moving_dock ... ok
test platform::edge_dock::tests::snap_side_picks_shortest_horizontal_half_across_multi_monitor_coords ... ok
test platform::window_shell::tests::com_try_suspend_handler_invokes_callback_and_releases_cleanly ... ok
test platform::window_shell::tests::apply_dwm_rejects_null_hwnd ... ok
test platform::window_shell::tests::edge_dock_left_places_12_dip_inward_at_96_and_150_dpi ... ok
test platform::window_shell::tests::edge_dock_right_places_12_dip_inward_from_right_edge ... ok
test platform::edge_dock::tests::snap_animation_reaches_target_at_460ms ... ok
test platform::window_shell::tests::pinned_mode_suppresses_blur_auto_hide ... ok
test platform::window_shell::tests::blur_cooldown_suppresses_double_toggle_within_150ms ... ok
test platform::window_shell::tests::pinned_anchor_takes_priority_and_clamps_to_work_area ... ok
test platform::window_shell::tests::wakeup_during_in_flight_suspend_never_gets_stuck_suspended ... ok
test platform::window_shell::tests::secondary_monitor_negative_coordinates_clamp_cleanly ... ok
test platform::window_shell::tests::suspend_state_transitions_after_180s_and_recovers_on_busy_or_wakeup ... ok
test platform::z_order_keeper::tests::reassert_topmost_rejects_null_hwnd ... ok
test platform::window_shell::tests::selection_places_10_dip_below_and_flips_above_when_bottom_clipped ... ok
test platform::z_order_keeper::tests::reasserts_on_external_foreground_transition ... ok
test platform::z_order_keeper::tests::start_rejects_null_hwnd ... ok
test platform::z_order_keeper::tests::suppresses_reassert_for_self_null_or_other_events ... ok
test platform::z_order_keeper::tests::registry_deduplicates_and_cleans_up_handles ... ok
test platform::edge_dock::tests::rasterizer_enforces_neutral_smoked_glass_silhouettes_and_monolith_g ... ok

test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 22 filtered out; finished in 0.02s
```

### 4.2 `cargo test --manifest-path src-tauri/Cargo.toml`

```text
running 49 tests
...
test result: ok. 49 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
```

### 4.3 `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`

```text
    Checking glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-05-win32-edge-dock\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 4.65s
```

### 4.4 Static Invariant Audit

```text
Em-dash check: CLEAN (0 matches)
Win32 hook/privacy check: CLEAN (0 matches)
```

## 5. Security, Invariants & Breaking Changes Check

- **Zero Low-Level Global Hooks**: Confirmed zero usage of `WH_MOUSE_LL`, `WH_KEYBOARD_LL`, or `SetWindowsHookEx`. Topmost tracking uses out-of-context `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` with `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS`.
- **Zero Process/App Name Tracking**: Confirmed zero calls to `QueryFullProcessImageName`, `GetModuleFileNameEx`, or any process-name inspection.
- **Zero Focus Stealing & Zero Alt+Tab Pollution**: Edge Dock uses `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, `SW_SHOWNOACTIVATE`, and returns `MA_NOACTIVATE` on `WM_MOUSEACTIVATE`.
- **Zero Breaking Changes**: Existing `config.rs` and `ipc.rs` contracts (`DockSide`, `EdgeDockConfig`, `clamp_dock_y_ratio`, `ErrorCode`, `GlossaError`) are reused directly without schema or signature changes. Ready for wiring in `TKT-742-08`.
