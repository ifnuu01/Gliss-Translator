---
id: TKT-742-08-snap-ocr-wiring-and-release
title: Windows.Media.Ocr Snap, System Tray, E2E Wiring & Release
status: DONE
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 4
depends_on:
  - TKT-742-02-translation-pipeline-tech-shield
  - TKT-742-03-sqlite-wordbook-engine
  - TKT-742-04-win32-extractor-selection-capsule
  - TKT-742-05-win32-magnetic-edge-dock-shell
  - TKT-742-06-ui-unified-translate-and-states
  - TKT-742-07-ui-wordbook-and-settings
tags: [integration, ocr, tray, e2e, release, tauri]
---

* **Type**: Fullstack / Integration & Release
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/platform/ocr_win.rs`, `src-tauri/src/platform/mod.rs`, `src-tauri/src/ipc.rs`, `src-tauri/src/main.rs`, `src/App.tsx`, `src/__tests__/App.integration.test.tsx`
* **Status**: Done

# TKT-742-08: Windows.Media.Ocr Snap, System Tray, E2E Wiring & Release

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Audit all merged Wave 2 (`translator`, `wordbook`, `platform/*`) and Wave 3 (`TranslateView`, `StatusNoticeView`, `WordbookView`, `SettingsView`) seams in `main`.
- [ ] **Step 2:** Implement `src-tauri/src/platform/ocr_win.rs` using Win32 desktop region capture overlay + offline `Windows.Media.Ocr` (`OcrEngine::TryCreateFromUserProfileLanguages`) for `Alt+Shift+Q` and Admin/Elevated fallback.
- [ ] **Step 3:** Complete `src-tauri/src/ipc.rs` and `src-tauri/src/main.rs` wiring: System Tray (`Folded Monolith G` icon + English menu: `Open Translate`, `Open Wordbook`, `Toggle Edge Dock`, `Settings`, `Quit`), `Open at Login` registry toggle (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), Global Hotkeys (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`), WinEvent selection & Edge Dock callbacks, and Tauri events (`glossa://open-translate`, `glossa://open-wordbook`, `glossa://elevated-restricted`, `glossa://word-saved`).
- [ ] **Step 4:** Wire `src/App.tsx` unified single-WebView router connecting all views (`translate`, `wordbook`, `settings`, `empty`, `error`), theme synchronization (`dark` / `light`), global event listeners, and keyboard shortcuts (`Alt+Q`, `Alt+W`, `Alt+S`, `Ctrl+S`, `Esc`).
- [ ] **Step 5:** Write E2E frontend integration tests (`src/__tests__/App.integration.test.tsx`), run full Rust + SolidJS test suites, clippy, and build both portable `glossa.exe` and the Windows 11 NSIS installer (`npm run tauri build` producing `src-tauri/target/release/bundle/nsis/Glossa_*_x64-setup.exe`).

## 1. Context & Objective ("The Why & What")
- **Problem:** Enam modul paralel dari Wave 2 & Wave 3 perlu disatukan menjadi aplikasi desktop Windows 11 yang utuh dengan fitur **Snap OCR** (`Alt+Shift+Q`) berbasis `Windows.Media.Ocr` bawaan Windows (0 KB bloat), menu System Tray berbahasa Inggris, dan rilis biner ultra-ringan.
- **End Goal:** Seluruh alur pengguna end-to-end berfungsi mulus (Block text -> Selection Pill -> Translate/Save Wordbook -> Edge Dock Drag/Snap/Toggle -> Snap OCR pada jendela Admin -> System Tray), lolos seluruh audit tes & keamanan, dan membangun `.exe` rilis berukuran ~3-5 MB.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src-tauri/src/platform/ocr_win.rs`
  - `src-tauri/src/platform/mod.rs`
  - `src-tauri/src/ipc.rs`
  - `src-tauri/src/main.rs`
  - `src/App.tsx`
  - `src/__tests__/App.integration.test.tsx`
- **Forbidden Files / Directories:**
  - Avoid refactoring internal algorithms inside `translator/`, `wordbook/`, or views unless fixing an explicit integration seam mismatch (which must be documented in `penjelasan.md`).

## 3. Acceptance Criteria
- [ ] 1. `ocr_win.rs` captures user-selected screen region (DPI-scaled physical pixels) and recognizes text locally via `Windows.Media.Ocr` (`OcrEngine`) without bundling Tesseract binaries, returning `Err` cleanly if region is canceled (`Esc`) or empty.
- [ ] 2. `main.rs` boots cleanly into Tray + Edge Dock without popping up an empty white window on login/launch (`visible: false` at startup), registers global hotkeys (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`), starts `SelectionHook` + `EdgeDock` + `ZOrderKeeper`, and cleanly shuts down hooks/windows on `Quit`.
- [ ] 3. Clicking `Elevated Window Notice -> Snap OCR` inside `StatusNoticeView` triggers `trigger_snap_ocr()`, routes recognized text back into `TranslateView`, and translates immediately.
- [ ] 4. Clicking `Save Word` on `Selection Capsule` executes background translation + `WordbookDb::save_word` upsert without waking/opening the main WebView2 pop-up window, then notifies `App.tsx` (`glossa://word-saved`) if already loaded.
- [ ] 5. Release & Installer build produces compact portable `glossa.exe` and Windows 11 NSIS installer (`src-tauri/target/release/bundle/nsis/Glossa_*_x64-setup.exe`) plus working `Open at Login` registry sync (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`); record exact binary & installer byte sizes in `penjelasan.md`, with zero compiler warnings (`clippy -- -D warnings`), zero `any`/`@ts-ignore`, and zero failing tests.

## 4. Edge Cases & Failure Scenarios
1. **Hotkey Already Registered by Another App:** Handle `RegisterHotKey` conflict gracefully (emit non-fatal warning badge / tray notification, never panic on startup).
2. **OCR Overlay Cancelled via `Esc` or Right-Click:** Dismiss overlay immediately and restore previous state cleanly.
3. **Rapid Edge Dock Click + Blur Race:** End-to-end verification of `WindowCoordinator` `150ms` blur guard in `main.rs` + `window_shell.rs`.
4. **Offline Mode:** When network is unavailable, Wordbook search, Edge Dock, Snap OCR, and Local Ollama (if configured) remain 100% functional while GTX shows clear recoverable message.

## 5. Worker Gap-Finding & Improvement Protocol
- Perform final cross-cutting security check (no arbitrary shell execution, strict clipboard history exclusion, masked API keys, zero `unsafe` Win32 blocks without documented invariants).
- Document binary size measurement and all verification evidence in `tickets/TKT-742-08-snap-ocr-wiring-and-release/penjelasan.md`.

## 6. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo build --release --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-08-snap-ocr-wiring-and-release/penjelasan.md` (and mirror to `REVIEW_TKT-742-08.md`) with full stdout/stderr and release `.exe` size verification.
