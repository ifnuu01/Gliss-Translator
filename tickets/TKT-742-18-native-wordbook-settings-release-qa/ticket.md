---
id: TKT-742-18-native-wordbook-settings-release-qa
title: Pixel-Faithful Native WordbookView, SettingsView, Release glossa-native.exe & Memory/Visual QA
status: IN PROGRESS
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 14
depends_on: [TKT-742-17-native-translate-and-status-views]
tags: [native-gui, wordbook, settings, release, memory-benchmark, qa]
---

* **Type**: Native UI Views, Release Packaging & Empirical RAM / Visual Verification (`src-native`)
* **Assigned Agent**: `agy`
* **Architectural Mandate**:
  - Keep `src-native` (`glossa-native.exe`) strictly separate from `src-tauri` (`glossa.exe`). Do NOT edit `src/` or `src-tauri/` source logic, and ZERO Settings edition switcher between Native and WebView2.
* **Seams & Blast Radius**:
  - `src-native/src/views/mod.rs`
  - `src-native/src/views/wordbook.rs`
  - `src-native/src/views/settings.rs`
  - `src-native/src/theme.rs`
  - `src-native/src/components.rs`
  - `src-native/src/app.rs`
  - `src-native/src/icons.rs`
  - Deliverables: `tickets/TKT-742-18-native-wordbook-settings-release-qa/penjelasan.md`, `REVIEW_TKT-742-18.md`, release artifact `src-native/target/release/glossa-native.exe`
* **Status**: In Progress

# TKT-742-18: Native `WordbookView`, `SettingsView`, Release Build & QA

## 1. Acceptance Criteria
- [ ] 1. Pixel-faithful Native `WordbookView` (`src-native/src/views/wordbook.rs`): header with `Select` pill & `[ All | Today ]` segmented pill; full-width borderless search row (`120ms` debounce) + `Clear` keycap; multi-select bulk bar (`Select All`, `Clear`, `N selected`, `Delete Selected`, `Done`) + per-row checkboxes; true `25`-item infinite scroll via `scrollable::on_scroll` + pulsing monochrome skeletons (zero pagination buttons); `Today`/`Yesterday`/`Earlier` buckets with per-row Pronounce (`Speaker`) & Delete (`Trash`); centered confirmation modal overlay (`stack![]`, `Escape` dismisses modal first); smart height expand (`488px`) on Wordbook/Settings and restore (`340px`) on Compact Translate.
- [ ] 2. Pixel-faithful Native `SettingsView` (`src-native/src/views/settings.rs`): clean `G` + `Settings` header; all 6 grouped Raycast card sections (`General`, `Global Shortcuts`, `Edge Dock`, `Selection Pill`, `Appearance`, `Translation Engine`) using monochrome switches, segmented pills, compact monospace shortcut inputs, Raycast monochrome `pick_list`/`pick_list_menu_style`, per-provider endpoint/model placeholders, and ZERO edition switcher or mention of WebView2.
- [ ] 3. Comprehensive unit tests (`WORDBOOK_PAGE_SIZE = 25`, deduplication, confirmation modal state transitions, smart height expand/restore, Settings placeholders & zero edition switcher), zero Clippy warnings (`-D warnings`) across all 3 crates, and zero frontend regressions (`typecheck`, `vitest`, `vite build`).
- [ ] 4. Release builds for BOTH strictly separate standalone executables (`src-native/target/release/glossa-native.exe` and `src-tauri/target/release/glossa.exe`) plus empirical live `glossa-native.exe` memory footprint check (`WorkingSet64` / `PrivateMemorySize64` + `0` `msedgewebview2` child processes).

## 2. Deliverable Documentation
- Create `tickets/TKT-742-18-native-wordbook-settings-release-qa/penjelasan.md` (and mirror to `REVIEW_TKT-742-18.md`).
