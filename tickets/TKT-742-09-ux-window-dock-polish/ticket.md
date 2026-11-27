---
id: TKT-742-09-ux-window-dock-polish
title: Floating Window Transparency, Resizable Bounds, Dragging, Edge Dock Interaction & Search Focus Polish
status: TODO
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 5
depends_on: [TKT-742-08-snap-ocr-wiring-and-release]
tags: [bugfix, win32, edge-dock, tauri, solidjs, ux, window-chrome]
---

* **Type**: Bugfix / Desktop UX & Win32 Polish
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/platform/edge_dock.rs`, `src-tauri/src/platform/window_shell.rs`, `src-tauri/src/main.rs`, `src/styles/app.css`, `src/lib/windowControls.ts`, `src/App.tsx`, `src/components/HeaderBar.tsx`, `src/views/TranslateView.tsx`, `src/views/StatusNoticeView.tsx`, `src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, plus frontend & Rust unit tests
* **Status**: Todo

# TKT-742-09: Floating Window Transparency, Resizable Bounds, Dragging, Edge Dock Interaction & Search Focus Polish

## 1. Verified Root Causes
1. **Outer Gray Box Around Floating Window**: `window_shell.rs` applies `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW` (`Acrylic`) and `DWMWCP_ROUND`, while `App.tsx` wraps `.raycast-window` in `min-h-screen p-2`, leaving a rectangular translucent gray DWM box outside the rounded Raycast window card.
2. **Main Pop-up Cannot Be Dragged or Resized**: `tauri.conf.json` sets `"resizable": false` without `maxWidth`/`maxHeight`, `capabilities/default.json` lacks window drag/resize permissions (`core:window:allow-start-dragging`, `core:window:allow-start-resize-dragging`), and headers lack native `startDragging()` + 8-edge resize grips.
3. **Edge Dock Click & Drag Dead**: In `edge_dock.rs` (`WM_LBUTTONUP`), `ReleaseCapture()` is invoked BEFORE `state.drag.end_release(...)`. Windows dispatches `WM_CAPTURECHANGED` synchronously during `ReleaseCapture()`, which calls `state.drag.cancel()` and wipes `pressed = false` before `end_release()` executes. Furthermore, dragging across the full desktop on a `WS_EX_NOACTIVATE` layered window needs active `GetCursorPos()` + `VK_LBUTTON` timer polling and `app.run_on_main_thread(...)` for Tauri window show/hide/position calls from the Win32 shell thread.
4. **Harsh Search Input Focus Ring**: Global `input:focus-visible { outline: 2px solid var(--focus-ring); outline-offset: 2px; border-radius: 6px; }` in `src/styles/app.css` overrides Tailwind's `focus:outline-none`, drawing a thick white pill rectangle inside the search row instead of Raycast's subtle container border focus highlight.
5. **Pin Sync Gap**: `TranslateView` kept local `pinned` state instead of syncing with parent `App.tsx` `pinned` state.

## 2. Acceptance Criteria
- [ ] 1. Floating pop-up renders cleanly with **zero outer gray DWM backdrop frame** (`DwmCornerStyle::DoNotRound` + `DwmBackdropStyle::None`, full-bleed WebView transparency, `18px` Raycast smoked/daylight glass card filling the window).
- [ ] 2. Window is smoothly draggable via `HeaderBar`, `WordbookView` header, and `SettingsView` header (excluding buttons/inputs/switches), with `data-tauri-drag-region` + `startDragging()`.
- [ ] 3. Window is smoothly resizable across 8 directions (N, S, E, W, NW, NE, SW, SE) with enforced `minWidth: 480`, `minHeight: 340`, `width: 680`, `height: 476`, `maxWidth: 1080`, `maxHeight: 820`, and fluid `flex-1 min-h-0` internal layout across Translate, Wordbook, Settings, and StatusNotice.
- [ ] 4. Edge Dock (`G`) reliably toggles the pop-up on `<4px` clicks (`run_on_main_thread`) AND drags smoothly (`>=4px`) from right edge all the way to left edge (`16ms` drag timer fallback + `end_release` before `ReleaseCapture()` + `WM_NCHITTEST => HTCLIENT`), snapping cleanly into `DockedLeft` / `DockedRight`.
- [ ] 5. `#wb-search-input` and `#glossa-source-input` show zero harsh white outline ring (`.rc-clean-input` + subtle `:focus-within` hairline rim); interactive buttons keep clean refined accessibility focus.
- [ ] 6. Release binaries rebuilt cleanly (`glossa.exe` + `Glossa_0.1.0_x64-setup.exe`), all Vitest + Cargo + Clippy gates pass with zero errors/warnings.

## 3. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo build --release --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

## 4. Deliverable Documentation
- Create `tickets/TKT-742-09-ux-window-dock-polish/penjelasan.md` (and mirror to `REVIEW_TKT-742-09.md`).
