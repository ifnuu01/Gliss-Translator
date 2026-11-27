---
id: TKT-742-10-responsive-transparency-motion-qa
title: Eliminate Black Window Corners, Fix Responsive Breakage, Smooth Open/Close Motion & Live Browser QA
status: TODO
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 6
depends_on: [TKT-742-09-ux-window-dock-polish]
tags: [bugfix, transparency, responsive, container-query, animation, webview2, dwm]
---

* **Type**: Bugfix / Transparency, Responsive Layout & Motion Polish
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/tauri.conf.json`, `src-tauri/src/platform/window_shell.rs`, `src-tauri/src/main.rs`, `src/styles/app.css`, `src/App.tsx`, `src/components/HeaderBar.tsx`, `src/components/BottomCapsuleBar.tsx`, `src/views/TranslateView.tsx`, `src/views/StatusNoticeView.tsx`, `src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, plus Vitest & Rust unit tests
* **Status**: Todo

# TKT-742-10: Eliminate Black Window Corners, Fix Responsive Breakage, Smooth Open/Close Motion & Live Browser QA

## 1. Verified Root Causes
1. **Black Corners / Dark Canvas Behind Transparent Floating Window**:
   - `:root` / `[data-theme="dark"]` in `src/styles/app.css` sets `color-scheme: dark` on `<html>`, causing Chromium/WebView2 to paint an opaque dark canvas backdrop behind `transparent` roots, while `.raycast-window` outer `box-shadow` and `backdrop-filter` bleed dark rectangular corners around the `border-radius`.
   - `window_shell.rs` did not explicitly set `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE` (`0xFFFFFFFE`) to suppress the Windows 11 1px DWM window border.
2. **Broken Responsive Layout Below `640px` Width or Short Heights (`< 455px`)**:
   - `TranslateView.tsx` uses `grid-cols-1 sm:grid-cols-2`, collapsing the Split Card into a stacked single-column layout below `640px` where the centered `⇄` Swap button collides with the `"English"` language pill and overlaps text, while fixed `Quick Actions` crushes the Split Card height down to ~24px when shrinking vertically.
3. **Abrupt Open/Hide Transitions**:
   - `main.rs` calls `window.show()` / `window.hide()` instantaneously without a synchronized enter/exit scale+fade stage or delayed-hide cancellation token (`hide_seq`).

## 2. Acceptance Criteria
- [ ] 1. `html`, `body`, and `#root` render strictly `rgba(0, 0, 0, 0)` transparent (`color-scheme` scoped to `.raycast-window` only, zero outer `.raycast-window` dark drop-shadow, `DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE`), eliminating all black corner artifacts.
- [ ] 2. `TranslateView` keeps a symmetrical `grid-cols-2` Split Card from `500px` (`minWidth`) up to `1080px` (`maxWidth`) with `@container glossa-win` progressive decluttering (`max-height: 455px` hides `Quick Actions`; `max-width: 580px` compacts header/pane padding & hides secondary row subtitles) so zero elements overlap, clip, or crush across `[500x340 .. 1080x820]`.
- [ ] 3. `HeaderBar`, `BottomCapsuleBar`, `WordbookView`, `SettingsView`, and `StatusNoticeView` fit cleanly inside `[500x340 .. 1080x820]` without wrapping or horizontal overflow.
- [ ] 4. Smooth open/close transitions (`170ms` enter scale+opacity, `120ms` exit scale+opacity via `.rc-window-stage`, `glossa://window-animate-in`, `glossa://window-animate-out`, and atomic `hide_seq` cancellation in `main.rs` so rapid re-opening mid-fade never gets hidden), honoring `prefers-reduced-motion`.
- [ ] 5. All Vitest + Cargo + Clippy tests pass, release `glossa.exe` + `Glossa_0.1.0_x64-setup.exe` rebuilt cleanly, and live browser QA across viewports confirms zero layout defects.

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
- Create `tickets/TKT-742-10-responsive-transparency-motion-qa/penjelasan.md` (and mirror to `REVIEW_TKT-742-10.md`).
