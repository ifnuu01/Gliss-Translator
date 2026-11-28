---
id: TKT-742-18-native-wordbook-settings-release-qa
title: Pixel-Faithful Native WordbookView, SettingsView, Release glossa-native.exe & Memory/Visual QA
status: TODO
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 14
depends_on: [TKT-742-17-native-translate-and-status-views]
tags: [native-gui, wordbook, settings, release, memory-benchmark, qa]
---

* **Type**: Native UI Views, Release Packaging & Empirical RAM / Visual Verification (`src-native`)
* **Assigned Agent**: `agy`
* **Seams & Blast Radius**:
  - `src-native/src/views/wordbook.rs`
  - `src-native/src/views/settings.rs`
  - `src-native/src/app.rs`
  - `src-native/src/theme.rs`
  - Deliverables: `tickets/TKT-742-18-native-wordbook-settings-release-qa/penjelasan.md`, `REVIEW_TKT-742-18.md`, release artifact `src-native/target/release/glossa-native.exe`
* **Status**: Todo

# TKT-742-18: Native `WordbookView`, `SettingsView`, Release Build & QA

## 1. Acceptance Criteria
- [ ] 1. Implement 1:1 Native `WordbookView`: search input (`Search saved words...`), `[ All | Today ]` filter toggle, `Select` multi-select toggle + bulk delete bar, date bucket groups (`Today`, `Yesterday`, `Earlier`), per-row speak & delete buttons, confirmation modal for delete/bulk-delete, and true infinite scroll (`on_scroll` bottom threshold loading next batch with shimmer skeleton).
- [ ] 2. Implement 1:1 Native `SettingsView`: `Dock Left`/`Dock Right`, `Open at Login` switch, `Smoked Glass Dark`/`Daylight Glass Light` theme selector, provider selector (`gtx`/`openai-compatible`/`gemini`/`ollama`), API key/endpoint/model fields, with ZERO edition switcher or mention of WebView2.
- [ ] 3. Build optimized release binary `cargo build --release --manifest-path src-native/Cargo.toml` (`glossa-native.exe`) while ensuring `src-tauri/target/release/glossa.exe` remains completely intact and separate.
- [ ] 4. Verify live running `glossa-native.exe` process footprint (`WorkingSet64` / Task Manager check confirming zero `msedgewebview2.exe` child processes and significantly lower RAM vs WebView2 edition) and visual parity against design references.

## 2. Deliverable Documentation
- Create `tickets/TKT-742-18-native-wordbook-settings-release-qa/penjelasan.md` (and mirror to `REVIEW_TKT-742-18.md`).
