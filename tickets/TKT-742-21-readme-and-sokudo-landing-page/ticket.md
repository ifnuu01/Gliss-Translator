# Ticket: `TKT-742-21` - Open-Source `README.md`, `LICENSE`, and Sokudo-Inspired Landing Page

## Goal
Produce a thorough, honest, open-source GitHub `README.md`, standard MIT `LICENSE`, and a standalone landing page in `website/` modeled after `https://sokudo.dev/`'s dark monochrome liquid-glass visual craft, tailored 100% to **Glossa** (Windows 11 floating translator, selection mini-capsule, magnetic edge dock, offline Snap OCR, and local SQLite wordbook) with **zero pricing**, **zero fake metrics**, and **zero em-dashes**.

## Seams & Blast Radius
Only modify or create the following files:
- `README.md` (repo root)
- `LICENSE` (repo root, MIT)
- `website/index.html`
- `website/styles.css`
- `website/app.js`
- `website/favicon.svg`
- `tickets/TKT-742-21-readme-and-sokudo-landing-page/penjelasan.md`
- `tickets/TKT-742-21-readme-and-sokudo-landing-page/screenshots/*`
- `tickets/review/REVIEW_TKT-742-21.md`

Do NOT touch application code in `src/`, `src-tauri/`, `crates/`, `src-native/`, or `package.json`.

## Acceptance Criteria
1. **Proper `README.md` & `LICENSE`**:
   - Centered `design-refs/glossa-logo.svg` brand mark, clear overview, features (Unified Split-Card, Selection Mini-Capsule, Magnetic Edge Dock, Offline Snap OCR, Lifelong SQLite Wordbook), shortcuts table, translation engines, privacy/system guarantees, dual editions overview (`src/` + `src-tauri/` primary, `src-native/` experimental on hold), download + build-from-source + test commands, project tree, and MIT `LICENSE`.
2. **Sokudo-Inspired Open-Source Landing Page (`website/`)**:
   - Pure obsidian `#000000` background, subtle monochrome glass hairline borders, floating liquid-glass corner-shined pill navbar, `Figtree` + system/monospace typography.
   - 7 sections following Sokudo's structural rhythm without any pricing section:
     1. Hero with interactive Glossa Split Card simulator, Selection Mini-Capsule, and toggleable Magnetic Edge Dock.
     2. Edge-faded engines/surfaces marquee with hover pause, WCAG 2.2.2 Pause/Resume button, and `prefers-reduced-motion` grid fallback.
     3. Asymmetric 6-card dark Feature Bento Grid with inline bespoke SVG diagrams.
     4. Personal Wordbook interactive split showcase wired live to Hero `Save [Ctrl+S]` actions + search/filter/delete/empty states.
     5. Privacy & Lightweight Architecture split showcase with verified repository facts only (`2.64 MiB` NSIS installer, `7.35 MiB` portable exe, `246` tests, `0` global hooks, `0` telemetry).
     6. 4-Step Workflow cards with oversized gradient numerals (`1`..`4`).
     7. Open Source & Download section with horizon glow, GitHub Releases download links, copyable build-from-source snippet, and native `<details name="glossa-faq">` accordion, followed by a Sokudo-style footer with oversized faded `Glossa` wordmark.
3. **Quality, Accessibility & Verification Gates**:
   - Zero em-dashes (`U+2014`), zero decorative emojis, zero pricing references, zero AI-slop buzzwords.
   - All color pairings verified to pass WCAG 2.x AA (`>= 4.5:1` normal text, `>= 3.0:1` large text & UI boundaries).
   - Responsive across `375px`, `768px`, `1024px`, `1440px` with zero horizontal overflow, visible `:focus-visible` outlines, and compositor-safe `prefers-reduced-motion` reveals.
   - Existing Glossa app (`npm run typecheck`, `npm run test`, `npm run build`) remains 100% green with zero regressions.
