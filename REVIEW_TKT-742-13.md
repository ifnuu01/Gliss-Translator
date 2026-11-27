# Implementation Report: TKT-742-13 - Replace Hide Window Icon with Minimalist Windows Minimize Bar

## 1. Feature Overview

This ticket replaces the 3-path arrow-down-to-bar SVG inside `data-testid="bottom-dock-btn"` in `BottomCapsuleBar` with a single centered horizontal minimize bar (`<path d="M3.25 8h9.5" />` in `viewBox="0 0 16 16"`, `13x13`, `stroke-width="1.55"`, `stroke-linecap="round"`). The button's `aria-label="Hide window to Edge Dock"` and `"Hide Window"` tooltip remain unchanged, and `TranslateView.test.tsx` is updated to assert the single horizontal bar geometry.

## 2. Changes Breakdown

- [src/components/BottomCapsuleBar.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-13-hide-window-minimize-bar-icon/src/components/BottomCapsuleBar.tsx#L134-L160):
  - Kept `data-testid="bottom-dock-btn"`, `aria-label="Hide window to Edge Dock"`, and `<span class="rc-tooltip z-20" aria-hidden="true">Hide Window</span>` intact.
  - Replaced the 3-path download-like arrow SVG (`M8 2.75v6.5`, `M5.25 6.75L8 9.5l2.75-2.75`, `M3.25 12.25h9.5`, plus `stroke-linejoin="round"`) inside `<span class="raycast-circle-btn">` with the single horizontal minimize bar SVG (`13x13`, `viewBox="0 0 16 16"`, `fill="none"`, `stroke="currentColor"`, `stroke-width="1.55"`, `stroke-linecap="round"`, `<path d="M3.25 8h9.5" />`).
- [src/views/__tests__/TranslateView.test.tsx](file:///C:/Users/rivol/orca/workspaces/Translate/tkt-742-13-hide-window-minimize-bar-icon/src/views/__tests__/TranslateView.test.tsx#L563-L571):
  - Updated `dockSvg` assertions to verify `viewBox === "0 0 16 16"`, `rect` count `0`, `path` count `1`, and `dockSvg?.querySelector("path")?.getAttribute("d") === "M3.25 8h9.5"`.
- Commit on `ifnuu01/tkt-742-13-hide-window-minimize-bar-icon`: `6955db2` (`feat(ui): replace hide window icon with minimalist minimize bar`).

## 3. Architectural Rationale ("The Why")

At `13x13` inside the monochrome circle button next to Settings, the 3-path arrow-down-to-bar glyph visually resembled a file download icon rather than a window hide or minimize action. Replacing it with a single centered horizontal bar (`y=8`, `x=3.25` to `12.75`) matches the native Windows 11 caption minimize affordance and aligns with the `1.55` stroke weight and `16x16` coordinate grid used by the adjacent `compact-mode-btn` icon in `BottomCapsuleBar`.

## 4. Testing & Verification Evidence

All verification gates ran in `C:/Users/rivol/orca/workspaces/Translate/tkt-742-13-hide-window-minimize-bar-icon` after the code and test edits:

- **Frontend Typecheck (`npm run typecheck`)**: PASS (`tsc --noEmit`, 0 errors).
- **Frontend Unit & Integration Tests (`npm run test`)**: PASS (`vitest run`, 5 test files, 44/44 tests passed in 4.76s):
  - `src/lib/__tests__/ipc.test.ts`: 6 passed (19ms)
  - `src/components/__tests__/primitives.test.tsx`: 3 passed (151ms)
  - `src/views/__tests__/TranslateView.test.tsx`: 15 passed (528ms)
  - `src/__tests__/App.integration.test.tsx`: 7 passed (645ms)
  - `src/views/__tests__/WordbookView.test.tsx`: 13 passed (811ms)
- **Frontend Production Build (`npm run build`)**: PASS (`vite build`, 26 modules transformed, built in 1.59s):
  - `dist/index.html`: `0.45 kB` (gzip `0.31 kB`)
  - `dist/assets/index-DwYj8ACI.css`: `42.72 kB` (gzip `9.13 kB`)
  - `dist/assets/event-PjFTKYpN.js`: `1.38 kB` (gzip `0.67 kB`)
  - `dist/assets/window-CPgHgGDH.js`: `13.59 kB` (gzip `3.33 kB`)
  - `dist/assets/index-Dx6pS9jw.js`: `95.96 kB` (gzip `28.84 kB`)

## 5. Security & Breaking Changes Check

- **Breaking Changes**: None. Button props (`onMinimizeToDock`), `data-testid="bottom-dock-btn"`, `aria-label`, tooltip text, and IPC handlers are unchanged.
- **Invariants Audit**:
  - 100% English UI chrome (`"Hide Window"`, `"Hide window to Edge Dock"`).
  - Accessibility preserved (`aria-label` on `<button>`, `aria-hidden="true"` on decorative `<svg>` and tooltip, 44px `.hit-44` target).
  - Zero `any`, `@ts-ignore`, `@ts-expect-error`, em-dashes (`U+2014`), or decorative emojis.

## 6. Proactive Insights & Recommendations

- Both `compact-mode-btn` and `bottom-dock-btn` in `BottomCapsuleBar` now share identical `13x13` dimensions, `viewBox="0 0 16 16"`, and `stroke-width="1.55"` geometry, keeping footer stroke weight uniform across the left action cluster.
