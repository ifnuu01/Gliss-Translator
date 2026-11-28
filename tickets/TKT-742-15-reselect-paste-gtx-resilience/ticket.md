---
id: TKT-742-15-reselect-paste-gtx-resilience
title: Fix Same-Text Re-Selection Paste After Clear, Google GTX Timeout/Retry/Fallback Resilience & Selection Mini-Capsule Reliability
status: TODO
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 11
depends_on: [TKT-742-14-scroll-fade-clear-compact-infinite-wb]
tags: [bugfix, reselect-paste, clear, gtx, timeout, retry, fallback, selection-capsule, uia]
---

* **Type**: Bugfix / Re-Select Paste Sync, GTX Network Resilience & Win32 Selection Capsule Reliability
* **Assigned Agent**: `agy`
* **Seams & Blast Radius**:
  - `src/App.tsx`
  - `src/views/TranslateView.tsx`
  - `src-tauri/src/main.rs`
  - `src-tauri/src/translator/gtx_client.rs`
  - `src-tauri/src/platform/selection_hook.rs`
  - `src-tauri/src/platform/extractor.rs`
  - Tests: `src/__tests__/App.integration.test.tsx`, `src/views/__tests__/TranslateView.test.tsx`, plus Rust unit tests in `gtx_client.rs` and `selection_hook.rs`
  - Deliverables: `tickets/TKT-742-15-reselect-paste-gtx-resilience/penjelasan.md`, `REVIEW_TKT-742-15.md`
* **Status**: Todo

# TKT-742-15: Re-Select Paste Fix, Google GTX Timeout Resilience & Selection Capsule Reliability

## 1. Verified Root Causes
1. **Re-selecting identical text after Clear / Hide fails to paste**:
   - `App.tsx` keeps `activeText` in a plain SolidJS signal (`===` equality ignores identical strings) and `TranslateView` checks `nextInitial !== lastSyncedInitialText`, while `handleClearText` did not reset `App.tsx` `activeText`.
   - `open_translate_view` in `src-tauri/src/main.rs` emitted `EVENT_OPEN_TRANSLATE` from a worker thread instead of queuing it on the main thread after `resume_webview(&window)` and `show()`.
2. **`Google Translate request timed out after 8s.` with no retry/fallback/Retry UI**:
   - `build_http_client()` in `src-tauri/src/translator/gtx_client.rs` lacked `connect_timeout`, `pool_idle_timeout`, and `tcp_keepalive`, allowing idle keep-alive sockets to stall until 8s timeout.
   - `GtxClient::translate` lacked a fresh-connection (`Connection: close`) retry on transport timeout/`5xx` and only fell back to MyMemory on HTTP `429`.
   - `TranslateView` had no one-click `Retry` action on `translate-inline-error`.
3. **Selection Mini-Capsule misses some text highlights (e.g. Chrome/Edge headings)**:
   - `flush_debounced_selection()` in `src-tauri/src/platform/selection_hook.rs` called `poll_ready_with_drag()` (clearing `pending_since_ms`) before checking `is_lbutton_down()`, dropping selections held >80ms.
   - `try_extract_via_uia_with_rect()` in `src-tauri/src/platform/extractor.rs` only inspected `GetFocusedElement()`, skipping `ElementFromPoint` + ancestor `TextPattern` lookup.
   - Releasing a drag slightly past text into margin failed `should_surface_candidate(None, false)` even when genuine `EVENT_OBJECT_TEXTSELECTIONCHANGED` arrived.

## 2. Acceptance Criteria
- [ ] 1. Clearing text and re-opening Translate with identical highlighted text (`glossa://open-translate`) always pastes and translates cleanly via `incomingTextSeq` + `onClearText` + ordered main-thread event emission.
- [ ] 2. `GtxClient` configures `connect_timeout(4s)`, `pool_idle_timeout(20s)`, `tcp_keepalive(15s)`, retries once with `Connection: close` (`6s` attempt timeout) on transient timeout/transport/`5xx`, automatically falls back to MyMemory (`<= 500` chars) on persistent `429`/`5xx`/timeout/connect errors, and `TranslateView` exposes `translate-retry-btn` on inline errors.
- [ ] 3. `selection_hook.rs` checks `is_lbutton_down()` before consuming `SelectionDebouncer`, uses `20ms` gesture polling, tracks `from_win_event` reliably across drags, and `extractor.rs` adds `try_extract_via_uia_with_rect_at` (`GetFocusedElement` -> `ElementFromPoint` -> up to 4 ancestors via `ControlViewWalker`).
- [ ] 4. New mock-server `tokio::test`s in `gtx_client.rs`, debouncer/source tests in `selection_hook.rs`, `App.integration.test.tsx`, and `TranslateView.test.tsx` pass alongside all full frontend & Rust verification gates (`typecheck`, `vitest`, `vite build`, `cargo test`, `cargo clippy -- -D warnings`).

## 3. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## 4. Deliverable Documentation
- Create `tickets/TKT-742-15-reselect-paste-gtx-resilience/penjelasan.md` (and mirror to `REVIEW_TKT-742-15.md`).
