# TKT-742-07: SolidJS UI: Lifelong Wordbook & Raycast Settings View

## 1. Feature Overview

Implemented the standalone SolidJS views for Glossa's **Lifelong Wordbook** (`src/views/WordbookView.tsx`) and **Raycast Monochrome Settings** (`src/views/SettingsView.tsx`), along with a 12-test `@solidjs/testing-library` Vitest suite (`src/views/__tests__/WordbookView.test.tsx`). Both views adhere strictly to the 100% English UI Chrome invariant, Raycast Smoked Glass monochrome tokens (`src/styles/app.css`), zero-scrollbar `ScrollMaskArea` containers, `28px` `GlidingSegmented` capsules inside `:where(.hit-44)` touch targets, and the Wave 1 IPC contract (`src/lib/ipc.ts`, `src/lib/types.ts`).

## 2. Changes Breakdown

- **`src/views/WordbookView.tsx`** (new)
  - Header featuring `BrandMark`, `"Wordbook"` title, saved-word count pill (`data-testid="wb-count-badge"`), `28px` `GlidingSegmented` (`All` | `Today`), and auto-focused `#wb-search-input` (`"Search saved words..."`).
  - `120ms` debounced `queryWordbook(query, filter)` with request-sequence stale-response cancellation and explicit 300-row render cap (`MAX_RENDERED_WORDS = 300`).
  - `ScrollMaskArea` (`max-h-[304px]`) displaying chronological sections (`Today`, `Yesterday`, `Earlier`) with term, phonetic, POS badge (`raycast-lang-pill`), date label when distinct from the bucket header, always-visible meaning (zero expand/collapse toggles, zero app process names), guarded Web Speech API pronunciation button, and subtle `deleteWord(entry.id)` action with automatic refresh.
  - Full `ArrowDown` / `ArrowUp` keyboard selection from both `#wb-search-input` and `#wb-rows-container`, calling `scrollIntoView?.({ block: "nearest" })` safely.
  - Calm `"No matching words"` empty-search recovery card with one-click `"Show All Words"` reset button when a query or `"today"` filter is active.
  - Footer bar with `raycast-circle-btn` back affordance and `raycast-bottom-capsule` `"Back to Translate [Esc]"`, plus global `Escape` key handling invoking `onBack()`.

- **`src/views/SettingsView.tsx`** (new)
  - Raycast Monochrome settings panel organized inside `ScrollMaskArea` (`max-h-[380px]`) across six sections:
    1. **General**: `Open at Login` toggle (`"Launch Glossa automatically when Windows starts"`).
    2. **Global Shortcuts**: display and edit `Translate Selection` (`Alt+Q`), `Open Wordbook` (`Alt+W`), and `Snap OCR` (`Alt+Shift+Q`) paired with `.raycast-keycap` affordances.
    3. **Edge Dock**: `Enable Edge Dock` switch, `28px` `GlidingSegmented` (`Dock Left` | `Dock Right`), and `Idle Edge Peek` toggle (`6px` tuck). Every Edge Dock change invokes `setEdgeDockState(nextDock)` immediately for live handle feedback and persists via `saveConfig(nextConfig)`.
    4. **Selection Pill**: `Enable Selection Capsule` toggle.
    5. **Appearance**: `Theme` `GlidingSegmented` (`Smoked Glass Dark` | `Daylight Glass Light`) updating `document.documentElement.dataset.theme`, calling `onConfigChange`, and persisting via `saveConfig`.
    6. **Translation Engine**: `Optional AI Provider` selector (`Google GTX Default`, `OpenAI-Compatible`, `Google Gemini`, `Local Ollama`), conditional `Endpoint URL` and `Model` inputs when non-GTX, and strictly masked `<input type="password">` for `API Key`.
  - Supports both controlled (`config` + `onConfigChange`) and standalone (`getConfig()` on mount) usage, plus `Back to Translate [Esc]` footer capsule and global `Escape` listener.

- **`src/views/__tests__/WordbookView.test.tsx`** (new)
  - 12 Vitest tests verifying `#wb-search-input` auto-focus, chronological grouping and always-visible meanings, `120ms` debounced search, `[ All | Today ]` filter toggle, `"No matching words"` + `"Show All Words"` reset, `ArrowDown`/`ArrowUp` navigation + `scrollIntoView`, `deleteWord` removal + refresh, guarded TTS speaker behavior (missing and mocked `speechSynthesis`), `Escape` + footer `onBack()`, live `setEdgeDockState` + `saveConfig` persistence, theme/login toggles, and strictly masked password API key handling with zero console secret leakage.

## 3. Architectural Rationale ("The Why")

- **Pure Indexed Memo for Chronological Grouping**: Grouping and assigning flat keyboard-navigation indices inside a single `createMemo` (`groupedSections`) avoids mutable counters inside SolidJS JSX loops, preserving fine-grained reactivity and deterministic `ArrowUp`/`ArrowDown` indexing across `Today`, `Yesterday`, and `Earlier` sections.
- **Request Sequencing & Debounce Cancellation**: Search typing uses a `120ms` debounce to prevent redundant SQLite IPC round-trips, while discrete actions (mount, filter switching, reset, post-delete refresh) cancel pending timers and execute immediately. An incrementing `activeRequestSeq` ensures slower out-of-order IPC responses never overwrite newer results.
- **Live Edge Dock Feedback + Config Persistence**: Edge Dock interactions invoke `setEdgeDockState` immediately before persisting the full `AppConfig` via `saveConfig`, preserving any dock IPC error without letting a subsequent `saveConfig` success mask it.
- **Controlled/Uncontrolled Settings Compatibility**: `SettingsView` accepts optional `config` and `onConfigChange` props so Wave 4 `App.tsx` integration can pass shared reactive state directly, while standalone renders hydrate cleanly from `getConfig()` with a guard against overwriting early user edits.

## 4. Testing & Verification Evidence

All verification commands ran inside `C:\Users\rivol\orca\workspaces\Translate\tkt-742-07-ui-wordbook-settings`:

```text
> glossa@0.1.0 typecheck
> tsc --noEmit

> glossa@0.1.0 test
> vitest run

 RUN  v3.2.7 C:/Users/rivol/orca/workspaces/Translate/tkt-742-07-ui-wordbook-settings

 ✓ src/lib/__tests__/ipc.test.ts (6 tests) 14ms
 ✓ src/components/__tests__/primitives.test.tsx (3 tests) 157ms
 ✓ src/views/__tests__/WordbookView.test.tsx (12 tests) 708ms

 Test Files  3 passed (3)
      Tests  21 passed (21)
   Start at  20:14:09
   Duration  4.24s (transform 1.21s, setup 0ms, collect 2.69s, tests 880ms, environment 4.62s, prepare 794ms)

> glossa@0.1.0 build
> vite build

vite v6.4.6 building for production...
transforming...
✓ 14 modules transformed.
rendering chunks...
computing gzip size...
dist/index.html                  0.50 kB | gzip: 0.32 kB
dist/assets/index-CPqGCrya.css  37.11 kB | gzip: 8.06 kB
dist/assets/index-C7av0ZD9.js   18.95 kB | gzip: 7.72 kB
✓ built in 924ms
```

### Worker Gap-Finding Notes
- Confirmed all interactive icon/capsule controls inside `WordbookView` and `SettingsView` use `.hit-44` (`44x44px` hit area via `.hit-44::after`) wrapping `28px` (`rc-segmented`, `rc-header-capsule`, `w-7 h-7`) or `32px` (`raycast-circle-btn`, `raycast-bottom-capsule`) visual chrome, and all switch rows use `.rc-command-row` (`min-height: 44px`).
- Confirmed zero modifications outside the allowed blast radius (`src/views/WordbookView.tsx`, `src/views/SettingsView.tsx`, `src/views/__tests__/WordbookView.test.tsx`, plus ticket docs).

## 5. Security & Breaking Changes Check

- **API Key Protection**: BYOK API keys in `SettingsView.tsx` are strictly rendered in `<input type="password" autocomplete="off" spellcheck={false}>`, never logged to `console.*`, and never echoed in live status announcements. Verified by automated console-spy assertions in `WordbookView.test.tsx`.
- **Privacy Invariants**: Zero foreground application or process names are queried, displayed, or persisted.
- **Type Safety & Hygiene**: Zero `any`, `@ts-ignore`, `@ts-expect-error`, em-dashes (`U+2014`), or decorative emojis across all authored files.
- **Breaking Changes**: None. All new components are additive within `src/views/` and strictly consume Wave 1 shared primitives and IPC contracts.
