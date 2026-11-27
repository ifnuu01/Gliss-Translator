---
id: TKT-742-13-hide-window-minimize-bar-icon
title: Replace Hide Window Icon with Minimalist Windows Minimize Bar
status: TODO
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 9
depends_on: [TKT-742-12-pin-topmost-hide-icon-gtx-cache]
tags: [ui, icon, hide-window, bottom-capsule, ux]
---

* **Type**: UX Polish / Footer Hide Window Icon
* **Assigned Agent**: `agy`
* **Seams & Blast Radius**: `src/components/BottomCapsuleBar.tsx`, `src/views/__tests__/TranslateView.test.tsx`, `tickets/TKT-742-13-hide-window-minimize-bar-icon/penjelasan.md`, `REVIEW_TKT-742-13.md`
* **Status**: Todo

# TKT-742-13: Replace Hide Window Icon with Minimalist Windows Minimize Bar

## 1. Context
In `TKT-742-12`, the `data-testid="bottom-dock-btn"` icon was updated to an arrow-down-to-bar SVG (`M8 2.75v6.5`, `M5.25 6.75L8 9.5l2.75-2.75`, `M3.25 12.25h9.5`). In practice at `13x13` inside the monochrome circle next to Settings, this arrow-down icon looks like a download button rather than Hide / Minimize Window.

## 2. Exact Implementation Spec
1. In `src/components/BottomCapsuleBar.tsx` inside `data-testid="bottom-dock-btn"`:
   - Keep `aria-label="Hide window to Edge Dock"` and `<span class="rc-tooltip z-20" aria-hidden="true">Hide Window</span>` unchanged.
   - Replace the 3-path SVG inside `<span class="raycast-circle-btn">` with a crisp minimalist horizontal minimize bar matching the Raycast monochrome stroke weight:
     ```tsx
     <svg
       aria-hidden="true"
       width="13"
       height="13"
       viewBox="0 0 16 16"
       fill="none"
       stroke="currentColor"
       stroke-width="1.55"
       stroke-linecap="round"
     >
       <path d="M3.25 8h9.5" />
     </svg>
     ```
2. In `src/views/__tests__/TranslateView.test.tsx`:
   - Update the `bottom-dock-btn` SVG assertions (`dockSvg`) to expect `viewBox === "0 0 16 16"`, `rect` count `0`, `path` count `1`, and `dockSvg?.querySelector("path")?.getAttribute("d") === "M3.25 8h9.5"`.

## 3. Acceptance Criteria
- [ ] 1. `data-testid="bottom-dock-btn"` in `src/components/BottomCapsuleBar.tsx` renders the single horizontal minimize bar `<path d="M3.25 8h9.5" />` centered at `y=8` inside `viewBox="0 0 16 16"` with `stroke-width="1.55"`.
- [ ] 2. `aria-label="Hide window to Edge Dock"` and tooltip `"Hide Window"` remain intact and positioned cleanly above the button.
- [ ] 3. `src/views/__tests__/TranslateView.test.tsx` validates `path` count `1`, `d === "M3.25 8h9.5"`, and `rect` count `0`.
- [ ] 4. `npm run typecheck`, `npm run test`, and `npm run build` pass cleanly in the child worktree with zero TypeScript, CSS, or test regressions.

## 4. Verification Commands
```powershell
npm run typecheck
npm run test
npm run build
```

## 5. Deliverable Documentation
- Create `tickets/TKT-742-13-hide-window-minimize-bar-icon/penjelasan.md` (and mirror to `REVIEW_TKT-742-13.md`).
