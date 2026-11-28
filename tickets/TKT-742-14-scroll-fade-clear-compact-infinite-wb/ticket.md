---
id: TKT-742-14-scroll-fade-clear-compact-infinite-wb
title: Fix Phantom Top Scroll Fade, Add Translate Clear Button, Default Quick Actions Collapsed & Wordbook Infinite Scroll
status: DONE
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 10
depends_on: [TKT-742-13-hide-window-minimize-bar-icon]
tags: [bugfix, scroll-fade, clear-button, compact-mode, infinite-scroll, skeleton, wordbook]
---

* **Type**: Bugfix & UX / Scroll Mask, Clear Button, Default Compact Mode & Wordbook Infinite Scroll
* **Assigned Agent**: `agy`
* **Seams & Blast Radius**:
  - `src/styles/app.css`
  - `src/components/ScrollMaskArea.tsx`
  - `src/views/TranslateView.tsx`
  - `src/App.tsx`
  - `src-tauri/tauri.conf.json`
  - `src-tauri/src/main.rs`
  - `src-tauri/src/wordbook/mod.rs`, `src-tauri/src/wordbook/db.rs`, `src-tauri/src/ipc.rs`
  - `src/lib/types.ts`, `src/lib/ipc.ts`
  - `src/views/WordbookView.tsx`
  - Unit tests: `src/views/__tests__/TranslateView.test.tsx`, `src/views/__tests__/WordbookView.test.tsx`, `src/__tests__/App.integration.test.tsx`, `src/lib/__tests__/ipc.test.ts`
  - Deliverables: `tickets/TKT-742-14-scroll-fade-clear-compact-infinite-wb/penjelasan.md`, `REVIEW_TKT-742-14.md`
* **Status**: Done

# TKT-742-14: Phantom Top Scroll Fade Fix, Translate Clear Button, Default Collapsed Quick Actions & Wordbook Infinite Scroll

## 1. Root Causes & Requirements
1. **Phantom Top Scroll Fade Mask at `scrollTop === 0`**:
   - Tailwind v4 / LightningCSS compiled `animation: rc-reveal-fade-start linear both, rc-hide-fade-end linear both;` in `src/styles/app.css` into `animation-duration: 0s, 0s;`. Combined with `animation-timeline: scroll(self block)` and `animation-fill-mode: both`, Chromium immediately applies `--fade-start: 26px` even when the pane is at `scrollTop === 0` or fits without scrolling.
   - Fix using explicit `@supports (animation-timeline: scroll())` longhands with `animation-duration: auto, auto;` (or fall back unconditionally to `ScrollMaskArea.tsx`'s `syncScrollFadeClasses` `more-start`/`more-end` classes if LightningCSS rewrites `animation-duration` to `0s`). At `scrollTop === 0`, `--fade-start` MUST be `0px`!
2. **Translate Clear Button**:
   - Add an unobtrusive `data-testid="clear-source-btn"` (`aria-label="Clear text"`, `title="Clear"`) in the top-right corner of the source pane whenever source text, translated text, or error is non-empty, canceling debounce + in-flight requests, clearing both panes + error, focusing `source-textarea`, and keeping `pr-6` text clearance so long text never collides with the icon.
3. **Default Quick Actions Collapsed on First Open**:
   - Start TranslateView in Compact Mode (`compactMode = true`, window initial height `340` in `src-tauri/tauri.conf.json` and `SizePx::new(680, 340)` fallback in `src-tauri/src/main.rs`) so Quick Actions is hidden until the user clicks `compact-mode-btn` (`Show Quick Actions`), and lift `compactMode` state to `src/App.tsx` so toggling persists across view switches.
4. **Wordbook Infinite Scroll with Smooth Skeleton Loading (No Pagination Buttons)**:
   - Extend SQLite (`wordbook/db.rs`), IPC (`ipc.rs`), and TS bridge (`lib/ipc.ts`, `lib/types.ts`) to support `limit` (default `25`, clamped `[1..300]`) and `offset` (default `0`) plus `hasMore: boolean`, lifting the hardcoded `300`-item ceiling so large wordbooks stream smoothly in `25`-item chunks.
   - Replace pagination/cap in `WordbookView.tsx` with automatic scroll-triggered infinite scroll (`IntersectionObserver` on `data-testid="wb-scroll-sentinel"` with `140px` rootMargin + `onScroll` bottom threshold + keyboard `ArrowDown` near end), smooth Raycast shimmer card skeletons (`wb-initial-skeleton`, `wb-infinite-skeleton`), row entrance animation (`prefers-reduced-motion` guarded), and `content-visibility: auto; contain-intrinsic-size: auto none auto 72px` (`wb-row-deferred`) applied strictly below the initial fold (`flatIndex >= 10`).

## 2. Acceptance Criteria
- [x] 1. `.rc-scroll-area` has `--fade-start: 0px` at `scrollTop === 0` and only fades top content after scrolling down (`scrollTop > 2`).
- [x] 2. `TranslateView` renders `clear-source-btn` cleanly when non-empty, cancels pending/in-flight translation, clears both panes and errors, and refocuses the textarea.
- [x] 3. Quick Actions starts hidden (`compactMode = true`, `aria-pressed="true"` on `compact-mode-btn`, initial window height `340`) on first open and expands cleanly when toggled, preserving state in `App.tsx`.
- [x] 4. Wordbook loads `25` items initially with card skeletons, automatically loads subsequent pages on scroll (`wb-scroll-sentinel` + `wb-infinite-skeleton`) beyond `300` entries with zero pagination/Load More buttons, and applies `wb-row-deferred` only to rows below the initial fold (`flatIndex >= 10`).
- [x] 5. All `npm run typecheck`, `npm run test`, `npm run build`, `cargo test`, and `cargo clippy -- -D warnings` gates pass cleanly.

## 3. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## 4. Deliverable Documentation
- Create `tickets/TKT-742-14-scroll-fade-clear-compact-infinite-wb/penjelasan.md` (and mirror to `REVIEW_TKT-742-14.md`).
