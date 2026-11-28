# TKT-742-18: Pixel-Faithful Native WordbookView, SettingsView, Release Packaging & QA

## Feature Overview
Implemented pixel-faithful Raycast Monochrome Dark/Light native `WordbookView` (`src-native/src/views/wordbook.rs`) and `SettingsView` (`src-native/src/views/settings.rs`) inside `glossa-native`, plus monochrome Iced widget styles (`src-native/src/theme.rs`), `GlossaNativeApp` wiring (`src-native/src/app.rs`), standalone release builds for both `glossa-native.exe` and `glossa.exe`, and live memory/process isolation verification.

## Changes Breakdown
- **`src-native/src/theme.rs`**:
  - Added `borderless_input_style` (transparent borderless `text_input` for Wordbook search).
  - Added `pick_list_style` and `pick_list_menu_style` (custom Raycast Monochrome Dark/Light styling for `pick_list` and dropdown menu overlay without default blue highlights).
  - Added `modal_scrim_style` (`rgba(0,0,0,0.58)` dark / `rgba(0,0,0,0.32)` light) and `modal_card_style` (`14px` radius, `win_border`, drop shadow).
  - Added `danger_pill_button_style` (`error_bg`, `error_border`, `error_text` with disabled/hover states).
  - Added `checkbox_style` (matching `.rc-checkbox` monochrome checked/unchecked states) and `lang_pill_badge_style`.
  - Removed unused `scrollable_style` to satisfy `-D warnings`.
- **`src-native/src/views/mod.rs`**:
  - Exported `pub mod settings;` and `pub mod wordbook;`.
- **`src-native/src/views/wordbook.rs`** (new):
  - Implemented `WORDBOOK_PAGE_SIZE = 25`, `WORDBOOK_SEARCH_DEBOUNCE_MS = 120`, `INFINITE_SCROLL_THRESHOLD_PX = 140.0`, `DATE_BUCKET_ORDER`, `DeleteConfirmTarget`, `WordbookViewProps`, `dedup_append_entries`, `should_trigger_infinite_scroll`, `compute_view_window_height`, `view`, and `view_delete_modal`.
  - Full-width borderless search bar with `Search` icon, `"Search saved words..."` input, and `Clear` keycap pill.
  - Multi-select bulk action bar (`Select All`, `Clear`, `N selected`, `Delete Selected`, `Done`) and per-row monochrome `checkbox`.
  - True 25-item infinite scroll via `scrollable::on_scroll` with 3 initial pulsing monochrome skeleton cards and 2 bottom skeleton cards while appending pages, grouped into `Today`, `Yesterday`, and `Earlier` buckets with Pronounce (`Speaker` via `tts::speak_text`) and Delete (`Trash` opening confirmation modal).
  - Empty state card (`"No matching words"` + `"Show All Words"` reset button when search or `Today` filter is active).
  - Centered delete confirmation modal overlay (`view_delete_modal` via `stack![]`).
- **`src-native/src/views/settings.rs`** (new):
  - Implemented `SettingsViewProps`, `ProviderChoice`, `PROVIDER_CHOICES`, `endpoint_placeholder`, `model_placeholder`, `api_key_placeholder`, `is_valid_shortcut_draft`, and `view`.
  - Implemented all 6 grouped Raycast card sections (`General`, `Global Shortcuts`, `Edge Dock`, `Selection Pill`, `Appearance`, `Translation Engine`) using `monochrome_switch`, `segmented_pill`, compact `108px` monospace shortcut inputs with keycap previews, and Raycast monochrome `pick_list` + conditional per-provider `Endpoint URL`, `Model`, and `API Key` inputs.
  - Zero edition switcher or mention of WebView2 vs Native.
- **`src-native/src/app.rs`**:
  - Wired `WordbookView` and `SettingsView` headers (`Wordbook` count badge + `Select`/`Done` pill + `[ All | Today ]` segmented pill; clean `G` + `Settings` header) and footers (circular `<` back button + subtle status text + `Back to Translate [Esc]` capsule).
  - Wired `120ms` async search debounce (`WordbookSearchDebounceTick`), `25`-item pagination & deduplication (`WordbookLoaded`), single & bulk deletion (`WordbookSingleDeleted`, `WordbookBulkDeleted` via `state.wordbook().delete_words`), `ShimmerTick` during Wordbook loading, `Escape` dismissing delete modal before leaving Wordbook, `switch_view` smart height resize (`488.0` on Wordbook/Settings, restoring `340.0` on Compact Translate), and validated shortcut draft persistence without empty/invalid flicker.

## Architectural Rationale ("The Why")
- Separating `views::wordbook` and `views::settings` into dedicated modules with pure props and testable helper functions (`dedup_append_entries`, `should_trigger_infinite_scroll`, `compute_view_window_height`, `is_valid_shortcut_draft`, `endpoint_placeholder`, `model_placeholder`) keeps `app.rs` focused on state orchestration while making layout invariants and edge cases unit-testable without spawning an HWND.
- Maintaining separate `shortcut_drafts` in `GlossaNativeApp` prevents invalid or mid-edit empty shortcut strings from overwriting `config.shortcuts` or causing keycap badge flicker.
- Tracking `wordbook_req_seq` and `wordbook_search_seq` guards async debounced search and page-append tasks against out-of-order responses.

## Testing & Verification Evidence
All checks ran inside `C:/Users/rivol/orca/workspaces/Translate/tkt-742-18-native-wordbook-settings-release-qa`:
- `cargo test --manifest-path crates/glossa-core/Cargo.toml`: **159 passed, 0 failed**
- `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-tauri/Cargo.toml`: **7 passed, 0 failed**
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: **0 warnings**
- `cargo test --manifest-path src-native/Cargo.toml`: **25 passed, 0 failed**
- `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings`: **0 warnings**
- `npm run typecheck`: **passed**
- `npm run test`: **5 test files, 49 tests passed**
- `npm run build`: **passed (`built in 1.95s`)**
- `rg -n "\x{2014}" src-native/src/`: **0 matches (`EMDASH_CHECK=PASS`)**
- Release executables:
  - `src-native/target/release/glossa-native.exe`: **5,602,304 bytes (5.34 MB)**
  - `src-tauri/target/release/glossa.exe`: **7,671,808 bytes (7.32 MB)**
- Live `glossa-native.exe` memory & process check (isolated `APPDATA`, 3s runtime):
  - `WorkingSet64`: **21,319,680 bytes (20.33 MB)**
  - `PrivateMemorySize64`: **9,940,992 bytes (9.48 MB)**
  - Direct child processes: **0** (`0` `msedgewebview2` child processes)
- Final `main` branch release & live verification (4s isolated `APPDATA` run after merge):
  - `src-native/target/release/glossa-native.exe`: **5,601,792 bytes (5.34 MiB)**
  - `src-tauri/target/release/glossa.exe`: **7,671,296 bytes (7.32 MiB)**
  - `WorkingSet64`: **25,616,384 bytes (24.43 MiB)**
  - `PrivateMemorySize64`: **10,321,920 bytes (9.84 MiB)**
  - WebView2 child processes: **0** (`0` `msedgewebview2`)

## Security & Breaking Changes Check
- Strictly isolated to `src-native/` plus ticket deliverables (`penjelasan.md`, `REVIEW_TKT-742-18.md`); zero modifications to `src/`, `src-tauri/`, or `crates/`.
- No low-level global hooks (`WH_MOUSE_LL`/`WH_KEYBOARD_LL`), no foreground app tracking, 100% English UI copy, zero em-dashes, and zero WebView2/Native edition switcher.
