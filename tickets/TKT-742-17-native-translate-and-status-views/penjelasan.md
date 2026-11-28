# TKT-742-17: Native `TranslateView`, Compact Quick Actions & `StatusNoticeView`

## Feature Overview
Implemented pixel-faithful Raycast Monochrome Smoked Glass (Dark) and Daylight Glass (Light) UI parity for `glossa-native` (`src-native/`) across reusable Raycast primitives, per-view header and footer chrome, `TranslateView`, `StatusNoticeView`, and frameless window edge resizing.

Key capabilities delivered:
1. **Reusable Raycast Primitives (`src-native/src/components.rs`, `icons.rs`, `theme.rs`)**:
   - Added `IconKind::CompactToggle` (`M3.5 6.25h9` / `M3.5 9.75h5.5`) and verified `Bookmark` and `Wordbook` SVG vectors.
   - Added `monochrome_switch` (`30x16` track with `12x12` thumb), `segmented_pill` (`[ Casual | Formal ]`), `keycap` badges (`↵`, `Ctrl`, `S`, `Alt`, `W`, `Esc`, `Alt+Shift+Q`), and `circle_icon_button` (`30x30` + `28x28` header variant) wrapped in monochrome `iced::widget::tooltip`.
   - Updated `lang_pill_button_style` to `6px` rounded-rectangle (`#3B3B3B` dark / `#EAEAEA` light, `[4, 14]` padding) and added `tooltip_style`, `switch_track_style`, `switch_thumb_style`, `segmented_outer_style`, `segmented_item_style`, `tech_safe_capsule_style`, `skeleton_bar_style`, `icon_box_style`, `scroll_fade_style`, `swap_disc_button_style`, `pane_icon_button_style`, `elevated_alert_style`, and `hidden_scrollable_style`.
2. **Per-View Header, Footer & Frameless Edge Resize (`src-native/src/app.rs`, `main.rs`)**:
   - **Header**: `Translate` shows `G` mark + draggable direction label on the left, and `[ Casual | Formal ]` (only when `Direction::IdEn`) + `Tech-Safe` pill with `monochrome_switch` + `28x28` circular `Pin` button on the right. `Wordbook` shows `G` + `Wordbook` + count; `Settings` shows `G` + `Settings`; `StatusNotice` shows `G` + title + `Pin`.
   - **Footer**: `Translate` bottom-left renders **exactly 3** circular `30x30` buttons (`CompactToggle`, `Settings`, `MinimizeBar`) with tooltips and no `"More"` pill or Wordbook circle button; bottom-right renders the capsule (`Copy Translation [↵] | Save [Ctrl+S]` or `Cancel [Esc]`).
   - **Edge Resize**: Added `view_resize_overlay` (`stack![]` with `5px` edges and `10px` corners) delegating to Win32 `ReleaseCapture` + `SendMessageW(..., WM_NCLBUTTONDOWN, HT...)` for smooth frameless resizing within `500..1080 x 320..820` without blocking header drag or editor text selection.
3. **Pixel-Faithful `TranslateView` (`src-native/src/views/translate.rs`)**:
   - Split card without `"Source"`/`"Translation"` labels: left `text_editor` (`15px`) with floating top-right Clear (`×`) via `stack![]` and bottom language badge; `1px` center vertical divider with overlapping `30x30` `arrow_disc` Swap button; right scrollable output (`15px`) with floating top-right Speaker button and bottom language badge.
   - Dynamic top/bottom scroll fades tracked via `scrollable::on_scroll` (`compute_scroll_fades`) so top fade is strictly hidden when `scroll_offset == 0`.
   - `45ms` `iced::time::every` shimmer subscription active only while `is_loading == true`, plus inline error + `Retry` pill button.
   - Client-side `detect_direction_from_text` (`>= 2` words), sub-selection-aware `extract_save_term` (`<= 240` chars), and Quick Actions toggle adjusting height by `±148px` clamped to `[320, 820]`.
4. **Pixel-Faithful `StatusNoticeView` (`src-native/src/views/status_notice.rs`)**:
   - Dedicated `Ready` notice card (`Start Typing (ID to EN) [↵]`) and `Elevated` warning card (`Snap OCR [Alt+Shift+Q]`, including `Alt+Shift+Q` shortcut handling).

## Changes Breakdown
- `src-native/src/components.rs` (created): Reusable Raycast widgets (`monochrome_switch`, `segmented_pill`, `keycap`, `circle_icon_button`, `circle_icon_button_sized`).
- `src-native/src/views/mod.rs` (created): View module exports.
- `src-native/src/views/translate.rs` (created): Native `TranslateView`, Quick Actions, auto-detect, sub-selection save extraction, scroll fade math, shimmer alpha, and 4 unit test suites.
- `src-native/src/views/status_notice.rs` (created): Native `StatusNoticeView` (`Ready` and `Elevated` modes).
- `src-native/src/icons.rs` (modified): Added `IconKind::CompactToggle` and updated `IconKind::ALL`.
- `src-native/src/theme.rs` (modified): Updated `lang_pill_button_style` (`radius: 6.0`) and added Raycast component/overlay/fade styles.
- `src-native/src/main.rs` (modified): Registered `components` and `views` modules.
- `src-native/src/app.rs` (modified): Wired `TranslateView`, `StatusNoticeView`, per-view headers/footers, `45ms` shimmer subscription, `on_scroll` fade state, `detect_direction_from_text`, sub-selection save, `±148px` compact height sync, and Win32 frameless edge resize overlay.

## Architectural Rationale ("The Why")
- **`iced 0.13.1` Frameless Resize Strategy**: `iced 0.13.1` does not expose `window::drag_resize` (introduced in newer Iced releases). Delegating edge/corner `mouse_area` presses via `ReleaseCapture` + `WM_NCLBUTTONDOWN` (`HTLEFT`..`HTBOTTOMRIGHT`) leverages the native Windows 11 modal frame resize loop while keeping `min_size` / `max_size` constraints (`500..1080 x 320..820`) enforced by Winit/Win32 and zero interference with interior controls.
- **Strict Separation**: All edits were isolated to `src-native/` with zero modifications to `src/` or `src-tauri/` and zero edition switcher UI.
- **Zero Phantom Scroll Fade**: `scrollable::on_scroll` only triggers when content overflows, and `compute_scroll_fades` strictly gates the top fade on `abs_y > 2.0` while resetting fade flags whenever content clears or starts loading.

## Testing & Verification Evidence
All checks were executed inside `C:/Users/rivol/orca/workspaces/Translate/tkt-742-17-native-translate-and-status-views` with WinLibs GCC in `PATH`:
- `python` em-dash (`\u2014`) scan across `src-native/src/`: `em-dash hits: []`
- `cargo test --manifest-path crates/glossa-core/Cargo.toml`: `159 passed; 0 failed; 0 ignored`
- `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings`: passed (0 warnings)
- `cargo test --manifest-path src-native/Cargo.toml`: `14 passed; 0 failed; 0 ignored`
- `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings`: passed (0 warnings)
- `cargo test --manifest-path src-tauri/Cargo.toml`: `7 passed; 0 failed; 0 ignored`
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: passed (0 warnings)
- `npm run typecheck`: passed
- `npm run test`: `5 passed (5)` test files, `49 passed (49)` tests
- `npm run build`: `vite build` succeeded in `1.80s`

## Security & Breaking Changes Check
- Zero changes to `src/` or `src-tauri/`.
- No edition switcher between Native and WebView2.
- No `WH_MOUSE_LL` or `WH_KEYBOARD_LL` hooks introduced.
- Copy-only workflow preserved (`Copy Translation [↵]`, `Save [Ctrl+S]`).
- 100% English UI chrome, zero em-dashes, zero decorative emojis.
