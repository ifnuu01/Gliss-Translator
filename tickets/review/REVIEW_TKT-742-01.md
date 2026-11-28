# TKT-742-01: Foundation: Tauri v2, SolidJS Primitives, Design Tokens & IPC Contracts

## 1. Feature Overview

Established the full-stack foundation for **Glossa** (Windows 11 floating translator, selection mini-capsule, magnetic edge dock, snap OCR, and personal wordbook) on branch `ifnuu01/tkt-742-01-foundation`:

- **Frontend Toolchain & Contracts**: Vite 6, SolidJS 1.9, Tailwind CSS v4, TypeScript 5.7, and Vitest 3 (`jsdom` + `@solidjs/testing-library`) with locked wire types in `src/lib/types.ts` and a dual-mode IPC client (`src/lib/ipc.ts`) that switches automatically between Tauri v2 `invoke` and a deterministic in-memory `MockBridge` when `__TAURI_INTERNALS__` is absent.
- **Raycast Monochrome Smoked Glass Tokens & Shared Primitives**: Ported the pure neutral dark/light palette (`#252525` to `#141414`, `#3B3B3B` language pill), `:where(.hit-44)` zero-specificity touch target helper, `@property --fade-start/--fade-end` scroll-mask rules, and scrollbar-free `.rc-scroll-area` into `src/styles/app.css`, paired with `BrandMark`, `GlidingSegmented`, `ScrollMaskArea`, and a minimal SolidJS app shell (`src/App.tsx`).
- **Tauri v2 Backend Scaffold & Atomic Config Store**: Scaffolded `src-tauri/` (`Cargo.toml`, `tauri.conf.json`, `build.rs`, `src/main.rs`, `src/config.rs`, `src/ipc.rs`, empty Wave 2/4 module placeholders, and multi-resolution app icons derived from `design-refs/glossa-logo.svg`). Implemented atomic `%APPDATA%\Glossa\config.json` persistence (`.tmp` + `sync_all` + rename, `.corrupt` backup recovery, `y_ratio` clamping) and registered all 13 typed IPC commands (`translate_text`, `cancel_translation`, `copy_clean_text`, `save_word`, `query_wordbook`, `delete_word`, `get_edge_dock_state`, `set_edge_dock_state`, `set_window_pinned`, `minimize_to_edge_dock`, `trigger_snap_ocr`, `get_config`, `save_config`).

---

## 2. Changes Breakdown

### Frontend Foundation (Commits `24afc3e`, `bb38228`, `8ff5c7d`)
- `package.json`, `package-lock.json`, `tsconfig.json`, `vite.config.ts`, `vitest.config.ts`, `index.html`: Configured SolidJS + Tailwind v4 + Vite + Vitest workspace scripts (`dev`, `typecheck`, `test`, `build`, `tauri`) and strict TypeScript compiler checks.
- `src/lib/types.ts`: Defined canonical shared contracts (`Direction`, `ReplyTone`, `DockSide`, `WordbookFilter`, `DateBucket`, `ThemeMode`, `TranslationProvider`, `TranslateRequest`, `TranslateResponse`, `WordEntry`, `WordbookPayload`, `EdgeDockConfig`, `ShortcutConfig`, `AiProviderConfig`, `AppConfig` with `openAtLogin: false`, `GlossaErrorCode`, `GlossaError`, `createDefaultConfig`).
- `src/lib/ipc.ts`, `src/lib/__tests__/ipc.test.ts`: Implemented typed Tauri `invoke` wrappers, `normalizeGlossaError`, `isTauriRuntime`, and a deterministic `MockBridge` covered by 6 unit tests.
- `src/styles/app.css`: Ported Raycast Monochrome Smoked Glass design tokens, `color-scheme: dark|light`, `:where(.hit-44)` / `.hit-44::after`, `@property --fade-start/--fade-end`, `.rc-scroll-area` (`scrollbar-width: none`), and `prefers-reduced-motion` rules.
- `src/components/BrandMark.tsx`, `src/components/GlidingSegmented.tsx`, `src/components/ScrollMaskArea.tsx`, `src/components/__tests__/primitives.test.tsx`: Built shared UI primitives (`Folded Monolith G` vector, `28px` pill glider with `360ms cubic-bezier(0.22, 1, 0.36, 1)`, CSS mask scroll fade with `more-start`/`more-end` listener fallback) with 3 component tests.
- `src/index.tsx`, `src/App.tsx`: Added minimal SolidJS entry point and foundation shell for Wave 3 views.

### Tauri v2 Backend & Icons
- `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`: Declared Tauri v2 (`tray-icon`), `serde`, `serde_json`, `thiserror`, `tokio`, `tokio-util`, `reqwest` (`native-tls`, `rustls`-free), `rusqlite` (`bundled`), `windows` v0.58 with Win32/WinRT features ready for Wave 2/4, `[lints.cargo] unused_dependencies = "allow"` (temporary until TKT-742-08 wires all Wave 2 modules), and release profile (`lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`).
- `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`: Configured transparent, frameless, shadowless, taskbar-hidden, initially hidden (`visible: false`) main window (`720x560`, min `480x360`), `glossa-tray` tray icon, strict CSP, `core:default` capability scoped to the single `main` window, and Windows NSIS current-user installer bundle (`bundle.targets: ["nsis"]`).
- `src-tauri/build.rs`: Runs `tauri_build::build()` and, on `windows` + `gnu` targets, emits a generated GCC `*endfile:` specs override in `OUT_DIR` to exclude WinLibs' duplicate `default-manifest.o` while preserving Tauri's embedded Common-Controls v6 manifest, app icon, and `VERSIONINFO`.
- `src-tauri/src/config.rs`: Implemented `AppConfig`, `EdgeDockConfig`, `ShortcutConfig`, `AiProviderConfig`, `ConfigStore`, atomic `.tmp` + `sync_all` + rename saves, `.corrupt` recovery fallback, `y_ratio` clamping (`0.05..=0.92`, default `0.56`), and 11 tempdir unit tests.
- `src-tauri/src/ipc.rs`: Implemented camelCase wire structs mirroring `src/lib/types.ts`, `GlossaError` serialization (`{ code, message }`), thread-safe `AppState` (`Mutex<AppConfig>` + `AtomicBool` pin flag), config/edge-dock commands backed by `ConfigStore`, input-validated typed stubs for Wave 2/4 commands, and 11 unit tests.
- `src-tauri/src/main.rs`: Configured release `windows_subsystem = "windows"`, managed `AppState::from_env()`, and registered all 13 IPC commands via `tauri::generate_handler!`.
- `src-tauri/src/platform/mod.rs`, `src-tauri/src/translator/mod.rs`, `src-tauri/src/wordbook/mod.rs`: Intentionally empty module placeholders reserved for Wave 2 and Wave 4 tickets.
- `src-tauri/icons/*`: Added `32x32.png`, `64x64.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, and multi-resolution `icon.ico` (16, 24, 32, 48, 64, 256 px) derived from `design-refs/glossa-logo.svg`.

---

## 3. Architectural Rationale ("The Why")

- **Single-Source IPC Parity**: Frontend (`src/lib/types.ts`, `src/lib/ipc.ts`) and backend (`src-tauri/src/config.rs`, `src-tauri/src/ipc.rs`) share identical camelCase JSON contracts and `SCREAMING_SNAKE_CASE` error codes (`GlossaErrorCode` / `ErrorCode`), verified by Rust serde tests and TypeScript strict checking so Wave 2 (Rust) and Wave 3 (SolidJS) can run in parallel with zero integration drift.
- **Dual-Mode Frontend IPC (`MockBridge`)**: Checking `"__TAURI_INTERNALS__" in window` lets `vitest` (`jsdom`) and Vite browser previews run deterministically without a Win32 host runtime while preserving exact Tauri `invoke` argument shapes (`{ req }`, `{ reqId }`, `{ cfg }`, `{ config }`).
- **Pre-Declared Wave 2 Cargo Dependencies**: Declaring `reqwest`, `rusqlite`, `tokio-util`, and `windows` in `src-tauri/Cargo.toml` during Wave 1 eliminates merge conflicts across parallel Wave 2 tickets (`TKT-742-02`..`05`), which only work inside their respective module directories.
- **Atomic Config Persistence with Non-Destructive Recovery**: Writing to `config.json.tmp`, calling `sync_all()`, and renaming prevents half-written configs on crash; renaming unreadable JSON to `config.json.corrupt` recovers startup cleanly without deleting user data.
- **Zero-Specificity Hit Targets & Progressive Scroll Fades**: Using `:where(.hit-44)` prevents `position: relative` from overriding Tailwind `.absolute` positioning on nested buttons, and `ScrollMaskArea` pairs CSS `animation-timeline: scroll()` with a lightweight scroll-listener fallback (`more-start` / `more-end`) for consistent WebView2 rendering.

---

## 4. Improvements & Gaps Identified

1. **GNU Linker Duplicate Manifest Warning & Common-Controls v6 Requirement (`src-tauri/build.rs`)**:
   - **Finding**: On this Windows 11 host, Rust runs the `stable-x86_64-pc-windows-gnu` toolchain (`rustc 1.100.0`) paired with WinLibs MinGW-w64 UCRT (`gcc 16.2.0`, `binutils 2.47`). WinLibs automatically appends `default-manifest.o` (containing a UCRT manifest at resource `RT_MANIFEST` ID `1`), which collided with `tauri-build`'s `libresource.a` manifest and caused `ld.exe: .rsrc merge failure: multiple non-default manifests` during `cargo test`.
   - **Failed Naive Approach**: Skipping Tauri's manifest via `WindowsAttributes::new_without_app_manifest()` removed the warning but caused the test binary to fail at startup with `0xc0000139 (STATUS_ENTRYPOINT_NOT_FOUND)` because Tauri's `comctl32.dll` dependency requires `Microsoft.Windows.Common-Controls` v6.0.0.0 from Tauri's manifest.
   - **Fix Applied**: Kept `tauri_build::build()` intact and added a targeted `windows` + `gnu` guard in `src-tauri/build.rs` that writes a minimal GCC `*endfile:` specs override (`no-default-manifest.specs`) into `OUT_DIR` without `default-manifest.o%s` and passes `cargo:rustc-link-arg-bins=-specs=...`. MSVC targets are unaffected, Common-Controls v6 remains embedded, and all 6 verification gates now pass with zero warnings.
2. **Host Toolchain Target Note (`x86_64-pc-windows-gnu` vs `msvc`)**:
   - The host has `stable-x86_64-pc-windows-gnu` with WinLibs MinGW-w64 UCRT installed (Visual Studio MSVC Build Tools are not installed on this machine). All crates (`tauri 2`, `rusqlite 0.32` bundled, `reqwest 0.12` native-tls, `windows 0.58`) compile and link cleanly on `x86_64-pc-windows-gnu`. When running release NSIS packaging in `TKT-742-08`, verify `WebView2Loader.dll` placement (handled automatically by `tauri-build` for `gnu`) and confirm NSIS target packaging on the release environment.
3. **Compatible Dependency Versions Locked**:
   - Frontend: `solid-js 1.9.5`, `@tauri-apps/api ^2.0.0`, `@tauri-apps/cli ^2.0.0`, `tailwindcss ^4.0.0`, `@tailwindcss/vite ^4.0.0`, `vite ^6.1.0` (resolved `6.4.6`), `vite-plugin-solid ^2.11.2`, `vitest ^3.0.7` (resolved `3.2.7`), `typescript ^5.7.3`.
   - Backend: `tauri 2` (`tray-icon`), `tauri-build 2` (`2.7.6`), `serde 1`, `serde_json 1`, `thiserror 2`, `tokio 1`, `tokio-util 0.7`, `reqwest 0.12` (`native-tls`), `rusqlite 0.32` (`bundled`), `windows 0.58`, `tempfile 3`.
4. **Deferred Cleanup for Wave 4 (`TKT-742-08`)**:
   - Remove `[lints.cargo] unused_dependencies = "allow"` from `src-tauri/Cargo.toml` once Wave 2 modules (`translator`, `wordbook`, `platform`) are wired into `src-tauri/src/main.rs`.
   - Expand `src-tauri/capabilities/default.json` only if Wave 3/4 introduces additional Tauri plugin permissions beyond `core:default`.

---

## 5. Verification Evidence

Toolchain verified on host:
- `rustc 1.100.0 (0ef1bc386 2026-11-09)`
- `cargo 1.100.0 (3acc79c0c 2026-11-05)`

Raw stdout/stderr from all 6 verification commands (exit code `0`, zero warnings):

```text
=== 1. npm run typecheck ===

> glossa@0.1.0 typecheck
> tsc --noEmit

=== 2. npm run test ===

> glossa@0.1.0 test
> vitest run


 RUN  v3.2.7 C:/Users/rivol/orca/workspaces/Translate/tkt-742-01-foundation

 ✓ src/lib/__tests__/ipc.test.ts (6 tests) 23ms
 ✓ src/components/__tests__/primitives.test.tsx (3 tests) 265ms

 Test Files  2 passed (2)
      Tests  9 passed (9)
   Start at  17:06:47
   Duration  7.86s (transform 1.22s, setup 0ms, collect 2.17s, tests 288ms, environment 7.39s, prepare 921ms)

=== 3. npm run build ===

> glossa@0.1.0 build
> vite build

vite v6.4.6 building for production...
transforming...
✓ 14 modules transformed.
rendering chunks...
computing gzip size...
dist/index.html                  0.49 kB │ gzip: 0.32 kB
dist/assets/index-BAtVj7w7.css  34.74 kB │ gzip: 7.80 kB
dist/assets/index-D_8mzBkM.js   18.95 kB │ gzip: 7.72 kB
✓ built in 2.10s
=== 4. cargo check ===
   Compiling glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-01-foundation\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 16.41s
=== 5. cargo test ===
   Compiling glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-01-foundation\src-tauri)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 22.61s
     Running unittests src\main.rs (src-tauri\target\debug\build\glossa/cf30da0f5c831c0b\out\glossa-cf30da0f5c831c0b.exe)

running 22 tests
test config::tests::defaults_match_frontend_contract ... ok
test config::tests::from_env_points_at_appdata_glossa_config ... ok
test ipc::tests::pinned_flag_tracks_latest_value ... ok
test config::tests::missing_file_yields_defaults_without_writing ... ok
test config::tests::serializes_with_camel_case_keys ... ok
test ipc::tests::every_frontend_error_code_is_known ... ok
test config::tests::sibling_paths_sit_next_to_config_json ... ok
test ipc::tests::error_serializes_to_frontend_shape ... ok
test ipc::tests::stubs_reject_empty_input_before_reporting_unavailable ... ok
test ipc::tests::translate_request_parses_frontend_payload ... ok
test ipc::tests::wordbook_payload_matches_frontend_shape ... ok
test ipc::tests::translate_response_omits_absent_optionals ... ok
test ipc::tests::wordbook_filter_accepts_only_known_values ... ok
test config::tests::save_then_load_round_trips_and_leaves_no_tmp_file ... ok
test ipc::tests::config_save_failure_maps_to_config_error_and_keeps_memory ... ok
test config::tests::partial_json_fills_missing_fields_with_defaults ... ok
test config::tests::wrong_typed_value_is_treated_as_corrupt ... ok
test config::tests::dock_y_ratio_is_clamped_on_load_and_save ... ok
test config::tests::corrupt_json_falls_back_to_defaults_and_keeps_a_backup ... ok
test ipc::tests::edge_dock_update_clamps_and_keeps_other_settings ... ok
test ipc::tests::config_starts_from_defaults_and_persists_saves ... ok
test config::tests::save_overwrites_existing_file ... ok

test result: ok. 22 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s

=== 6. cargo clippy ===
   Compiling glossa v0.1.0 (C:\Users\rivol\orca\workspaces\Translate\tkt-742-01-foundation\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 21.73s
```

---

## 6. Security & Zero-Suppression Check

- **Zero Type Suppressions**: Automated scan across all `src/**/*.ts` and `src/**/*.tsx` files confirmed 0 occurrences of `any`, `@ts-ignore`, `@ts-expect-error`, and `eslint-disable`.
- **Zero Clippy Warnings**: `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` passed with 0 warnings.
- **Anti-Slop Hygiene**: Automated scan across `src/`, `src-tauri/src/`, and config manifests confirmed 0 em-dashes (`U+2014`) and 0 decorative emojis. All UI chrome labels are 100% English.
- **Security & Privacy Invariants**:
  - `tauri.conf.json` sets `withGlobalTauri: false` and restricts CSP to `'self'` and Tauri IPC (`ipc: http://ipc.localhost`).
  - No hardcoded secrets or API keys (`aiProvider.apiKey` defaults to `""`).
  - No foreground process/app name tracking and no low-level global hooks (`WH_MOUSE_LL` / `WH_KEYBOARD_LL`).
  - Build artifacts (`src-tauri/target/`, `src-tauri/gen/`, `dist/`, `node_modules/`) remain excluded via `.gitignore`.
