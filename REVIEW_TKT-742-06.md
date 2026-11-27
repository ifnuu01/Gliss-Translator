# TKT-742-06: SolidJS UI: Unified Translate Split Card, Shimmer & Status Notices

## 1. Feature Overview

Implemented the unified Glossa Translate interface and supporting status views in SolidJS, matching `design-refs/popup_ui_prototype.html` and `design-refs/DESIGN.md` with 100% English UI chrome and pure neutral Raycast Monochrome Smoked Glass tokens:

- **HeaderBar (`src/components/HeaderBar.tsx`)**: Renders `BrandMark` (Folded Monolith G) paired with the dynamic direction label (`English to Indonesian` or `Indonesian to English`, or status view title) with zero `"Glossa"` wordmark and zero foreground process name. Includes the smooth `28px` `.rc-tone-drawer` wrapping `GlidingSegmented` (`[ Casual | Formal ]`) when `direction === "id-en"`, the `28px` `Tech-Safe` micro-switch (`role="switch"`, `aria-checked`, `data-checked` updated in-place without unmounting DOM), and the `28px` circular `Pin` toggle synchronized with `setWindowPinned(next)` inside `.hit-44` touch targets.
- **BottomCapsuleBar (`src/components/BottomCapsuleBar.tsx`)**: Renders the `32x32` Compact Mode circle toggle (`.raycast-circle-btn` with `.hit-44` and `.rc-tooltip`), optional Settings and Edge Dock icon buttons, back navigation mode for status notices, and the right `.raycast-bottom-capsule` supporting `Copy Translation [Enter]` (`Copied` flash for `1000ms`), `Save [Ctrl+S]` (`Saved` flash for `1000ms`), loading `Cancel [Esc]`, and custom primary actions.
- **TranslateView (`src/views/TranslateView.tsx`)**: Symmetrical Split Card with `ScrollMaskArea` (`max-h-[196px]`, zero native scrollbar, CSS mask fade) wrapping both the left auto-growing `<textarea>` (`field-sizing: content` with `scrollHeight` fallback, placeholder `Select text anywhere or type here...`) and the right `text-left` (`leading-[1.62]`) output pane (`Type on the left to translate.`). Implements the center `Swap` button (`Alt+S`, `180deg` disc rotation, `135ms` crossfade-glide respecting `prefers-reduced-motion: reduce`), `directionLockedByUser` lock vs `>= 2` natural words auto-detection, `220ms` debounced translation with monotonic `reqId` stale-response dropping, loading shimmer (`Translating text...`, `.rc-skeleton-bar`, `Cancel [Esc]` calling `cancelTranslation(reqId)`), sub-selection aware `Save [Ctrl+S]` capped at 240 Unicode codepoints, `Enter` copy handling (`Shift+Enter` preserved in `<textarea>`, focused buttons unaffected), `Quick Actions` rows, and optional Wave 4 `App.tsx` wiring props.
- **StatusNoticeView (`src/views/StatusNoticeView.tsx`)**: Single clean alert card views for `mode="ready"` (`Ready to Translate`, primary action `Start Typing (ID to EN)`) and `mode="elevated"` (`Elevated Window Notice`, `role="alert"` Windows administrator capture restriction notice, primary action `Snap OCR [Alt+Shift+Q]` wired to `triggerSnapOcr`).
- **Vitest Suite (`src/views/__tests__/TranslateView.test.tsx`)**: 10 comprehensive `@solidjs/testing-library` tests verifying English chrome, ARIA roles, DOM preservation, swap lock, auto-detection, debounce/stale dropping/shimmer cancel, sub-selection save, copy/keyboard conflicts, and StatusNoticeView modes.

## 2. Changes Breakdown

All changes stay strictly within the ticket blast radius:

- `src/components/HeaderBar.tsx` (new): Raycast `28px` header bar with `BrandMark`, dynamic direction/status title, persistent `.rc-tone-drawer` (`[ Casual | Formal ]`), in-place `Tech-Safe` `role="switch"`, and `setWindowPinned`-synced `Pin` button.
- `src/components/BottomCapsuleBar.tsx` (new): Symmetrical `32px` footer with Compact Mode / optional Settings & Edge Dock / Back circle buttons and the `.raycast-bottom-capsule` action bar (`Copy Translation`, `Save`, `Cancel`, or custom primary action).
- `src/views/TranslateView.tsx` (new): Unified Split Card translator, `detectDirectionFromText` (`>= 2` natural words heuristic), `220ms` debounce + monotonic `reqId` guard, shimmer + `cancelTranslation`, sub-selection aware `saveWord` (240-char cap), `copyCleanText` (`1000ms` feedback), `Quick Actions`, and keyboard shortcuts (`Enter`, `Shift+Enter`, `Ctrl+S`, `Alt+S`, `Alt+W`, `Esc`).
- `src/views/StatusNoticeView.tsx` (new): `ready` (`Ready to Translate`) and `elevated` (`Elevated Window Notice` with `role="alert"` and `triggerSnapOcr`) status cards.
- `src/views/__tests__/TranslateView.test.tsx` (new): 10 Vitest unit/integration tests covering all acceptance criteria and edge cases.

No forbidden files (`src/styles/app.css`, `src/lib/*`, `src/App.tsx`, `src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, `package.json`, `src-tauri/*`) were modified.

## 3. Architectural Rationale ("The Why")

- **Fine-Grained In-Place Reactive Attributes**: In SolidJS, keeping `.rc-tone-drawer` and the `Tech-Safe` switch mounted while toggling `data-open`, `aria-checked`, and `data-checked` avoids DOM remounting so CSS transitions (`360ms`/`380ms` `cubic-bezier(0.22, 1, 0.36, 1)`) run seamlessly without flicker.
- **Monotonic `reqId` Cancellation Barrier**: Incrementing `currentReqId` on every new request, input clear, and `Esc` cancel guarantees that late-arriving network or IPC promises can never overwrite newer translation output or revive a cancelled shimmer state, even before backend cancellation completes.
- **Session-Scoped `directionLockedByUser` vs Auto-Detect**: Auto-detecting language only on `>= 2` natural alphabetic words prevents jarring direction flips on single technical identifiers, while manually clicking Swap (`Alt+S`) locks direction for the session so English technical keywords inside Indonesian messages never flip the user back.
- **Keyboard Focus Safety**: Checking both `document.activeElement` and `event.target` against interactive controls (`button`, `select`, `a[href]`, `role="button|radio|switch|tab"`) ensures `Enter` triggers `Copy Translation` inside `<textarea>` or on the canvas while leaving `Shift+Enter` newlines and focused button activations untouched.
- **Reusable Footer & Header Composition**: Parameterizing `HeaderBar` and `BottomCapsuleBar` allows both `TranslateView` and `StatusNoticeView` to share identical spacing (`px-5 py-3` header, `px-4 py-3` footer), `.hit-44` hit zones, and Raycast capsule primitives without duplicating markup.

## 4. Testing & Verification Evidence

Raw command outputs executed in `C:\Users\rivol\orca\workspaces\Translate\tkt-742-06-ui-translate-states`:

### `npm run typecheck`

```text
> glossa@0.1.0 typecheck
> tsc --noEmit
```
Exit code: `0`.

### `npm run test`

```text
> glossa@0.1.0 test
> vitest run


 RUN  v3.2.7 C:/Users/rivol/orca/workspaces/Translate/tkt-742-06-ui-translate-states

 ✓ src/lib/__tests__/ipc.test.ts (6 tests) 15ms
 ✓ src/components/__tests__/primitives.test.tsx (3 tests) 151ms
 ✓ src/views/__tests__/TranslateView.test.tsx (10 tests) 389ms

 Test Files  3 passed (3)
      Tests  19 passed (19)
   Start at  20:16:19
   Duration  3.76s (transform 1.23s, setup 0ms, collect 2.62s, tests 555ms, environment 4.44s, prepare 725ms)
```
Exit code: `0`.

### `npm run build`

```text
> glossa@0.1.0 build
> vite build

vite v6.4.6 building for production...
transforming...
✓ 14 modules transformed.
rendering chunks...
computing gzip size...
dist/index.html                  0.50 kB │ gzip: 0.32 kB
dist/assets/index-DccDLmPn.css  34.99 kB │ gzip: 7.82 kB
dist/assets/index-CRZrELjX.js   18.95 kB │ gzip: 7.72 kB
✓ built in 904ms
```
Exit code: `0`.

### Hygiene Audit

- Zero `any`, `@ts-ignore`, or `@ts-expect-error` across all 5 created TSX files (`ts_bad=0`).
- Zero em-dashes (`U+2014`) across all 5 created TSX files (`em_dash=0`).
- Zero decorative emojis and zero Indonesian UI chrome strings verified by automated test assertions.
- ARIA audit verified: `role="switch"` + `aria-checked` on `Tech-Safe`, `aria-pressed` on `Pin` and `Compact Mode`, `role="radiogroup"` + `role="radio"` on `[ Casual | Formal ]`, `role="region"` + `tabindex="0"` on translation output scroll area, `role="status"` + `aria-live="polite"` on shimmer and live announcements, and `role="alert"` on inline errors and `Elevated Window Notice`.

## 5. Security & Breaking Changes Check

- **Breaking Changes**: None. Existing Wave 1 primitives (`BrandMark`, `GlidingSegmented`, `ScrollMaskArea`), `src/styles/app.css`, `src/lib/*`, and `src/App.tsx` remain untouched. Optional props on `TranslateView` and `StatusNoticeView` provide clean contracts for Wave 4 `App.tsx` integration.
- **Privacy & Win32 Guardrails**: Zero app/process name tracking, copy-only primary action (`copyCleanText` without simulated `Ctrl+V`), safe error normalization (`normalizeGlossaError`) with zero swallowed empty `catch {}` blocks, and clean timer/listener teardown in `onCleanup`.
- **Gap-Finding Note**: When rendering `StatusNoticeView` in `elevated` mode, `Alt+Shift+Q` appears both inside the descriptive copy (`<span class="font-mono">`) and as the `.raycast-keycap` inside the `Snap OCR` button, matching `design-refs/popup_ui_prototype.html`. Future Wave 4 `App.tsx` wiring should pass `onElevatedRestricted` into `TranslateView` so `ELEVATED_WINDOW_RESTRICTED` IPC errors seamlessly switch the active view to `<StatusNoticeView mode="elevated" />`.
