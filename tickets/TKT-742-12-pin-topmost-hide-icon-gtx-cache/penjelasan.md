# Implementation Report: TKT-742-12 - Pin Always-on-Top Z-Order, Hide Window Icon, and Google GTX Cache + 429 Fallback

## 1. Feature Overview

This ticket resolves three production usability and reliability issues in Glossa:

1. **Pin Window Always-on-Top Z-Order**: Fixed pinned windows disappearing behind external applications on blur by applying Win32 `HWND_TOPMOST` via `window.set_always_on_top(pinned)` inside both `ShellRuntime::on_pinned_changed` and `ShellRuntime::position_and_show_main`, plus granting `core:window:allow-set-always-on-top` in Tauri capabilities.
2. **Hide Window Icon and Tooltip**: Replaced the ambiguous sidebar-panel rectangle icon and `"Edge Dock"` tooltip on `data-testid="bottom-dock-btn"` with a clear minimize/hide arrow-down-to-bar SVG icon, `"Hide Window"` tooltip, and `"Hide window to Edge Dock"` accessible label.
3. **Google GTX Rate-Limit Resilience**: Added a bounded 256-entry FIFO in-memory `TranslationCache` in `TranslatorService` (caching raw neutral GTX output prior to deterministic English tone styling), raised typing debounce in `TranslateView` from `220ms` to `300ms`, and added automatic HTTP `429` fallback to `api.mymemory.translated.net` for chunks up to `500` characters.

## 2. Changes Breakdown

- [src-tauri/src/main.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src-tauri/src/main.rs):
  - Wrapped `ShellRuntime.coordinator` in `Arc<Mutex<WindowCoordinator>>` so main-thread closures can safely capture coordinates.
  - Updated `ShellRuntime::on_pinned_changed` to call `window.set_always_on_top(pinned)` on the main thread and record `outer_position()` into `coordinator.pinned_origin` when `pinned == true` and `current_origin` was `None`.
  - Updated `ShellRuntime::position_and_show_main` to invoke `window.set_always_on_top(pinned)` before `unminimize()`, `show()`, and `set_focus()`.
  - Added unit test `pinned_z_order_state_stays_visible_across_blur_and_captures_main_thread_origin`.
- [src-tauri/capabilities/default.json](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src-tauri/capabilities/default.json):
  - Added `"core:window:allow-set-always-on-top"` to main window permissions.
- [src/components/BottomCapsuleBar.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src/components/BottomCapsuleBar.tsx):
  - Replaced the sidebar rectangle SVG inside `data-testid="bottom-dock-btn"` with a 3-path arrow-down-to-bar SVG (`13x13`, `viewBox="0 0 16 16"`, `stroke-width="1.55"`).
  - Updated tooltip text to `"Hide Window"` and `aria-label` to `"Hide window to Edge Dock"`.
- [src/views/TranslateView.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src/views/TranslateView.tsx):
  - Raised `DEBOUNCE_MS` from `220` to `300`.
- [src/views/__tests__/TranslateView.test.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src/views/__tests__/TranslateView.test.tsx):
  - Updated fake-timer assertions from `220ms` to `300ms` (`280ms` + `20ms` boundary check).
  - Added assertions verifying `bottom-dock-btn` `aria-label`, `"Hide Window"` tooltip, and 3-path SVG with zero `<rect>` elements.
- [src-tauri/src/translator/mod.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src-tauri/src/translator/mod.rs):
  - Added `MAX_TRANSLATION_CACHE_ENTRIES = 256`, `TranslationCacheKey`, and `TranslationCache` (`HashMap` + FIFO `VecDeque` eviction) inside `TranslatorService`.
  - Scoped `provider_tag` so `TranslationProvider::Gtx` omits tone from the cache key while `Gemini`, `OpenaiCompatible`, and `Ollama` include endpoint, model, and tone.
  - Moved `tone_style::apply_english_tone` to execute after cache lookup/insertion and after the Identical-Output Safety Net so GTX Casual/Formal switches serve in 0ms with zero duplicate HTTP calls while still producing distinct outputs.
  - Added 4 unit tests covering repeated cache hits, GTX Casual/Formal cache reuse, FIFO eviction beyond 256 entries, and provider key isolation.
- [src-tauri/src/translator/gtx_client.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-12-pin-topmost-hide-icon-gtx-cache/src-tauri/src/translator/gtx_client.rs):
  - Added `MYMEMORY_DEFAULT_ENDPOINT`, `MYMEMORY_MAX_CHUNK_CHARS = 500`, `build_mymemory_url`, `parse_mymemory_response`, and `GtxClient::translate_chunk_mymemory`.
  - Updated `GtxClient::translate` to automatically try MyMemory on HTTP `429` when `chunk.text.chars().count() <= MYMEMORY_MAX_CHUNK_CHARS`, falling back to the Google Translate 429 error if MyMemory also fails.
  - Added unit tests for `build_mymemory_url` and `parse_mymemory_response`.

## 3. Architectural Rationale ("The Why")

- **Main-thread z-order & coordinate capture**: Tauri/Win32 window z-order (`HWND_TOPMOST`) and `outer_position()` are safest on the UI main thread. Calling `set_always_on_top(pinned)` both on pin toggle and immediately prior to `show()`/`set_focus()` guarantees Win32 never loses the topmost flag across hide/re-show cycles or external focus switches.
- **Pre-tone caching for Google GTX**: Google GTX produces a single neutral English translation regardless of tone, whereas `tone_style::apply_english_tone` runs deterministically in microseconds. Caching raw masked GTX output before tone styling eliminates redundant network calls on Casual/Formal toggles and avoids masking echoed single-word outputs before the Identical-Output Safety Net runs.
- **Bounded FIFO RAM cache + MyMemory 429 fallback + 300ms debounce**: Capping cache entries at 256 guarantees negligible bounded RAM (~100 KB worst case) without persistence complexity, while raising typing debounce to 300ms reduces mid-phrase requests and MyMemory cushions transient GTX 429 bursts for short/medium chunks.

## 4. Testing & Verification Evidence

- **Frontend Typecheck (`npm run typecheck`)**: PASS (0 errors).
- **Frontend Unit & Integration Tests (`npm run test`)**: PASS (5 test files, 44/44 tests passed).
  - `src/lib/__tests__/ipc.test.ts`: 6 passed
  - `src/components/__tests__/primitives.test.tsx`: 3 passed
  - `src/views/__tests__/TranslateView.test.tsx`: 15 passed
  - `src/__tests__/App.integration.test.tsx`: 7 passed
  - `src/views/__tests__/WordbookView.test.tsx`: 13 passed
- **Frontend Production Build (`npm run build`)**: PASS (`dist/index.html` 0.45 kB, CSS 42.72 kB / 9.13 kB gzip, main JS 96.06 kB / 28.87 kB gzip).
- **Rust Unit Tests (`cargo test --manifest-path src-tauri/Cargo.toml`)**: PASS (160/160 tests passed, 0 failed).
- **Rust Clippy (`cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`)**: PASS (0 warnings, 0 errors).
- **Live Orca Browser QA (`http://127.0.0.1:4173/`)**: PASS
  - Verified `loadError: null`, `dockAria: "Hide window to Edge Dock"`, `tooltip: "Hide Window"`, `svgViewBox: "0 0 16 16"`, `svgPaths: 3`, `svgRects: 0`, Pin button toggle `aria-pressed: "false" -> "true" -> "false"`, and `hasEmDash: false`.
- **Release Binaries (`CARGO_TARGET_DIR='C:/Users/rivol/Kantor/Translate/src-tauri/target'`)**:
  - `C:\Users\rivol\Kantor\Translate\src-tauri\target\release\glossa.exe`: **7,668,224 bytes (7.31 MB)**
  - `C:\Users\rivol\Kantor\Translate\src-tauri\target\release\bundle\nsis\Glossa_0.1.0_x64-setup.exe`: **2,755,682 bytes (2.63 MB / 2.63 MiB)**

## 5. Security & Breaking Changes Check

- **Breaking Changes**: None. All IPC signatures, SQLite schema, config keys, and Copy-Only workflows remain backward compatible.
- **Invariants Audit**:
  - Zero `WH_MOUSE_LL` or `WH_KEYBOARD_LL` hooks.
  - Zero foreground process/app-name tracking.
  - 100% English UI chrome (`"Hide Window"`, `"Hide window to Edge Dock"`).
  - Zero `any`, `@ts-ignore`, `@ts-expect-error`, em-dashes (`U+2014`), decorative emojis, or clippy warnings.
  - MyMemory fallback uses `reqwest` HTTPS with the existing 8-second timeout and strict JSON `responseStatus == 200` validation; no user credentials or API keys are sent.

## 6. Proactive Insights & Recommendations

- **Identical-Output Safety Net Ordering Improvement**: Moving `tone_style::apply_english_tone` to execute after the Identical-Output Safety Net prevents deterministic tone rewrites (such as `"Hello"` -> `"Hey"`) from disguising an echoed single-word source and blocking automatic direction flip when unlocked.
- **Future Enhancement**: If a user frequently switches between an elevated window and a pinned Glossa window, consider exposing a subtle visual status indicator in Settings noting that Windows UIPI still places elevated windows above non-elevated topmost windows by OS security design.
