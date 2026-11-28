---
id: TKT-742-17-native-translate-and-status-views
title: Pixel-Faithful Native TranslateView, Compact Quick Actions & StatusNoticeView
status: IN PROGRESS
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 13
depends_on: [TKT-742-16-native-core-iced-shell-win32]
tags: [native-gui, iced, translate-view, status-notice, raycast-monochrome, pixel-parity]
---

* **Type**: Native UI Views (`src-native`)
* **Assigned Agent**: `agy`
* **Architectural Mandate**:
  - Keep `src-native` (`glossa-native.exe`) strictly separate from `src-tauri` (`glossa.exe`). Do NOT edit `src/` or add any Settings edition switcher.
* **Seams & Blast Radius**:
  - `src-native/src/components.rs`
  - `src-native/src/views/mod.rs`
  - `src-native/src/views/translate.rs`
  - `src-native/src/views/status_notice.rs`
  - `src-native/src/icons.rs`
  - `src-native/src/theme.rs`
  - `src-native/src/app.rs`
  - Deliverables: `tickets/TKT-742-17-native-translate-and-status-views/penjelasan.md`, `REVIEW_TKT-742-17.md`
* **Status**: In Progress

# TKT-742-17: Native `TranslateView`, Compact Quick Actions & `StatusNoticeView`

## 1. Acceptance Criteria
- [ ] 1. Reusable Raycast components in `src-native/src/components.rs` & `theme.rs`/`icons.rs`: monochrome toggle switch (`30x16` track + `12x12` sliding thumb), segmented pill `[ Casual | Formal ]`, keycap badges (`↵`, `Ctrl`, `S`, `Alt`, `W`, `Esc`, `Alt+Shift+Q`), `30x30` circular icon buttons with monochrome tooltips, rounded-rect language badges (`radius: 6.0`), `CompactToggle` (`=` uneven bars) icon, and animated shimmer bars (`45ms` tick while loading).
- [ ] 2. Per-view header parity: clean `G` + title; `Translate` adds `[ Casual | Formal ]` (only when `Direction::IdEn`) + `Tech-Safe` pill with `monochrome_switch` + circular `Pin` icon button with tooltip; `Wordbook` shows clean title + count; `Settings` shows clean `G` + `Settings`; `StatusNotice` shows title + `Pin`.
- [ ] 3. Pixel-faithful `TranslateView` Split Card (`src-native/src/views/translate.rs`): no `"Source"`/`"Translation"` header labels; editable source editor + top-right floating Clear (`×`) button (`stack![]`); `1px` vertical divider with overlapping centered circular `Swap` disc (`arrow_disc`); scrollable output pane + top-right floating `Speaker` button; dynamic top/bottom scroll fades strictly hidden at `scroll_offset == 0`; animated loading shimmer; inline error + `Retry` pill button; client-side `detect_direction_from_text`; sub-selection-aware `Save [Ctrl+S]` (`<= 240` chars); collapsible `Quick Actions` (`680x340` compact <-> `680x488` expanded by `±148px` clamped to `[320, 820]`).
- [ ] 4. Pixel-faithful Footer Bar: on `Translate`, bottom-left has **exactly 3** circular icon buttons (`CompactToggle`, `Settings`, `MinimizeBar`), NO `"More"` pill; bottom-right capsule (`Copy Translation [↵] | Save [Ctrl+S]` or `Cancel [Esc]`).
- [ ] 5. Pixel-faithful `StatusNoticeView` (`src-native/src/views/status_notice.rs`) for `Ready` (`Start Typing (ID to EN) [↵]`) and `Elevated` (`Snap OCR [Alt+Shift+Q]`), plus frameless window edge-resize affordances (`500..1080 x 320..820`).
- [ ] 6. Comprehensive unit tests (`detect_direction_from_text`, sub-selection save, `compute_compact_window_height`, scroll-fade flags at `scroll_top == 0`, zero edition switcher) and zero Clippy warnings across all crates + frontend checks pass.

## 2. Deliverable Documentation
- Create `tickets/TKT-742-17-native-translate-and-status-views/penjelasan.md` (and mirror to `REVIEW_TKT-742-17.md`).
