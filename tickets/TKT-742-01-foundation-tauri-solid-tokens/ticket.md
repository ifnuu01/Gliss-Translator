---
id: TKT-742-01-foundation-tauri-solid-tokens
title: Foundation: Tauri v2, SolidJS Primitives, Design Tokens & IPC Contracts
status: DONE
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 1
depends_on: []
tags: [foundation, tauri, solidjs, tailwind, ipc, config]
---

* **Type**: Core / Foundation
* **Assigned Agent**: `agy`
* **File Targets**: `package.json`, `tsconfig.json`, `vite.config.ts`, `vitest.config.ts`, `index.html`, `src/index.tsx`, `src/App.tsx`, `src/lib/types.ts`, `src/lib/ipc.ts`, `src/styles/app.css`, `src/components/BrandMark.tsx`, `src/components/GlidingSegmented.tsx`, `src/components/ScrollMaskArea.tsx`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `src-tauri/src/main.rs`, `src-tauri/src/ipc.rs`, `src-tauri/src/config.rs`, `src-tauri/icons/*`
* **Status**: Done

# TKT-742-01: Foundation: Tauri v2, SolidJS Primitives, Design Tokens & IPC Contracts

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Verify/install Rust (`rustc` / `cargo` via `rustup`) and scaffold frontend Vite + SolidJS + Tailwind v4 + Vitest workspace.
- [ ] **Step 2:** Lock shared TypeScript contracts (`src/lib/types.ts`) and typed Tauri + `MockBridge` IPC layer (`src/lib/ipc.ts`).
- [ ] **Step 3:** Port Raycast Monochrome Smoked Glass design tokens, `.hit-44::after`, `@property --fade-start/--fade-end`, and scrollbar-free `.rc-scroll-area` rules from `design-refs/popup_ui_prototype.html` into `src/styles/app.css`, plus shared UI primitives (`BrandMark.tsx`, `GlidingSegmented.tsx`, `ScrollMaskArea.tsx`).
- [ ] **Step 4:** Scaffold Tauri v2 Rust crate (`Cargo.toml`, `tauri.conf.json`, `main.rs`, `config.rs`, typed stub `ipc.rs` for all 9 commands, and `glossa-logo.svg` icons).
- [ ] **Step 5:** Verify `npm run typecheck`, `npm run test`, `npm run build`, `cargo check`, and `cargo test`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Seluruh tiket Wave 2 (4 modul Rust paralel) dan Wave 3 (2 modul UI SolidJS paralel) membutuhkan fondasi kontrak tipe yang terkunci, prasyarat toolchain Rust + Node yang berfungsi di host Windows 11, token CSS Smoked Glass yang persis dengan prototipe yang sudah disetujui, serta komponen UI bersama (`GlidingSegmented`, `ScrollMaskArea`, `BrandMark`) agar tidak ada duplikasi kode di Wave berikutnya.
- **End Goal:** Repositori `Glossa` dapat dikompilasi bersih di frontend (`vite build`, `tsc --noEmit`, `vitest`) maupun backend (`cargo check`, `cargo test`), memiliki 100% warna netral murni (`#252525` -> `#141414`), dan mengekspor kontrak IPC lengkap untuk seluruh fitur Glossa.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - Frontend config & entry: `package.json`, `tsconfig.json`, `vite.config.ts`, `vitest.config.ts`, `index.html`, `src/index.tsx`, `src/App.tsx` (shell router minimal).
  - Shared frontend seam: `src/lib/types.ts`, `src/lib/ipc.ts`, `src/styles/app.css`.
  - Shared UI primitives (used independently by Wave 3 parallel tickets): `src/components/BrandMark.tsx`, `src/components/GlidingSegmented.tsx`, `src/components/ScrollMaskArea.tsx`.
  - Backend core scaffold: `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src-tauri/build.rs`, `src-tauri/src/main.rs`, `src-tauri/src/ipc.rs`, `src-tauri/src/config.rs`, `src-tauri/icons/*` (generated/derived from `design-refs/glossa-logo.svg`).
- **Forbidden Files / Directories:**
  - DO NOT implement translation pipelines (`src-tauri/src/translator/*`), SQLite queries (`src-tauri/src/wordbook/*`), Win32 hooks/overlays (`src-tauri/src/platform/*`), or full product views (`src/views/*`).
  - DO NOT modify `design-refs/*` or `tickets/*` specs (except adding your `penjelasan.md` on completion).
- **Dependencies:**
  - Frontend: `solid-js`, `@tauri-apps/api`, `tailwindcss` v4 + `vite-plugin-solid`, `typescript`, `vitest`, `@solidjs/testing-library`, `jsdom`.
  - Rust: `tauri` v2, `serde`, `serde_json`, `tokio` + `tokio-util`, `reqwest` (`rustls`-free using `native-tls` for Windows schannel), `rusqlite` (`bundled`), `windows` (`Win32` features ready for Wave 2), `thiserror`.
  - Release profile in `Cargo.toml`: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`.

## 3. Acceptance Criteria
- [ ] 1. Host Rust toolchain verified (`rustc --version`, `cargo --version`); if missing on Windows host, installed cleanly via `winget install --id Rustlang.Rustup -e --silent` (with Visual Studio Build Tools / `x86_64-pc-windows-msvc` target verified).
- [ ] 2. `src/lib/types.ts` defines exact contracts from `design-refs/ARCHITECTURE.md`: `Direction`, `ReplyTone`, `DockSide`, `WordbookFilter`, `DateBucket`, `TranslateRequest`, `TranslateResponse`, `WordEntry`, `WordbookPayload`, `EdgeDockConfig`, `AppConfig` (including `openAtLogin: boolean` defaulting `false`), `GlossaError`.
- [ ] 3. `src/lib/ipc.ts` routes to Tauri `invoke` when `"__TAURI_INTERNALS__" in window`, and automatically provides a deterministic `MockBridge` otherwise so Wave 3 UI development & Vitest run without needing Win32 runtime.
- [ ] 4. `src/styles/app.css` mirrors every Raycast token from `design-refs/DESIGN.md` and `design-refs/popup_ui_prototype.html` (`--win-bg`, `--pane-bg`, `--lang-pill-bg: #3B3B3B`, `:where(.hit-44)`, `.hit-44::after`, `@property --fade-start/--fade-end`, `.rc-scroll-area`, `scrollbar-width: none`, `color-scheme: dark|light`, `prefers-reduced-motion`).
- [ ] 5. `BrandMark.tsx` embeds the locked `Folded Monolith G` vector (`design-refs/glossa-logo.svg`), `GlidingSegmented.tsx` implements the `28px` pill glider (`360ms cubic-bezier(0.22, 1, 0.36, 1)`), and `ScrollMaskArea.tsx` implements the CSS mask edge fade + scroll listener fallback with zero ugly Windows scrollbars.
- [ ] 6. `src-tauri/src/ipc.rs` registers all 9 typed command stubs (`translate_text`, `cancel_translation`, `copy_clean_text`, `save_word`, `query_wordbook`, `delete_word`, `get_edge_dock_state`, `set_edge_dock_state`, `set_window_pinned`, `minimize_to_edge_dock`, `trigger_snap_ocr`, plus `get_config`/`save_config` if needed by `SettingsView`) and `config.rs` performs atomic JSON persistence under `%APPDATA%\Glossa\config.json` (plus tempdir unit test).
- [ ] 7. Zero `any`, zero `@ts-ignore`, zero em-dashes in UI copy, 100% English UI chrome, and all checks pass.

## 4. Edge Cases & Failure Scenarios
1. **Non-Tauri Browser Test Environment:** Importing `@tauri-apps/api/core` inside `vitest` (`jsdom`) or browser preview must never throw uncaught runtime errors when `__TAURI_INTERNALS__` is absent.
2. **Corrupt or Missing `%APPDATA%\Glossa\config.json`:** `config.rs` must fall back cleanly to safe defaults (`edge_dock.enabled = true`, `side = "right"`, `y_ratio = 0.56`, `tech_safe = true`, `theme = "dark"`) and write atomically via `.tmp` + rename.
3. **Scroll Mask Fallback Compatibility:** `ScrollMaskArea.tsx` must attach `more-start` / `more-end` classes when `CSS.supports("animation-timeline", "scroll()")` is false so WebView2 edge fades work consistently.
4. **Zero Specificity on `.hit-44`:** CSS MUST use `:where(.hit-44)` so `.absolute` utility classes on nested buttons always take precedence over `position: relative`.

## 5. Worker Gap-Finding & Improvement Protocol
- Audit `tauri.conf.json` window & bundle flags (`transparent: true`, `decorations: false`, `visible: false` startup in tray/edge-dock mode, `bundle.targets: ["nsis"]`, and multi-size `.ico` generated from `design-refs/glossa-logo.svg`).
- Verify whether any dependency version conflict exists in `Cargo.toml` or `package.json` and document chosen compatible versions in `penjelasan.md`.
- Record all improvements and discovered edge cases in `tickets/TKT-742-01-foundation-tauri-solid-tokens/penjelasan.md` under `Improvements & Gaps Identified`.

## 6. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-01-foundation-tauri-solid-tokens/penjelasan.md` (and mirror to `REVIEW_TKT-742-01.md`) containing:
  - Feature Overview
  - Changes Breakdown (file paths + summary)
  - Architectural Rationale ("The Why")
  - Improvements & Gaps Identified
  - Verification Evidence (raw command stdout/stderr from step 6)
  - Security & Zero-Suppression Check (no `any`, no `@ts-ignore`, no secrets)
