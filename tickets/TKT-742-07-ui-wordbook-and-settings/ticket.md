---
id: TKT-742-07-ui-wordbook-and-settings
title: SolidJS UI: Lifelong Wordbook & Raycast Settings View
status: TODO
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 3
depends_on: [TKT-742-01-foundation-tauri-solid-tokens]
tags: [frontend, solidjs, wordbook, settings, raycast, accessibility]
---

* **Type**: Frontend / UI
* **Assigned Agent**: `agy`
* **File Targets**: `src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, `src/views/__tests__/WordbookView.test.tsx`
* **Status**: Todo

# TKT-742-07: SolidJS UI: Lifelong Wordbook & Raycast Settings View

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Read `design-refs/popup_ui_prototype.html` (Wordbook tab), `design-refs/06-raycast-windows-settings-dark.png`, `design-refs/DESIGN.md`, and Wave 1 shared primitives (`BrandMark.tsx`, `GlidingSegmented.tsx`, `ScrollMaskArea.tsx`, `src/lib/ipc.ts`, `src/lib/types.ts`).
- [ ] **Step 2:** Implement `WordbookView.tsx`: search bar header (`Search saved words...`) + `28px` `[ All | Today ]` `GlidingSegmented` filter + `ScrollMaskArea` (`max-h-[304px]`) displaying chronological sections (`Today`, `Yesterday`, `Earlier`) with always-visible meanings, phonetic + POS badge, TTS speaker button, and subtle delete action on hover/focus.
- [ ] **Step 3:** Wire `ArrowUp` / `ArrowDown` keyboard row selection + `scrollIntoView({ block: "nearest" })`, `"No matching words"` empty-search recovery, and `Back to Translate [Esc]` footer capsule.
- [ ] **Step 4:** Implement `SettingsView.tsx` in exact Raycast Monochrome style (100% English): `Open at Login` (`Launch Glossa automatically when Windows starts`), Global Shortcuts (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`), Edge Dock (`Enable Edge Dock`, `[ Dock Left | Dock Right ]`, `Idle Edge Peek` `6px`), Global Selection Capsule (`Enable Selection Pill`), Appearance (`Smoked Glass Dark` / `Daylight Glass Light`), and Optional AI Provider (`Google GTX Default` vs `BYOK API Key / Local Ollama Endpoint` for `Casual | Formal` tone).
- [ ] **Step 5:** Add Vitest tests covering search filtering, `[ All | Today ]` toggle, `ArrowUp`/`ArrowDown` navigation, Settings persistence via IPC, and run `typecheck`, `test`, `build`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Pengguna membutuhkan kamus kosakata permanen lintas waktu yang langsung siap dicari saat ditekan `Alt+W` tanpa tombol buka-tutup arti, tanpa batang scrollbar kaku, dan panel Settings yang rapi untuk mengatur Edge Dock, Selection Pill, shortcut, tema, dan BYOK AI secara instan dalam 100% Bahasa Inggris.
- **End Goal:** Komponen `WordbookView.tsx` dan `SettingsView.tsx` yang berjalan independen di Wave 3 tanpa ketergantungan pada `TKT-742-06`, terhubung rapi ke kontrak `ipc.ts`.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src/views/WordbookView.tsx`
  - `src/views/SettingsView.tsx`
  - `src/views/__tests__/WordbookView.test.tsx`
- **Forbidden Files / Directories:**
  - DO NOT modify `src/views/TranslateView.tsx`, `src/views/StatusNoticeView.tsx`, `src/components/HeaderBar.tsx`, `src/components/BottomCapsuleBar.tsx`, `src/styles/app.css`, or `src-tauri/*`.
- **Dependencies:**
  - Import primitives exclusively from `src/components/{BrandMark,GlidingSegmented,ScrollMaskArea}` and `src/lib/{ipc,types}`.

## 3. Acceptance Criteria
- [ ] 1. **100% English UI Chrome**: `"Search saved words..."`, `All` / `Today`, `Today` / `Yesterday` / `Earlier`, `"No matching words"`, `"Back to Translate"`; Settings uses clear English labels (`Open at Login`, `Edge Dock`, `Dock Left` / `Dock Right`, `Idle Edge Peek`, `Selection Capsule`, `Theme`, `Translation Engine`).
- [ ] 2. Wordbook auto-focuses `#wb-search-input` on open, debounces/queries `query_wordbook(query, filter)`, renders meanings directly (zero `"Lihat Arti"` / `"Sembunyikan Arti"` clutter), and displays NO app process names (`VS Code`, etc.).
- [ ] 3. Wordbook list is enclosed in `ScrollMaskArea` (`max-h-[304px]`) with zero default Windows scrollbar and supports `ArrowDown`/`ArrowUp` row navigation both from the search input and inside the list container.
- [ ] 4. Clicking `Dock Left` / `Dock Right` or toggling `Idle Edge Peek` in `SettingsView.tsx` invokes `set_edge_dock_state` immediately so users feel live feedback on the Edge Dock handle.
- [ ] 5. API keys entered in Settings BYOK section are stored strictly via masked `<input type="password">` and persisted securely through config IPC without ever printing raw keys to logs or console.
- [ ] 6. `Esc` anywhere in `WordbookView` or `SettingsView` returns cleanly via `onBack()` prop to `Translate`.

## 4. Edge Cases & Failure Scenarios
1. **Hundreds / Thousands of Saved Words:** Debounce search input cleanly (`120ms`) and cap rendered page cleanly matching backend `LIMIT 300` without lag.
2. **Search Returns Zero Matches:** Show calm `"No matching words"` card with one-click reset button (`Show All Words`) when `filter === "today"` or `query` is non-empty.
3. **Speech Synthesis Unavailable:** Guard `window.speechSynthesis` availability cleanly without uncaught exceptions inside test runners (`jsdom`).

## 5. Worker Gap-Finding & Improvement Protocol
- Confirm all touch targets inside `WordbookView` & `SettingsView` respect `.hit-44::after` and `28px`/`32px` visual capsule harmony.
- Document findings in `tickets/TKT-742-07-ui-wordbook-and-settings/penjelasan.md`.

## 6. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-07-ui-wordbook-and-settings/penjelasan.md` (and mirror to `REVIEW_TKT-742-07.md`).
