# Review Report: TKT-742-17-native-translate-and-status-views

## Summary
Implemented pixel-faithful Raycast Monochrome UI parity for `glossa-native` (`src-native/`) covering reusable components, per-view headers/footers, `TranslateView`, `StatusNoticeView`, and Win32 frameless edge resize.

## Files Changed
- `src-native/src/components.rs` (new)
- `src-native/src/views/mod.rs` (new)
- `src-native/src/views/translate.rs` (new)
- `src-native/src/views/status_notice.rs` (new)
- `src-native/src/icons.rs` (modified)
- `src-native/src/theme.rs` (modified)
- `src-native/src/main.rs` (modified)
- `src-native/src/app.rs` (modified)
- `tickets/TKT-742-17-native-translate-and-status-views/penjelasan.md` (new)
- `REVIEW_TKT-742-17.md` (new)

## Acceptance Criteria Verification
- [x] Reusable Raycast primitives (`monochrome_switch`, `segmented_pill`, `keycap`, `circle_icon_button`, `CompactToggle` icon, `lang_pill_button_style` `6px` radius, `skeleton_bar_style` with `45ms` loading tick).
- [x] Per-view header parity (`Translate`, `Wordbook`, `Settings`, `StatusNotice`).
- [x] `TranslateView` split card parity (no `"Source"`/`"Translation"` labels, floating Clear `×` and Speaker, `1px` divider + centered `30x30` Swap disc, dynamic scroll fades hidden at `scroll == 0`, shimmer loading, inline error + `Retry`, `detect_direction_from_text`, sub-selection-aware `Save [Ctrl+S]`, Quick Actions with `±148px` height sync clamped to `[320, 820]`).
- [x] Footer parity on `Translate` (exactly 3 circular `30x30` buttons + bottom-right capsule).
- [x] `StatusNoticeView` (`Ready` and `Elevated` modes) + frameless edge resize (`500..1080 x 320..820`).
- [x] All Rust tests, Clippy `-D warnings`, and frontend checks pass with zero modifications to `src/` or `src-tauri/`.

## Verification Matrix
| Check | Result |
| :--- | :--- |
| Em-dash (`\u2014`) check in `src-native/src/` | 0 hits |
| `cargo test --manifest-path crates/glossa-core/Cargo.toml` | 159 passed, 0 failed |
| `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings` | 0 warnings |
| `cargo test --manifest-path src-native/Cargo.toml` | 14 passed, 0 failed |
| `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings` | 0 warnings |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 7 passed, 0 failed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | 0 warnings |
| `npm run typecheck` | Passed |
| `npm run test` | 5 files, 49 tests passed |
| `npm run build` | Passed (`1.80s`) |
