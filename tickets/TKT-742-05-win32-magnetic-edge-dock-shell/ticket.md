---
id: TKT-742-05-win32-magnetic-edge-dock-shell
title: Win32 Magnetic Edge Dock, Z-Order Keeper & Window Shell
status: DONE
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 2
depends_on: [TKT-742-01-foundation-tauri-solid-tokens]
tags: [rust, win32, edge-dock, topmost, acrylic, webview2]
---

* **Type**: Backend / Windows Platform
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/platform/edge_dock.rs`, `src-tauri/src/platform/z_order_keeper.rs`, `src-tauri/src/platform/window_shell.rs`
* **Status**: Done

# TKT-742-05: Win32 Magnetic Edge Dock, Z-Order Keeper & Window Shell

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Implement `edge_dock.rs`: Native Win32 Layered Window (`44x44` DIP, `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) rendering Smoked Glass (`#2A2A2A -> #171717`) + Folded Monolith G mark (NO text labels).
- [ ] **Step 2:** Implement drag physics & shape morphing: `4px` click-vs-drag threshold, circular `9999px` puck mid-drag, magnetic spring snap (`cubic-bezier(0.22, 1, 0.36, 1)` ease curve across `460ms`) to nearest horizontal half of `rcWork`, `0 9999px 9999px 0` (left flush) vs `9999px 0 0 9999px` (right flush), free vertical `Y` slide inside `rcWork`, and optional `6px` Idle Edge Peek.
- [ ] **Step 3:** Implement `z_order_keeper.rs`: `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` re-asserting `SetWindowPos(HWND_TOPMOST, ..., SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)` whenever another app is maximized or focused.
- [ ] **Step 4:** Implement `window_shell.rs`: Windows 11 DWM Acrylic/rounded-corner styling, deterministic Pop-up anchor placement (`Pinned` > `Edge Dock` > `Selection Cursor` clamped to `rcWork`), `150ms` `last_blur_hide_ms` race guard, and `ICoreWebView2_3::TrySuspend` after `3` minutes hidden.
- [ ] **Step 5:** Add pure-Rust geometry/snap/anchor unit tests and verify `cargo test` + `cargo clippy -- -D warnings`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Pengguna menginginkan handle logo Glossa (`G`) bergaya tab *game booster* ponsel yang menempel paling atas di tepi kiri (`rounded-r-full`) atau kanan (`rounded-l-full`) layar Windows 11, halus saat digeser kiri-kanan dan naik-turun, tidak pernah tertimpa jendela aplikasi kerja harian, serta pop-up utama yang muncul tepat di tempat yang logis dan hemat RAM (`TrySuspend`).
- **End Goal:** Modul Win32 `EdgeDock` + `ZOrderKeeper` + `WindowShell` super-ringan (`< 300 KB` untuk Edge Dock native) dengan kontrol penuh DPI multi-monitor dan nol konflik fokus.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src-tauri/src/platform/edge_dock.rs`
  - `src-tauri/src/platform/z_order_keeper.rs`
  - `src-tauri/src/platform/window_shell.rs`
- **Forbidden Files / Directories:**
  - DO NOT modify `extractor.rs`, `selection_hook.rs`, `mini_capsule.rs`, `ocr_win.rs`, `translator/*`, `wordbook/*`, or `src/*`.
- **Dependencies:**
  - `windows` crate + `tauri` window/WebView2 COM handles (`main_window.with_webview(...)`).

## 3. Acceptance Criteria
- [ ] 1. `edge_dock.rs` creates a `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` Win32 window (`44x44` logical px scaled cleanly per `GetDpiForMonitor`). Never appears in `Alt+Tab` and never steals keyboard focus.
- [ ] 2. Pointer interaction honors `4px` movement threshold: drag >= 4px switches visual corner radius to full circle (`9999px`) tracking cursor 1:1; release snaps magnetically along the shortest horizontal half of current monitor `rcWork` (Left -> `0 9999px 9999px 0` with `x = rcWork.left`; Right -> `9999px 0 0 9999px` with `x = rcWork.right - width`); click < 4px emits toggle event without changing dock position.
- [ ] 3. `Idle Edge Peek` shifts window `6px` toward screen edge after `3s` of mouse-away idle and smoothly extends back to `0px` on `WM_MOUSEHOVER` / drag.
- [ ] 4. `z_order_keeper.rs` monitors `EVENT_SYSTEM_FOREGROUND` (NO `WH_MOUSE_LL`!) and immediately runs `SetWindowPos(dock_hwnd, HWND_TOPMOST, ..., SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)` so maximized desktop apps never cover the dock.
- [ ] 5. `window_shell.rs` implements deterministic Pop-up placement (`Pinned` keeps user coords; `Edge Dock` places `12px` inward from dock edge inside `rcWork`; `Cursor/Selection` places `10px` below rect inside `rcWork`), enforces `150ms` `last_blur_hide_ms` anti-double-toggle guard (`pinned == true` blocks auto-hide on blur), and calls `ICoreWebView2_3::TrySuspend` after `180s` hidden.

## 4. Edge Cases & Failure Scenarios
1. **Multi-Monitor + Mixed DPI Scaling (e.g., Laptop 150% + External 100%):** Always query `MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)` and clamp to `MONITORINFO.rcWork` (respecting Windows Taskbar position on bottom/side).
2. **Double-Toggle Race When Clicking Edge Dock While Main Pop-up Has Focus:** Clicking Edge Dock may coincide with `WM_ACTIVATE(WA_INACTIVE)` on Main Pop-up. `last_blur_hide_ms` (`150ms` window) guarantees a click intended to close the pop-up does not immediately re-open it.
3. **RDP / Monitor Disconnect / Resolution Change (`WM_DISPLAYCHANGE`):** Re-clamp saved `(side, yRatio)` back inside valid `rcWork` bounds immediately so the `G` handle can never become off-screen.
4. **WebView2 `TrySuspend` Failure When Audio/Visibility Active:** Log and ignore cleanly if `TrySuspend` returns false/busy; never block wake-up when user hits `Alt+Q` or clicks Edge Dock.

## 5. Worker Gap-Finding & Improvement Protocol
- Compute pure geometry helpers (`snap_side_for_x`, `clamp_popup_to_work_area`, `edge_peek_offset`) as unit-testable pure functions independent of active HWNDs so `cargo test` validates every math invariant headlessly.
- Record all findings in `tickets/TKT-742-05-win32-magnetic-edge-dock-shell/penjelasan.md`.

## 6. Verification Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml platform::
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-05-win32-magnetic-edge-dock-shell/penjelasan.md` (and mirror to `REVIEW_TKT-742-05.md`).
