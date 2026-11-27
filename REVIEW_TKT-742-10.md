# REVIEW: TKT-742-10 - Eliminate Black Window Corners, Fix Responsive Breakage, Smooth Open/Close Motion & Addendum #2 Polish

## Feature Overview

This ticket resolves five interconnected desktop UX and platform reliability defects in Glossa across both the SolidJS/Tailwind frontend and the Tauri v2/Win32 Rust shell:

1. **Zero Black Background & Zero Black Corners**: Scoped `color-scheme` strictly to `.raycast-window` (removing it from `:root` and `index.html`), forced `rgba(0, 0, 0, 0)` root transparency, removed outer `.raycast-window` dark drop-shadow and `backdrop-filter`, set `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE` (`0xFFFFFFFE`), and explicitly set the WebView2 background color to `Color(0, 0, 0, 0)`.
2. **Responsive Layout Across `[500x340 .. 1080x820]`**: Updated window bounds in `tauri.conf.json` (`680x488` default, `500x340` minimum, `1080x820` maximum), added `@container glossa-win` progressive decluttering (`max-height: 455px` hides Quick Actions; `max-width: 580px` hides secondary subtitles and compacts header/pane/footer padding), locked `TranslateView` to a symmetrical `grid-cols-2` Split Card with always-visible vertical center dividers and `min-h-[168px]`, and audited `HeaderBar`, `BottomCapsuleBar`, `WordbookView`, `SettingsView`, and `StatusNoticeView` for zero wrapping or clipping.
3. **Smooth Raycast Open / Close Motion**: Added atomic `hide_seq` (`Arc<AtomicU64>`) cancellation in `src-tauri/src/main.rs` paired with `glossa://window-animate-in` / `glossa://window-animate-out` events, a `130ms` delayed hide (`begin_smooth_hide`), and `.rc-window-stage` transitions in `src/App.tsx` and `src/styles/app.css` (`170ms` enter, `120ms` exit, fully disabled under `prefers-reduced-motion: reduce`).
4. **Addendum #2A & #2B (Settings Cog, Tooltip Placement & Drag Cursors)**: Replaced the sun-like Settings icon with a symmetric 6-tooth cog SVG, repositioned `.rc-tooltip` cleanly above circle buttons (with `.rc-tooltip-start` on leftmost buttons to prevent left-edge clipping), added `.rc-drag-region` grab/grabbing cursor feedback across all view headers while preserving pointer/text cursors on interactive children, and actively refreshed Win32 `IDC_SIZEALL` / `IDC_HAND` cursors during Edge Dock drag capture and release.
5. **Addendum #2C (Global Selection Mini-Capsule Reliability & Zero Text Overlap)**: Upgraded `extractor.rs` with `UiaSelectionSnapshot` and `try_extract_via_uia_with_rect()` (reading UIA `GetBoundingRectangles()` via RAII `SAFEARRAY` guards), added the pure `PointerSelectionGesture` state machine polled at `40ms` (`GESTURE_POLL_TIMER_ID`) on the existing `glossa-selection-hook` thread (zero `WH_MOUSE_LL`, zero `WH_KEYBOARD_LL`, zero app-name tracking), removed the false-negative I-beam block when UIA returns valid text, added `+/-16` DIP vertical `padded_cursor_anchor` fallback, and raised `CAPSULE_ANCHOR_GAP_DIP` from `6` to `10` so the Selection Mini-Capsule never overlaps highlighted text.

## Changes Breakdown

### Transparency, DWM & Window Configuration
- [index.html](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/index.html): Removed `<meta name="color-scheme" content="dark light" />` so Chromium never paints an opaque dark root canvas behind transparent WebView2 surfaces.
- [src-tauri/tauri.conf.json](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/tauri.conf.json): Updated `main` window dimensions to `680x488`, `minWidth: 500`, `minHeight: 340`, `maxWidth: 1080`, `maxHeight: 820`, keeping `resizable: true`, `transparent: true`, `decorations: false`, `shadow: false`.
- [src-tauri/src/platform/window_shell.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/src/platform/window_shell.rs): Added `DWM_BORDER_COLOR_NONE = 0xFFFF_FFFE`, `border_color_none: true` on `DwmShellStyle`, `DwmSetWindowAttribute(..., DWMWA_BORDER_COLOR, ...)` in `apply_dwm_window_shell`, and explicit `window.set_background_color(Some(Color(0, 0, 0, 0)))` in `apply_dwm_to_webview_window`.
- [src/styles/app.css](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/styles/app.css): Scoped `color-scheme` to `.raycast-window` only, forced transparent `html, body, #root`, stripped outer drop-shadow and `backdrop-filter` from `.raycast-window` (`border-radius: 16px`, inset rim highlight only), added `container-type: size; container-name: glossa-win;` with `max-height: 455px` and `max-width: 580px` container queries, added `.rc-window-stage` motion states, fixed `.rc-tooltip` / `.rc-tooltip-start` above-button positioning, and added `.rc-drag-region` grab/grabbing cursor rules.

### Responsive Views, Header/Footer Polish & Motion
- [src/App.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/App.tsx): Added `WindowStage` signal (`"open" | "entering" | "closing"`), `triggerEnterMotion()` with `requestAnimationFrame` + style flush, Tauri listeners for `glossa://window-animate-in` and `glossa://window-animate-out`, and `.rc-window-stage` wrapper.
- [src/views/TranslateView.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/views/TranslateView.tsx): Locked Split Card to `grid-cols-2` with always-visible vertical dividers (`block`), `min-h-[168px]`, `rc-pane-pad` + `pr-7`/`pl-7` + `min-w-0`, `.rc-quick-actions-wrap`, and `.rc-row-subtitle`.
- [src/components/HeaderBar.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/components/HeaderBar.tsx): Added `rc-drag-region`, `rc-header-pad`, compact `gap-1.5` right controls, `min-w-0 flex-1` title container, and `whitespace-nowrap` on `Tech-Safe`.
- [src/components/BottomCapsuleBar.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/components/BottomCapsuleBar.tsx): Added `rc-footer-pad`, `whitespace-nowrap` on action labels, replaced the Settings icon with a symmetric 6-tooth cog SVG (`viewBox="0 0 24 24"`), and applied `rc-tooltip-start` on leftmost buttons.
- [src/views/WordbookView.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/views/WordbookView.tsx), [src/views/SettingsView.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/views/SettingsView.tsx), [src/views/StatusNoticeView.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/views/StatusNoticeView.tsx): Added `rc-drag-region`, `rc-header-pad`, `rc-footer-pad`, `rc-tooltip-start`, `rc-row-subtitle`, `min-w-0`, and responsive wrap spacing across `[500x340 .. 1080x820]`.

### Native Win32 Motion, Edge Dock Cursors & Global Selection Pipeline
- [src-tauri/src/main.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/src/main.rs): Added `hide_seq: Arc<AtomicU64>`, pure helpers `bump_hide_seq` / `should_commit_delayed_hide`, `EVENT_WINDOW_ANIMATE_IN` / `EVENT_WINDOW_ANIMATE_OUT`, `begin_smooth_hide()` (`130ms` cancelable delay), updated `position_and_show_main()` to cancel pending hides and emit animate-in, and wired `ScreenRect` anchors directly into `capsule_for_sel.show(anchor, preview_text)`.
- [src-tauri/src/platform/edge_dock.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/src/platform/edge_dock.rs): Actively sets `IDC_SIZEALL` inside `track_drag_cursor` while dragging and restores `IDC_HAND` inside `complete_pointer_release`.
- [src-tauri/Cargo.toml](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/Cargo.toml) & [src-tauri/src/platform/extractor.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/src/platform/extractor.rs): Enabled `Win32_System_Ole` for safe COM `SAFEARRAY` RAII cleanup (`SafeArrayAccessData`, `SafeArrayUnaccessData`, `SafeArrayDestroy`), implemented `UiaSelectionSnapshot`, `union_uia_bounding_quads`, and `try_extract_via_uia_with_rect()`, delegating `try_extract_via_uia()` to it.
- [src-tauri/src/platform/selection_hook.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/src/platform/selection_hook.rs): Upgraded `SelectionHookEvent::SelectionReady` to emit `ScreenRect`, added `padded_cursor_anchor` (`+/-16` DIP), `should_surface_candidate`, and the 40ms timer-polled `PointerSelectionGesture` state machine with own-PID foreground filtering.
- [src-tauri/src/platform/mini_capsule.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src-tauri/src/platform/mini_capsule.rs): Increased `CAPSULE_ANCHOR_GAP_DIP` to `10` and added non-overlap placement tests for both below and flipped-above positions.

### Unit & Integration Tests
- [src/views/__tests__/TranslateView.test.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/views/__tests__/TranslateView.test.tsx): Added assertions for permanent `grid-cols-2`, always-visible dividers, `min-h-[168px]`, `rc-pane-pad`, `rc-quick-actions-wrap`, `rc-row-subtitle`, `rc-header-pad`, `rc-drag-region`, `rc-footer-pad`, `rc-tooltip-start`, and the 6-tooth Settings cog SVG.
- [src/__tests__/App.integration.test.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-10-responsive-transparency-motion-qa/src/__tests__/App.integration.test.tsx): Added integration test verifying `.rc-window-stage` transitions on `glossa://window-animate-out` and `glossa://window-animate-in` across `requestAnimationFrame`.
- Rust tests added in `main.rs`, `window_shell.rs`, `extractor.rs`, `selection_hook.rs`, and `mini_capsule.rs` (total `134` Rust tests).

## Architectural Rationale ("The Why")

- **Why scope `color-scheme` off `:root` and remove `backdrop-filter` / outer shadow?** In Chromium/WebView2 on Windows 11, setting `color-scheme: dark` on `<html>` (or `<meta name="color-scheme">`) paints an opaque dark canvas behind transparent roots, while outer CSS `box-shadow` and `backdrop-filter` bleed dark rectangular corner artifacts outside `border-radius`. Combining `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`, `Color(0, 0, 0, 0)`, and inset-only rim highlights yields crisp `16px` rounded corners with 100% transparent corner triangles.
- **Why CSS Container Queries (`@container glossa-win`) over viewport breakpoints?** Container queries tie progressive decluttering directly to the `.raycast-window` bounding box (`max-height: 455px` and `max-width: 580px`), protecting the 2-column Split Card from ever collapsing or crushing regardless of resize handle drags.
- **Why `AtomicU64` `hide_seq` for smooth hide?** Delaying native `window.hide()` by `130ms` allows the `120ms` CSS exit transition to play visibly. Checking an atomic monotonic sequence token both after sleep and inside `run_on_main_thread` guarantees that re-opening the window mid-fade cancels the stale hide instantaneously without race conditions.
- **Why a 40ms `PointerSelectionGesture` timer + UIA bounding rects?** Many Chromium/Electron/VS Code surfaces either skip `EVENT_OBJECT_TEXTSELECTIONCHANGED` or use custom cursors that do not match `IDC_IBEAM`. Polling `GetAsyncKeyState(VK_LBUTTON)` at 40ms on the existing hook thread preserves Glossa's zero-`WH_MOUSE_LL` / zero-`WH_KEYBOARD_LL` invariant while reliably detecting drag (`>= 6px`) and double-click selections; reading UIA `GetBoundingRectangles()` with a `+/-16` DIP padded fallback + `10` DIP gap guarantees the capsule never covers selected text.

## Testing & Verification Evidence

All verification commands exited `0`:

| Command | Result |
| :--- | :--- |
| `npm run typecheck` | Passed (`tsc --noEmit`, 0 errors) |
| `npm run test` | Passed (`5` test files, `41/41` tests passed) |
| `npm run build` | Passed (`dist/assets/index-*.js` `27.16 kB` gz, `index-*.css` `8.73 kB` gz) |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Passed (`134/134` Rust unit tests passed, `0` failed) |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed (`0` warnings, `0` errors) |
| `cargo build --release --manifest-path src-tauri/Cargo.toml` | Passed (`glossa.exe` built in `4m 25s`) |
| `npm run tauri build` | Passed (NSIS bundle built cleanly) |

### Release Artifacts (`C:/Users/rivol/Kantor/Translate/src-tauri/target`)
- **Portable Binary**: `glossa.exe` - `7,616,000` bytes (`7.26 MB`)
- **Windows 11 NSIS Installer**: `Glossa_0.1.0_x64-setup.exe` - `2,734,534` bytes (`2.61 MiB`)

## Security & Breaking Changes Check

- **Zero low-level global hooks**: Confirmed zero `WH_MOUSE_LL` and zero `WH_KEYBOARD_LL` hooks installed anywhere in the codebase.
- **Zero app/process name tracking**: Foreground checks compare numeric PIDs only (`GetWindowThreadProcessId == GetCurrentProcessId`), never reading executable paths or window titles.
- **COM / GDI RAII safety**: Added `OwnedSafeArray` (`SafeArrayDestroy` on drop) and `SafeArrayAccessGuard` (`SafeArrayUnaccessData` on drop) in `extractor.rs` to prevent COM memory leaks.
- **Hygiene & UI Chrome**: 100% English UI chrome preserved; zero `any`, zero `@ts-ignore` / `@ts-expect-error`, zero em-dashes (`U+2014`), zero decorative emojis, and zero Clippy warnings.
- **Breaking Changes**: None. Existing IPC contracts, SQLite schema, and `config.json` layout remain fully backwards-compatible.
