---
id: TKT-742-17-native-translate-and-status-views
title: Pixel-Faithful Native TranslateView, Compact Quick Actions & StatusNoticeView
status: TODO
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 13
depends_on: [TKT-742-16-native-core-iced-shell-win32]
tags: [native-gui, iced, translate-view, status-notice, raycast-monochrome]
---

* **Type**: Native UI Views (`src-native`)
* **Assigned Agent**: `agy`
* **Seams & Blast Radius**:
  - `src-native/src/views/translate.rs`
  - `src-native/src/views/status_notice.rs`
  - `src-native/src/app.rs`
  - `src-native/src/theme.rs`
  - Deliverables: `tickets/TKT-742-17-native-translate-and-status-views/penjelasan.md`, `REVIEW_TKT-742-17.md`
* **Status**: Todo

# TKT-742-17: Native `TranslateView` & `StatusNoticeView`

## 1. Acceptance Criteria
- [ ] 1. Implement 1:1 Raycast Monochrome Split Card in `src-native` matching `src/views/TranslateView.tsx` and `src/styles/app.css`: editable source input with Clear button (`×`), circular swap button (`⇄`), read-only/selectable translation output with inline speaker button and retry button on error, Casual/Formal tone toggle for EN->ID, auto-detect indicator, and bottom language pills (`English` / `Indonesian`).
- [ ] 2. Collapsible `Quick Actions` section (collapsed by default on launch in `680x340` compact mode; expands smoothly resizing window to `680x488` when toggled via chevron pill) with `Save to Wordbook [Ctrl+S]`, `Open Wordbook [Alt+W]`, `Swap Languages [Alt+S]`.
- [ ] 3. Implement shimmer loading indicator, bottom/top scroll fade overlays (without phantom top fade when scrolled at top), and ephemeral toast banner.
- [ ] 4. Implement 1:1 `StatusNoticeView` (`ready` and `elevated` modes) with Snap OCR (`Alt+Shift+Q`) action and `Start Typing (ID to EN)` action.

## 2. Deliverable Documentation
- Create `tickets/TKT-742-17-native-translate-and-status-views/penjelasan.md` (and mirror to `REVIEW_TKT-742-17.md`).
