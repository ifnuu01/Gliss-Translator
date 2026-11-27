# TKT-742-11: End-User UX, Auto-Detect Language, Casual/Formal Tone, Selection Capsule & Wordbook Polish

## Feature Overview

Implemented all 6 targeted end-user QA fixes and rebuilt the Windows 11 portable binary and NSIS installer for Glossa:

1. **Compact Mode / Show Quick Actions Native Window Resize**: Wired `set_window_compact_mode` across `PlatformBridge`, `AppState`, `ShellRuntime`, `ipc.ts`, and `TranslateView.tsx` with pure `compute_compact_window_height` (shrink upward by 148 DIP to min 340 DIP; expand downward by 148 DIP within `[488..820]` DIP clamped inside `MONITORINFO.rcWork`) and a `.raycast-window` `ResizeObserver` keeping compact state synchronized when height `<= 455px`.
2. **Wordbook Delete Confirmation Modal & Bulk Delete**: Added transactional SQLite `WordbookDb::delete_words(&[i64])` and `bulk_delete_words` IPC command, `Select` bulk selection mode (`Select All`, `Clear`, `N selected`, `Delete Selected`, `Done`) with per-row checkboxes, and a Raycast Monochrome Smoked Glass confirmation modal (`role="alertdialog"`, `aria-modal="true"`) guarding both single and bulk deletion where `Esc` closes only the modal.
3. **Selection Mini-Capsule Width & Non-Overlapping Placement**: Widened the native Win32 pill to `CAPSULE_WIDTH_DIP = 276` (`CAPSULE_DIVIDER_X_DIP = 152`, Save Word label right bound `layout.width - 12 DIP`) to eliminate `"Save Wor("` clipping, increased `CAPSULE_ANCHOR_GAP_DIP = 22`, added full-height anchor bottom fallback in `compute_capsule_placement`, and upgraded `GestureCandidate` / `SelectionDebouncer` + `drag_padded_anchor` (`+/-18` DIP around `[min_y..max_y]`) so multi-line drags in Electron/VS Code webviews without UIA bounding rects stay unobstructed.
4. **Auto-Detect Language Direction & Identical-Output Safety Net**: Added `directionLocked` / `direction_locked` on `TranslateRequest`, routed `translator/mod.rs` using `effective_direction = detected_direction.unwrap_or(req.direction)`, expanded `EN_WORDS` and `ENGLISH_MARKERS` with 26 technical-prose terms, auto-detected `initialText` in `TranslateView` `onMount`, and added a one-shot direction-flip retry when unlocked natural-language text echoes identically.
5. **Real `[ Casual | Formal ]` Tone Styling on Google GTX**: Created `src-tauri/src/translator/tone_style.rs` with `apply_english_tone` preserving Tech-Safe `<__GL_...__>` placeholders (including drifted spacing/casing) and applying natural contractions/conversational phrasing vs expanded formal phrasing on GTX `id-en` outputs before token restoration, plus a descriptive tooltip on `HeaderBar`'s tone drawer.
6. **Subpixel Bottom Border Fix & Settings Header Clean-Up**: Updated `.raycast-shell` outer padding from `p-0` to `p-[1px]` and `BottomCapsuleBar` padding from `py-3` to `pt-3 pb-3.5` to prevent fractional DPI bottom/right border cropping, and removed the `"Raycast Monochrome"` pill badge from `SettingsView.tsx`.

## Changes Breakdown

### Backend (`src-tauri/`)
- `src-tauri/src/ipc.rs`: Added `direction_locked` (`#[serde(default)]`) to `TranslateRequest`, wired `direction_locked` into `translate_text`, added `PlatformBridge::on_set_compact_mode`, `AppState::notify_set_compact_mode`, `set_window_compact_mode`, `bulk_delete_words`, and updated unit tests.
- `src-tauri/src/main.rs`: Registered `ipc::bulk_delete_words` and `ipc::set_window_compact_mode`, added pure `compute_compact_window_height`, implemented `ShellRuntime::on_set_compact_mode`, updated `save_selection_silently` `TranslateRequest`, and added unit tests for shrink, expand, DPI scaling, and taskbar clamping.
- `src-tauri/src/wordbook/db.rs`: Added transactional `WordbookDb::delete_words(&[i64])` with input validation and unit tests covering empty/invalid lists, bulk counts, and trigger-verified rollback atomicity.
- `src-tauri/src/platform/mini_capsule.rs`: Updated `CAPSULE_WIDTH_DIP = 276`, `CAPSULE_DIVIDER_X_DIP = 152`, `CAPSULE_ANCHOR_GAP_DIP = 22`, Save Word text right inset to `12 DIP`, refined `compute_capsule_placement` with full-height anchor fallback, and added unit tests.
- `src-tauri/src/platform/selection_hook.rs`: Preserved `start_pt` in `GestureCandidate` and `SelectionDebouncer`, added `DRAG_ANCHOR_PAD_DIP = 18` and `drag_padded_anchor`, wired multi-line drag bounds into `flush_debounced_selection`, and added unit tests.
- `src-tauri/src/translator/lang_detect.rs`: Expanded `EN_WORDS` with 26 technical-prose words and added test coverage.
- `src-tauri/src/translator/tone_style.rs`: New module implementing Tech-Safe-preserving Casual and Formal English tone styling with 6 unit tests.
- `src-tauri/src/translator/mod.rs`: Declared `pub mod tone_style`, applied GTX `id-en` tone styling prior to `restore_tokens`, switched `translate_with_runner` to `F: Fn`, routed via `effective_direction`, added one-shot identical-output flip retry, and added 3 unit tests.

### Frontend (`src/`)
- `src/lib/types.ts`: Added optional `directionLocked?: boolean` on `TranslateRequest`.
- `src/lib/ipc.ts`: Exported `bulkDeleteWords` (with MockBridge validation/deletion) and `setWindowCompactMode` (MockBridge no-op).
- `src/App.tsx`: Changed `.raycast-shell` from `p-0` to `p-[1px]`.
- `src/components/BottomCapsuleBar.tsx`: Changed footer padding from `py-3` to `pt-3 pb-3.5`.
- `src/components/HeaderBar.tsx`: Added descriptive `title` tooltip on `data-testid="tone-drawer"`.
- `src/views/SettingsView.tsx`: Removed `"Raycast Monochrome"` pill badge from header.
- `src/views/TranslateView.tsx`: Added `.raycast-window` `ResizeObserver` (`height <= 455`), synchronized `compactMode || isShortWindow` with `setWindowCompactMode`, expanded `ENGLISH_MARKERS`, sent `directionLocked`, and auto-detected `initialText` in `onMount`.
- `src/views/WordbookView.tsx` & `src/styles/app.css`: Added `Select` bulk selection mode, bulk action bar, crisp monochrome checkboxes, and smoked glass delete confirmation modal (`role="alertdialog"`, `Esc` closes modal only).
- `src/__tests__/App.integration.test.tsx`, `src/lib/__tests__/ipc.test.ts`, `src/views/__tests__/TranslateView.test.tsx`, `src/views/__tests__/WordbookView.test.tsx`: Updated and expanded tests covering all 6 fixes.

## Architectural Rationale ("The Why")

- **Pure Geometry & Pipeline Helpers**: Extracting `compute_compact_window_height`, `drag_padded_anchor`, and `tone_style::apply_english_tone` into pure Rust functions enables deterministic headless unit testing across DPI levels, multi-monitor work areas, and Tech-Safe placeholder drift without requiring a live desktop GUI session.
- **Transactional Bulk Deletion**: Executing multi-row deletions inside a single `rusqlite::Transaction` guarantees all-or-nothing persistence and avoids N+1 auto-commit WAL fsync overhead.
- **Pre-Restoration GTX Tone Styling**: Applying `tone_style::apply_english_tone` strictly on `TranslationProvider::Gtx && direction == Direction::IdEn` before `tech_shield::restore_tokens` guarantees code identifiers, flags, URLs, and paths remain byte-for-byte intact while giving instant Casual vs Formal differentiation without requiring an API key.
- **ResizeObserver + Native SetSize Sync**: Combining CSS `@container glossa-win (max-height: 455px)` with a `ResizeObserver` and native `set_window_compact_mode` eliminates state desynchronization whenever the user manually resizes the window below 455px and clicks `"Show Quick Actions"`.

## Testing & Verification Evidence

All verification gates passed with zero errors and zero warnings:

- `npm run typecheck` (`tsc --noEmit`): PASS (0 errors)
- `npm run test` (`vitest run`): PASS (`5 test files passed, 44/44 tests passed`)
- `npm run build` (`vite build`): PASS (`dist/assets/index-COS9tM3X.js` 96.02 kB / 28.85 kB gzip; CSS 42.72 kB / 9.13 kB gzip)
- `cargo test --manifest-path src-tauri/Cargo.toml`: PASS (`153 passed; 0 failed`)
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: PASS (0 warnings)
- `cargo build --release --manifest-path src-tauri/Cargo.toml`: PASS
- `npm run tauri build`: PASS

### Release Binary Sizes (`C:/Users/rivol/Kantor/Translate/src-tauri/target`)
- Portable binary `glossa.exe`: **7,648,768 bytes (7.29 MB)**
- Windows 11 NSIS installer `Glossa_0.1.0_x64-setup.exe`: **2,748,291 bytes (2.62 MB)**

## Security & Breaking Changes Check

- **Zero low-level hooks**: Verified zero `WH_MOUSE_LL` or `WH_KEYBOARD_LL` hooks; continues using out-of-context `SetWinEventHook` + `RegisterHotKey`.
- **Zero process/app-name tracking**: Foreground process/window names are never queried or stored.
- **Copy-only action model**: No `Ctrl+V` or auto-paste simulation introduced.
- **Strict typing & hygiene**: Zero `any`, `@ts-ignore`, `@ts-expect-error`, em-dashes (`U+2014`), or decorative emojis across all changed files.
- **Backwards compatibility**: `TranslateRequest.direction_locked` uses `#[serde(default)]` (`false` when omitted), and all existing IPC commands and SQLite schemas remain fully backwards compatible.
