---
id: TKT-742-06-ui-unified-translate-and-states
title: SolidJS UI: Unified Translate Split Card, Shimmer & Status Notices
status: TODO
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 3
depends_on: [TKT-742-01-foundation-tauri-solid-tokens]
tags: [frontend, solidjs, translate-ui, raycast, animations, accessibility]
---

* **Type**: Frontend / UI
* **Assigned Agent**: `agy`
* **File Targets**: `src/components/HeaderBar.tsx`, `src/components/BottomCapsuleBar.tsx`, `src/views/TranslateView.tsx`, `src/views/StatusNoticeView.tsx`, `src/views/__tests__/TranslateView.test.tsx`
* **Status**: Todo

# TKT-742-06: SolidJS UI: Unified Translate Split Card, Shimmer & Status Notices

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Read `design-refs/popup_ui_prototype.html`, `design-refs/DESIGN.md`, and `src/lib/types.ts` + `src/styles/app.css` from `TKT-742-01`.
- [ ] **Step 2:** Build `HeaderBar.tsx` (`BrandMark`, dynamic `English to Indonesian` / `Indonesian to English` title, smooth `28px` `[ Casual | Formal ]` drawer on `id-en`, `28px` `Tech-Safe` micro-switch, and `28px` circular `Pin` toggle) and `BottomCapsuleBar.tsx` (`32x32` Compact Mode circle toggle + `Copy Translation [Enter] | Save [Ctrl+S]` capsule).
- [ ] **Step 3:** Build `TranslateView.tsx` implementing the symmetrical Split Card, auto-growing `<textarea>` inside `ScrollMaskArea` (`max-h-[196px]`), `text-left` translated output inside `ScrollMaskArea` (`max-h-[196px]`), interactive center `⇄` Swap (`Alt+S` + `directionLockedByUser` lock + `135ms` crossfade-glide), `220ms` debounced translation + `Cancel [Esc]` loading shimmer, sub-selection aware `Save [Ctrl+S]`, and `Quick Actions` rows (`Save to Wordbook`, `Open Wordbook`, `Swap Languages`).
- [ ] **Step 4:** Build `StatusNoticeView.tsx` covering `Ready to Translate` (Empty state + `Start Typing (ID to EN)`) and `Elevated Window Notice` (Admin restriction alert card + 1-click `Snap OCR [Alt+Shift+Q]`).
- [ ] **Step 5:** Write comprehensive `@solidjs/testing-library` tests covering swap lock, Tech-Safe toggle, sub-selection save, shimmer cancellation, and 100% English UI labels; run `typecheck`, `test`, `build`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Antarmuka utama Glossa wajib memindahkan seluruh desain presisi Raycast Monochrome dari `design-refs/popup_ui_prototype.html` ke komponen SolidJS yang reaktif, 100% berbahasa Inggris pada UI chrome, tanpa DOM full-rebuild agar animasi switch dan swap semulus referensi.
- **End Goal:** Komponen `TranslateView`, `HeaderBar`, `BottomCapsuleBar`, dan `StatusNoticeView` yang 100% cocok dengan `popup_ui_prototype.html`, memakai primitif dari `TKT-742-01`, dan teruji penuh lewat Vitest.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src/components/HeaderBar.tsx`
  - `src/components/BottomCapsuleBar.tsx`
  - `src/views/TranslateView.tsx`
  - `src/views/StatusNoticeView.tsx`
  - `src/views/__tests__/TranslateView.test.tsx`
- **Forbidden Files / Directories:**
  - DO NOT touch `src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, `src/styles/app.css`, `src/lib/*`, or `src-tauri/*`. (Import shared primitives strictly from `src/components/{BrandMark,GlidingSegmented,ScrollMaskArea}` and `src/lib/{ipc,types}`).
- **Dependencies:**
  - Only packages installed by `TKT-742-01`.

## 3. Acceptance Criteria
- [ ] 1. **100% English UI Chrome**: Zero Indonesian UI labels (`Quick Actions`, `English to Indonesian`, `Indonesian to English`, `Save to Wordbook`, `Open Wordbook`, `Swap Languages`, `Copy Translation`, `Save`, `Select text anywhere or type here...`, `Translating text...`, `Cancel`, `Ready to Translate`, `Elevated Window Notice`).
- [ ] 2. `HeaderBar.tsx` renders `[BrandMark] + [Direction Label]` (zero `"Glossa"` word, zero app process name), reveals `28px` `[ Casual | Formal ]` drawer smoothly when `direction === "id-en"`, mutates `aria-checked`/`data-checked` on `Tech-Safe` (`28px`) smoothly without unmounting DOM, and keeps `Pin` (`28px`) synchronized with `set_window_pinned`. All controls preserve `.hit-44::after` `44x44px` hit zones.
- [ ] 3. Split Card uses `ScrollMaskArea` (`max-h-[196px]`, zero native scrollbar, CSS edge mask fade) on BOTH left `<textarea>` (`field-sizing: content` + scrollHeight fallback) and right `<p>` output (`text-left`, `leading-[1.62]`).
- [ ] 4. Clicking `⇄` (`Alt+S`) locks `directionLockedByUser = true` for the active session, rotates the swap disc smoothly (`180deg`), crossfades text (`135ms`), and toggles `English to Indonesian` <-> `Indonesian to English`. Auto-language-detect while typing (`>= 2` words) only fires when `directionLockedByUser === false`.
- [ ] 5. Sub-selection aware `Save [Ctrl+S]`: if `textarea.selectionStart !== textarea.selectionEnd`, saves the highlighted sub-selection; otherwise saves the trimmed source text (capped cleanly at `240` chars) with optional meaning/phonetic/pos.
- [ ] 6. `Cancel` / `Esc` while loading calls `cancel_translation(reqId)` immediately; `Copy Translation [Enter]` calls `copy_clean_text` and flashes `"Copied"` for `1000ms`.
- [ ] 7. `StatusNoticeView.tsx` renders single clean alert cards matching `popup_ui_prototype.html` without bloated checklists.

## 4. Edge Cases & Failure Scenarios
1. **Rapid Typing & Slow Network Responses:** Typing fast fires `220ms` debounce and bumps `reqId`; older responses arriving late MUST be ignored even before backend cancellation resolves.
2. **Empty Input Cleared by Backspace:** Clears target output gracefully to placeholder (`Type on the left to translate.`) without firing unnecessary IPC translation calls.
3. **Keyboard Shortcut Conflict Inside Buttons:** Pressing `Enter` while focused inside `<textarea>` or canvas copies translation (`!e.shiftKey`), whereas `Shift+Enter` inserts newline inside `<textarea>`, and `Enter` focused on a `<button>` triggers that button naturally.
4. **Prefers Reduced Motion:** Obeys `prefers-reduced-motion: reduce` without waiting on JS `setTimeout` animations.

## 5. Worker Gap-Finding & Improvement Protocol
- Verify zero `any` types and zero `@ts-ignore` suppressions across all TSX files.
- Audit all ARIA attributes (`role="switch"`, `aria-checked`, `role="radiogroup"`, `aria-live="polite"`, `role="alert"`).
- Document findings in `tickets/TKT-742-06-ui-unified-translate-and-states/penjelasan.md`.

## 6. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-06-ui-unified-translate-and-states/penjelasan.md` (and mirror to `REVIEW_TKT-742-06.md`).
