# Review Report: TKT-742-18-native-wordbook-settings-release-qa

## Summary
Implemented pixel-faithful Raycast Monochrome Dark/Light native `WordbookView` and `SettingsView` in `glossa-native` (`src-native/`), added custom monochrome Iced widget styles (`pick_list`, `pick_list_menu`, `checkbox`, `borderless_input`, `modal_scrim`, `modal_card`, `danger_pill_button`), built both standalone release executables (`glossa-native.exe` and `glossa.exe`), and verified live memory/process isolation.

## Files Changed
- `src-native/src/theme.rs` (modified)
- `src-native/src/views/mod.rs` (modified)
- `src-native/src/views/wordbook.rs` (new)
- `src-native/src/views/settings.rs` (new)
- `src-native/src/app.rs` (modified)
- `tickets/TKT-742-18-native-wordbook-settings-release-qa/penjelasan.md` (new)
- `REVIEW_TKT-742-18.md` (new)

## Acceptance Criteria Verification
- [x] Native `WordbookView` (`src-native/src/views/wordbook.rs`): header with count badge, `Select`/`Done` pill, and `[ All | Today ]` segmented pill; full-width borderless search row (`120ms` debounce) + `Clear` keycap; multi-select bulk bar (`Select All`, `Clear`, `N selected`, `Delete Selected`, `Done`) + per-row checkboxes; true `25`-item infinite scroll via `scrollable::on_scroll` + pulsing monochrome skeletons; `Today`/`Yesterday`/`Earlier` buckets with Pronounce (`Speaker`) & Delete (`Trash`); centered confirmation modal overlay (`stack![]`, `Escape` dismisses modal first); smart height expand (`488px`) and restore (`340px`).
- [x] Native `SettingsView` (`src-native/src/views/settings.rs`): clean `G` + `Settings` header; all 6 grouped Raycast card sections (`General`, `Global Shortcuts`, `Edge Dock`, `Selection Pill`, `Appearance`, `Translation Engine`) with monochrome switches, segmented pills, compact monospace shortcut inputs, monochrome `pick_list`/`pick_list_menu_style`, per-provider placeholders, and zero edition switcher or WebView2 mention.
- [x] All Rust unit tests, Clippy `-D warnings` across all 3 crates, and frontend checks pass with zero modifications to `src/`, `src-tauri/`, or `crates/`.
- [x] Standalone release binaries verified (`glossa-native.exe` 5.34 MB, `glossa.exe` 7.32 MB) with live `glossa-native.exe` footprint at 20.33 MB Working Set / 9.48 MB Private Memory and 0 `msedgewebview2` child processes.

## Verification Matrix
| Check | Result |
| :--- | :--- |
| Em-dash (`\u2014`) check in `src-native/src/` | 0 matches |
| `cargo test --manifest-path crates/glossa-core/Cargo.toml` | 159 passed, 0 failed |
| `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings` | 0 warnings |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 7 passed, 0 failed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | 0 warnings |
| `cargo test --manifest-path src-native/Cargo.toml` | 25 passed, 0 failed |
| `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings` | 0 warnings |
| `npm run typecheck` | Passed |
| `npm run test` | 5 files, 49 tests passed |
| `npm run build` | Passed (`built in 1.95s`) |
| `src-native/target/release/glossa-native.exe` | 5,602,304 bytes (5.34 MB) |
| `src-tauri/target/release/glossa.exe` | 7,671,808 bytes (7.32 MB) |
| Live `glossa-native.exe` memory & child check | WorkingSet 20.33 MB, Private 9.48 MB, 0 `msedgewebview2` children |
