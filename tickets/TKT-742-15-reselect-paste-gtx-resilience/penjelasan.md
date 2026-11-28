# Implementation Report: TKT-742-15

## 1. Feature Overview

Ticket `TKT-742-15` resolves three reliability and UX issues in Glossa:

1. **Same-Text Re-Selection Paste & Clear Synchronization**: Clearing the source pane and re-selecting the exact same text (via Selection Mini-Capsule, `Alt+Q`, or Snap OCR) now always pastes and translates again. Clearing also resets `App.tsx`'s `activeText` state so switching to Wordbook/Settings and back never resurrects stale cleared text, and `open_translate_view` emits `glossa://open-translate` on the main thread after `resume_webview` and `show()`.
2. **Google GTX Socket Hygiene, Retry & MyMemory Fallback + Retry UI**: `GtxClient` now configures `connect_timeout(4s)`, `pool_idle_timeout(20s)`, and `tcp_keepalive(15s)`, executes a `6s` attempt timeout, retries once with `Connection: close` on transient timeout, transport/connect error, or HTTP `5xx`, and automatically falls back to MyMemory (`<= 500` chars) on persistent `429`, `5xx`, timeout, or connect errors. `TranslateView` also renders a Raycast monochrome `Retry` button (`translate-retry-btn`) inside `translate-inline-error` when source text is non-empty.
3. **Selection Mini-Capsule Reliability**: `selection_hook.rs` lowers gesture polling cadence to `20ms`, checks `is_lbutton_down()` before consuming `SelectionDebouncer` (preventing drops during holds >80ms), preserves `from_win_event` across drag gestures, and accepts `EVENT_OBJECT_TEXTSELECTIONCHANGED` candidates via `should_surface_candidate_with_source` even when releasing slightly into non-I-beam margin. `extractor.rs` adds `try_extract_via_uia_with_rect_at` to fall back from `GetFocusedElement()` to `ElementFromPoint` plus up to 4 ancestors via `ControlViewWalker`.

## 2. Changes Breakdown

- [App.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src/App.tsx): Added monotonic `incomingTextSeq` signal incremented inside `batch(...)` within `routeToTranslate` whenever `text !== undefined`, and passed `incomingTextSeq={incomingTextSeq()}` and `onClearText={() => setActiveText("")}` to `<TranslateView>`.
- [TranslateView.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src/views/TranslateView.tsx): Added `incomingTextSeq` and `onClearText` props, updated `createEffect` to sync whenever `nextSeq !== lastSyncedSeq || nextInitial !== lastSyncedInitialText`, invoked `props.onClearText?.()` in both `handleClearText` and empty-trimmed `handleSourceInput`, and added `translate-retry-btn` (`class="rc-pill-btn mt-3"`) inside `translate-inline-error`.
- [main.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src-tauri/src/main.rs): Updated `open_translate_view` to queue `app.emit(EVENT_OPEN_TRANSLATE, ...)` through `self.run_on_main_window` after `self.show_explicit(trigger)` so FIFO main-thread execution completes `resume_webview(&window)` and `show()` first.
- [gtx_client.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src-tauri/src/translator/gtx_client.rs): Added `GTX_ATTEMPT_TIMEOUT_SECS = 6`, `HTTP_CONNECT_TIMEOUT_SECS = 4`, `with_endpoints`, socket/pool hygiene in `build_http_client()`, `6s` timeout in `translate_chunk_mymemory`, single `Connection: close` retry on Attempt 1 timeout/transport/`5xx`, automatic MyMemory fallback (`<= 500` chars) on persistent `429`/`5xx`/timeout/connect errors, and 3 `tokio::net::TcpListener` async tests.
- [selection_hook.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src-tauri/src/platform/selection_hook.rs): Updated `GESTURE_POLL_INTERVAL_MS` to `20`, added `pending_from_win_event`, `on_selection_changed_with_source`, `poll_ready_with_source`, and `should_surface_candidate_with_source`, moved `is_lbutton_down()` and `is_foreground_own_process()` guards before `poll_ready_with_source` in `flush_debounced_selection()`, passed `Some((pt.x, pt.y))` to `try_extract_via_uia_with_rect_at`, and added unit tests.
- [extractor.rs](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src-tauri/src/platform/extractor.rs): Extracted `extract_text_pattern_selection` and added `try_extract_via_uia_with_rect_at(point: Option<(i32, i32)>)` (`GetFocusedElement` -> `ElementFromPoint` -> up to 4 `ControlViewWalker` ancestors).
- Tests: [App.integration.test.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src/__tests__/App.integration.test.tsx) and [TranslateView.test.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-15-reselect-paste-gtx-resilience/src/views/__tests__/TranslateView.test.tsx).

## 3. Architectural Rationale ("The Why")

- **Batched Monotonic Sequence (`incomingTextSeq`) + Bidirectional Clear Sync**: Relying on string inequality alone fails whenever identical text is re-selected or cleared only locally in `TranslateView`. Pairing `activeText` with `incomingTextSeq` inside SolidJS `batch()` triggers one deterministic sync on re-selection without double-firing `translateText`, while `onClearText` keeps `App.tsx` aligned across view switches.
- **FIFO Main-Thread Event Ordering**: Queueing `glossa://open-translate` via `run_on_main_window` after `show_explicit` guarantees the WebView2 surface is resumed and visible before processing the incoming payload.
- **Stale Keep-Alive Recovery & Bounded Fallback**: Idle HTTP keep-alive connections across sleep or network transitions often stall until client timeout. Bounding `pool_idle_timeout` to 20s, adding `tcp_keepalive(15s)`, retrying once with `Connection: close`, and falling back to MyMemory keeps single-click translations responsive without changing IPC contracts.
- **Non-Destructive Mouse-Down Deferral & Ancestor UIA Lookup**: Deferring `flush_debounced_selection` while `VK_LBUTTON` is down avoids discarding valid selections held longer than 80ms, and walking up to 4 UIA ancestors from `ElementFromPoint` recovers `TextPattern` selections in Chromium/Edge headings when focus stays on the document root.

## 4. Testing & Verification Evidence

- **Typecheck (`npm run typecheck`)**: Passed (`tsc --noEmit`, exit code 0).
- **Frontend Tests (`npm run test`)**: Passed (5 test files, 49 tests passed, including new re-select paste + clear persistence integration test and `translate-retry-btn` test).
- **Production Frontend Build (`npm run build`)**: Passed (`vite build` built 26 modules in 1.60s).
- **Rust Tests (`cargo test --manifest-path src-tauri/Cargo.toml`)**: Passed (166 passed, 0 failed, including new `TcpListener` retry/fallback tests and `SelectionDebouncer` / `should_surface_candidate_with_source` tests).
- **Clippy (`cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`)**: Passed (0 warnings, exit code 0).

## 5. Security & Breaking Changes Check

- **Breaking Changes**: None. Existing public helpers (`with_endpoint`, `try_extract_via_uia_with_rect`, `should_surface_candidate`, `on_selection_changed`, `on_selection_changed_with_ibeam`, `on_selection_changed_with_drag`, `poll_ready`, `poll_ready_with_ibeam`, `poll_ready_with_drag`) remain backward-compatible.
- **Security & Privacy Invariants**: Zero `WH_MOUSE_LL`/`WH_KEYBOARD_LL` hooks, zero foreground process or app name queries in `extractor.rs` or `selection_hook.rs`, 100% English UI Chrome, zero `any` or `@ts-ignore`, and zero em-dashes (`U+2014`).
