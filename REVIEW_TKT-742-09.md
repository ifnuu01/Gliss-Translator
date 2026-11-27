# TKT-742-09: Floating Window Transparency, Resizable Bounds, Dragging, Edge Dock Interaction & Search Focus Polish

## Feature Overview
Resolved seven desktop UX, Win32 Edge Dock, and window chrome issues on Windows 11:
1. **Reliable Edge Dock Click & Cross-Desktop Drag**: Fixed `WM_LBUTTONUP` ordering so `PointerDragState::end_release(...)` completes before `ReleaseCapture()`, added a `16ms` `DRAG_POLL_TIMER_ID` fallback (`GetCursorPos()` + `GetAsyncKeyState(VK_LBUTTON)`) that preserves in-flight drags if capture drops on `WS_EX_NOACTIVATE` layered windows, added `WM_NCHITTEST => HTCLIENT` and `WM_SETCURSOR` (`IDC_HAND` / `IDC_SIZEALL`), and dispatched all Tauri main-window show/unminimize/position/focus/hide/DWM operations through `app.run_on_main_thread(...)`.
2. **Transparent Full-Bleed Floating Shell**: Disabled DWM outer acrylic backdrop and DWM corner rounding (`DwmCornerStyle::DoNotRound` + `DwmBackdropStyle::None`), removed outer shell padding, and expanded `.raycast-window` to fill `100%` of the frameless WebView2 viewport cleanly with its `18px` rounded smoked/daylight glass card.
3. **Draggable & 8-Direction Resizable Window**: Configured `680x476` default size with `[480x340 .. 1080x820]` bounds and `resizable: true` in `tauri.conf.json`, granted Tauri v2 window drag/resize/size permissions in `capabilities/default.json`, added `src/lib/windowControls.ts`, wired native dragging on `HeaderBar`, `WordbookView` header, and `SettingsView` header, added 8 edge/corner resize grips in `src/App.tsx`, and converted all four views to fluid `flex-1 min-h-0` layouts.
4. **Refined Raycast Search & Input Focus Polish**: Added `.rc-clean-input` to suppress harsh outer focus rectangles on `#wb-search-input` and `#glossa-source-input`, added `.rc-search-bar:focus-within` subtle divider highlighting, and softened global `:focus-visible` rings to `1.5px solid var(--focus-rim)` (`rgba(255,255,255,0.42)` dark / `rgba(0,0,0,0.42)` light).
5. **Cross-View Pin Sync**: Added optional `pinned` and `onPinnedChange` props to `TranslateView` wired to `App.tsx`, avoiding duplicate `setWindowPinned` IPC invocations.
6. **Two-Way Pane Swap & Spellcheck Hygiene**: Updated `TranslateView` `handleSwapDirection` so swapping with a non-empty translation moves the translated output into the left textarea, moves the previous source into the right pane, locks user direction, resizes the textarea, and re-translates in the flipped direction; disabled browser spellcheck underlines (`spellcheck={false}`) on `#glossa-source-input`.

## Changes Breakdown
- `src-tauri/src/platform/edge_dock.rs` (+200/-65): Reordered `complete_pointer_release` so `end_release` runs before `ReleaseCapture()`; added `DRAG_POLL_TIMER_ID` (`16ms`), `is_vk_lbutton_down()`, `PointerDragState::handle_capture_changed()`, `track_drag_cursor()`, `WM_NCHITTEST`, `WM_SETCURSOR`, `WM_NCDESTROY` timer cleanup, and unit test `end_release_before_capture_change_preserves_click_and_full_right_to_left_drag_snap`.
- `src-tauri/src/main.rs` (+65/-54): Added `ShellRuntime::run_on_main_window(...)` backed by `self.app.run_on_main_thread(...)` and wrapped `position_and_show_main` (including `unminimize()` and `680x476` fallback), `show_explicit`, `hide_explicit`, `handle_toggle`, `handle_blur`, and `on_theme_changed`.
- `src-tauri/src/platform/window_shell.rs` (+10/-2): Set `DwmShellStyle::default()` to `DwmCornerStyle::DoNotRound` + `DwmBackdropStyle::None` and added unit test `dwm_shell_default_disables_outer_backdrop_and_rounding`.
- `src-tauri/tauri.conf.json` (+6/-4): Set main window `width: 680`, `height: 476`, `minWidth: 480`, `minHeight: 340`, `maxWidth: 1080`, `maxHeight: 820`, `resizable: true`, `transparent: true`, `decorations: false`, `shadow: false`.
- `src-tauri/capabilities/default.json` (+9/-1): Added `core:window:allow-start-dragging`, `core:window:allow-start-resize-dragging`, `core:window:allow-set-size`, `core:window:allow-outer-size`, `core:window:allow-set-min-size`, and `core:window:allow-set-max-size`.
- `src/lib/windowControls.ts` (new): Tauri-guarded `startWindowDragFromMouseDown` (ignoring interactive controls) and `startWindowResize` using dynamic `@tauri-apps/api/window` import so jsdom/Vitest remains isolated.
- `src/styles/app.css` (+30/-3): Full-bleed transparent `html, body, #root`, flex full-height `.raycast-window`, `--focus-rim` tokens, `.rc-clean-input`, `.rc-search-bar` / `:focus-within`, and reduced-motion inclusion.
- `src/App.tsx` (+37/-2): Full-bleed transparent shell, 8 invisible edge/corner resize grips (`5px` edges, `12px` corners, `z-40`), non-disruptive floating warning banner, and `pinned` / `onPinnedChange` sync into `TranslateView`.
- `src/components/HeaderBar.tsx` (+5/-1) & `src/components/BottomCapsuleBar.tsx` (+1/-1): Added `data-tauri-drag-region` + `startWindowDragFromMouseDown` on `HeaderBar` and `shrink-0` on both chrome bars.
- `src/views/TranslateView.tsx` (+40/-15): Fluid `w-full h-full` + `flex-1 min-h-0` panes, `.rc-clean-input` + `spellcheck={false}` on `#glossa-source-input`, controlled `pinned` / `onPinnedChange` props, and two-way text swap on `handleSwapDirection`.
- `src/views/WordbookView.tsx` (+18/-7), `src/views/SettingsView.tsx` (+12/-4), `src/views/StatusNoticeView.tsx` (+3/-2): Removed fixed `max-w-*` and `max-h-*` caps in favor of fluid `w-full h-full` / `flex-1 min-h-0`, added drag regions on Wordbook and Settings headers, applied `.rc-search-bar` + `.rc-clean-input` on Wordbook search, and avoided duplicate pin IPC on `StatusNoticeView`.
- `src/views/__tests__/TranslateView.test.tsx`, `src/views/__tests__/WordbookView.test.tsx`, `src/__tests__/App.integration.test.tsx`: Updated and expanded Vitest suites for fluid layout, 8 resize grips, drag attributes, `.rc-clean-input`, `spellcheck="false"`, Pin sync, and two-way Swap behavior.

## Architectural Rationale ("The Why")
- **Finalizing `end_release` Before `ReleaseCapture()`**: On Windows, `ReleaseCapture()` synchronously dispatches `WM_CAPTURECHANGED` before returning. Calling it first cleared `PointerDragState::pressed` so `end_release()` always returned `None`. Ordering `end_release()` first and guarding `WM_CAPTURECHANGED` with `GetAsyncKeyState(VK_LBUTTON)` + a `16ms` `DRAG_POLL_TIMER_ID` ensures both `<4px` clicks and full right-to-left drags across monitors succeed reliably even on `WS_EX_NOACTIVATE` layered windows, without introducing forbidden low-level global hooks (`WH_MOUSE_LL` / `WH_KEYBOARD_LL`).
- **Main-Thread Window Dispatch (`run_on_main_thread`)**: Edge Dock runs on a dedicated Win32 message thread (`glossa-platform-shell`). Routing Tauri window operations (`unminimize`, `show`, `set_position`, `set_focus`, `hide`, DWM updates) onto Tauri's main UI thread prevents cross-thread Win32/WebView2 stalls and guarantees responsive popup toggling.
- **Disabling DWM Outer Backdrop**: Combining `DWMSBT_TRANSIENTWINDOW` (`Acrylic`) with transparent WebView2 caused Windows 11 DWM to paint a gray rectangle around rounded CSS corners. Switching DWM to `DoNotRound` + `None` lets the single Raycast smoked/daylight glass container render edge-to-edge cleanly.

## Testing & Verification Evidence
- `npm run typecheck` (`tsc --noEmit`): PASS (0 errors)
- `npm run test` (`vitest run`): PASS - 5 test files, 39/39 tests passed
- `npm run build` (`vite build`): PASS (`dist/assets/index-CQv5NIl9.js` 88.83 kB / gzip 26.77 kB, `dist/assets/index-D-ua8Zsi.css` 38.31 kB / gzip 8.37 kB)
- `cargo test --manifest-path src-tauri/Cargo.toml`: PASS - 125/125 tests passed (0 failed, 0 ignored)
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: PASS (0 warnings)
- `cargo build --release --manifest-path src-tauri/Cargo.toml`: PASS
- `npm run tauri build`: PASS
  - `C:\Users\rivol\Kantor\Translate\src-tauri\target\release\glossa.exe`: **7,609,856 bytes (7.26 MB)**
  - `C:\Users\rivol\Kantor\Translate\src-tauri\target\release\bundle\nsis\Glossa_0.1.0_x64-setup.exe`: **2,735,091 bytes (2.61 MB)**

## Security & Breaking Changes Check
- **Hygiene**: Verified 100% English UI Chrome, zero `any` / `@ts-ignore` / `@ts-expect-error`, zero em-dashes (`U+2014`), zero decorative emojis, zero `WH_MOUSE_LL` / `WH_KEYBOARD_LL` hooks.
- **Capabilities**: Scoped strictly to window drag, resize, and size bounds on the single `"main"` window in `src-tauri/capabilities/default.json`; no filesystem, shell, or network privilege escalation.
- **Breaking Changes**: None. All IPC commands, SQLite schema, and `config.json` contracts remain backwards compatible.
