---
id: TKT-742-12-pin-topmost-hide-icon-gtx-cache
title: Fix Pin Always-on-Top Z-Order, Replace Hide Window Icon, and Add Google GTX Cache + 429 Fallback
status: TODO
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 8
depends_on: [TKT-742-11-qa-polish-auto-detect-tone-wordbook-capsule]
tags: [bugfix, pin, always-on-top, icon, tooltip, gtx, cache, rate-limit, fallback]
---

* **Type**: Bugfix / Pin Topmost Z-Order, Footer Hide Icon & Google GTX Rate-Limit Protection
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/main.rs`, `src-tauri/capabilities/default.json`, `src/components/BottomCapsuleBar.tsx`, `src-tauri/src/translator/mod.rs`, `src-tauri/src/translator/gtx_client.rs`, `src/views/TranslateView.tsx`, plus Vitest & Rust unit tests
* **Status**: Todo

# TKT-742-12: Pin Always-on-Top Z-Order, Hide Window Icon & Google GTX Rate-Limit Resilience

## 1. Verified Root Causes
1. **Pin ("Keep window always on top") Covered Behind External Windows on Click Outside**:
   - `ShellRuntime::on_pinned_changed` in `src-tauri/src/main.rs` updates `WindowCoordinator::set_pinned` (preventing blur auto-hide) but never calls `window.set_always_on_top(pinned)`. When clicking another app, Windows brings that app in front of Glossa (`skipTaskbar: true`), making Glossa vanish behind other windows.
2. **Confusing Hide Window Icon & Tooltip**:
   - `data-testid="bottom-dock-btn"` in `src/components/BottomCapsuleBar.tsx` renders a sidebar-panel rectangle icon with `"Edge Dock"` tooltip instead of a clear `"Hide Window"` / minimize-to-dock icon.
3. **Google GTX Uncached Repeated Calls & No HTTP 429 Resilience**:
   - Every keystroke pause (`220ms`) or Casual/Formal tone switch hits `translate.googleapis.com/translate_a/single` directly over the network with no client-side cache or HTTP `429` fallback.

## 2. Acceptance Criteria
- [ ] 1. `ShellRuntime::on_pinned_changed` and `position_and_show_main` explicitly invoke `window.set_always_on_top(pinned)` (`HWND_TOPMOST`), keeping pinned Glossa visible above other windows when clicking outside.
- [ ] 2. `data-testid="bottom-dock-btn"` renders an intuitive minimize/hide-to-dock arrow-down tray/bar icon and displays `"Hide Window"` tooltip cleanly above the button.
- [ ] 3. `TranslatorService` includes a bounded 256-entry in-memory `TranslationCache` keyed by `(provider, direction, tech_safe, masked_text)` so repeated phrases and GTX Casual/Formal switches serve in 0ms with zero duplicate GTX calls.
- [ ] 4. `GtxClient` automatically falls back to free `api.mymemory.translated.net` on HTTP `429` for chunks `<= 500` chars, and `TranslateView` raises debounce from `220ms` to `300ms`.
- [ ] 5. All Vitest, Cargo, Clippy checks pass, release `glossa.exe` + `Glossa_0.1.0_x64-setup.exe` rebuilt cleanly, and live Orca Browser QA confirms clean icon + tooltip + pin state + zero console errors.

## 3. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo build --release --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

## 4. Deliverable Documentation
- Create `tickets/TKT-742-12-pin-topmost-hide-icon-gtx-cache/penjelasan.md` (and mirror to `REVIEW_TKT-742-12.md`).
