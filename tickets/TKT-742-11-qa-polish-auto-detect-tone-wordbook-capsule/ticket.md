---
id: TKT-742-11-qa-polish-auto-detect-tone-wordbook-capsule
title: Fix Compact Mode Expand/Shrink, Wordbook Confirmation & Bulk Delete, Auto-Detect Language, Casual/Formal Tone, Capsule Placement, Bottom Border & Settings Header Clean-Up
status: DONE
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 7
depends_on: [TKT-742-10-responsive-transparency-motion-qa]
tags: [bugfix, compact-mode, wordbook, confirmation-modal, bulk-delete, auto-detect, tone, mini-capsule, settings]
---

* **Type**: Bugfix / End-User UX, Auto-Detect, Tone Refinement, Selection Capsule & Wordbook Polish
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/ipc.rs`, `src-tauri/src/main.rs`, `src-tauri/src/wordbook/db.rs`, `src-tauri/src/translator/mod.rs`, `src-tauri/src/translator/lang_detect.rs`, `src-tauri/src/translator/tone_style.rs`, `src-tauri/src/platform/mini_capsule.rs`, `src-tauri/src/platform/selection_hook.rs`, `src/lib/types.ts`, `src/lib/ipc.ts`, `src/styles/app.css`, `src/App.tsx`, `src/components/HeaderBar.tsx`, `src/components/BottomCapsuleBar.tsx`, `src/views/TranslateView.tsx`, `src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, plus Vitest & Rust unit tests
* **Status**: Done

# TKT-742-11: End-User UX, Auto-Detect Language, Casual/Formal Tone, Selection Capsule & Wordbook Polish

## 1. Verified Root Causes
1. **Compact Mode / "Show Quick Actions" Button Broken Below `455px` Height**:
   - At height `<= 455px`, `.rc-quick-actions-wrap` is hidden by CSS `@container glossa-win`, while `TranslateView`'s `compactMode` signal starts `false` and toggling it never resizes the native Tauri window (`window.set_size`), so clicking `"Show Quick Actions"` does nothing visible.
2. **Wordbook Missing Delete Confirmation & Bulk Delete**:
   - Single-row trash button immediately calls `deleteWord(entry.id)` with no confirmation modal, and there is no multi-select / `bulk_delete_words` support.
3. **Selection Mini-Capsule `"Save Word"` Clipping & Overlap on Multi-Line / Tooltip Apps**:
   - `CAPSULE_WIDTH_DIP = 248` with divider at `148` leaves only `~64px` (`layout.width - 10 - (148 + 26)`) for `"Save Word"`, clipping the trailing `'d'` on live desktop DPI (`"Save Wor("`).
   - `CAPSULE_ANCHOR_GAP_DIP = 10` sits too close to native VS Code / editor inline hover popups, and `PointerSelectionGesture` only stores cursor release point instead of full drag start-to-end bounds when UIA `GetBoundingRectangles()` is unavailable.
4. **Identical-Language Echo Bug (`English` -> `English` on `en-id` or stale direction)**:
   - `translator/mod.rs` passed `req.direction` verbatim into `runner(...)` while ignoring `suggested = lang_detect::suggest_direction(...)`! In addition, Google GTX echoes English back verbatim if `sl=id&tl=en` is sent for English text when heuristics lack words like `none`, `existing`, `remain`, `compatible`, `layout`, `schema`.
5. **`[ Casual | Formal ]` Tone Had Zero Effect on Default Google GTX**:
   - `GtxClient::translate` ignored `tone`, so toggling `[ Casual | Formal ]` produced identical output unless a BYOK AI provider was configured.
6. **Subtle 1px Bottom Border Crop & Settings `"Raycast Monochrome"` Watermark Badge**:
   - Fractional Windows DPI scaling (`125%` / `150%`) clips the bottom 1px border when `.raycast-shell` uses `p-0`.
   - `SettingsView` header contains a distracting `"Raycast Monochrome"` pill badge looking like a watermark.

## 2. Acceptance Criteria
- [x] 1. Clicking `Compact Mode` / `Show Quick Actions` dynamically shrinks upward or expands downward via `set_window_compact_mode` (clamped inside `MONITORINFO.rcWork` `[340..820]` DIP), and `ResizeObserver` keeps button label/state synchronized when height `<= 455px`.
- [x] 2. `WordbookView` supports `"Select"` bulk-select mode (`Select All` / `Clear`, `N selected`, `Delete Selected`) + transactional SQLite `delete_words(&[i64])` / `bulk_delete_words`, and shows a monochrome `"Delete word?"` / `"Delete N words?"` confirmation modal (`role="alertdialog"`, `Esc` closes only modal) before deleting.
- [x] 3. Selection Mini-Capsule widens to `CAPSULE_WIDTH_DIP = 276` (`CAPSULE_DIVIDER_X_DIP = 152`), uses `CAPSULE_ANCHOR_GAP_DIP = 22` + full drag bounds (`start_pt`..`end_pt`) when UIA rects are absent, so `"Save Word"` never clips and the capsule clears selected text & inline tooltips cleanly.
- [x] 4. `translator/mod.rs` routes using `detected_direction.unwrap_or(req.direction)` (unless `direction_locked = true`), expands `EN_WORDS` / `ENGLISH_MARKERS`, and includes an automatic one-shot identical-output flip retry so English/Indonesian text translates properly instead of echoing unchanged.
- [x] 5. New `translator/tone_style.rs` applies clean, Tech-Safe-preserving Casual contractions vs Formal phrasing on GTX `id-en` output so toggling `[ Casual | Formal ]` visibly changes tone immediately even on default Google GTX, plus descriptive tooltip in `HeaderBar.tsx`.
- [x] 6. `.raycast-shell` uses `p-[1px]` + `BottomCapsuleBar` `pt-3 pb-3.5` to prevent bottom subpixel cropping, and `"Raycast Monochrome"` badge is removed from `SettingsView.tsx`.
- [x] 7. All Vitest (44/44), Cargo (153/153), Clippy (0 warnings) checks pass, release `glossa.exe` + `Glossa_0.1.0_x64-setup.exe` rebuilt cleanly, and live Orca Browser QA confirms zero defects.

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
- Create `tickets/TKT-742-11-qa-polish-auto-detect-tone-wordbook-capsule/penjelasan.md` (and mirror to `REVIEW_TKT-742-11.md`).
