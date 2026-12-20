# TKT-742-59 — Sync Landing Page & README to Gliss v0.1.3

## 📌 Feature Overview
Synced the GitHub Pages landing page (`website/`) and repository `README.md` to **Gliss v0.1.3**, replacing all stale v0.1.1 download links, file sizes, and removed portable `.exe` references while documenting dynamic live model discovery, 8 provider presets, per-provider Windows Credential Manager isolation, DeepL `:fx`/Pro auto-routing, smart Google GTX auto-fallback, inline Test Connection, the subtle engine badge in the hero app preview, and signed in-app auto-updates. All styling additions strictly preserve the pure-neutral achromatic Raycast Smoked Glass monochrome design system (`R == G == B`).

---

## 🔍 Changes Breakdown

| File | Action | Summary of Changes |
|------|--------|--------------------|
| `website/index.html` | Modified | Updated `<meta name="description">`, `og:description`, and `twitter:description` for v0.1.3; updated `.hero-meta` to `v0.1.3 · 2.94 MiB installer · Signed auto-updates · 18 languages · MIT License`; added `#demo-engine-badge` (`Google GTX`) beside `.raycast-lang-pill` inside `.rc-pane-right`; updated `#engines` subtitle and both identical `<ul class="marquee-group">` lists to 16 v0.1.3 items; updated `Private & Lightweight` bento card copy and 4 `.mini-spec-cell` items (`2.94 MiB`, `Per-Provider`, `Signed`, `Auto Sleep`); added new `bento-row--1-1` with `8 Presets & Live Model Picker` and `Per-Provider Keyring & Auto-Updates` cards; updated `#download` `.download-meta-strip` and removed `Portable .exe 7.65 MiB`. |
| `website/styles.css` | Modified | Adjusted `--marquee-duration` from `34s` to `42s` for the 16-item marquee; added `.rc-pill-center--with-badge` and `.rc-engine-badge` matching the desktop app's subtle monochrome provider badge; added responsive monochrome styles for the two new bento card stages (`mini-provider-*`, `mini-model-*`, `mini-mono-dot`, `mini-vault-*`, `mini-update-strip`, `mini-mono-text`). Zero chromatic colors introduced. |
| `website/app.js` | Modified | Kept `#demo-engine-badge` synchronized in `renderAppPreview()`; updated `#demo-settings-btn` accessibility announcement to describe v0.1.3 features; added a guarded `ResizeObserver` on `.hero-app-bezel` inside `wireHeroScaler()` so dynamic height changes keep mobile scaling exact without overflow or clipping `.hero-stage-glow`. |
| `README.md` | Modified | Replaced installer badge with `Installer 2.94 MiB` and replaced removed portable badge with `Auto-Updates Signed` using matching monochrome `for-the-badge` colors; added `8 Provider Presets & Live Model Picker` and `Signed In-App Auto-Updater` under `## Features`; updated `## Download` table to `Gliss_0.1.3_x64-setup.exe` (`2.94 MiB` / `3.08 MB`) and removed `gliss.exe`; added `Per-Provider Windows Credential Manager` under `## Privacy & Guarantees`. |
| `tickets/TKT-742-59-landing-page-readme-v0-1-3-sync/penjelasan.md` | Created | Ticket completion and verification documentation. |
| `REVIEW_TKT-742-59.md` | Created | Mirror review document for TKT-742-59. |

Diff stat across the 4 updated source/doc files:
```text
 README.md          |  10 ++--
 website/app.js     |  11 +++-
 website/index.html | 123 ++++++++++++++++++++++++++++++++++++-------
 website/styles.css | 152 ++++++++++++++++++++++++++++++++++++++++++++++++++++-
 4 files changed, 270 insertions(+), 26 deletions(-)
```

---

## 💡 Architectural Rationale ("The Why")
1. **Strict Release Parity:** Removing `0.1.1`, `2.75`, `7.65`, and `gliss.exe` ensures users landing on GitHub Pages or the repository README only see valid v0.1.3 installer links (`Gliss_0.1.3_x64-setup.exe`, `2.94 MiB` / `3.08 MB`) and accurate updater/security guarantees.
2. **Achromatic Monochrome Consistency:** All new CSS classes reuse existing pure-neutral tokens (`--capsule-bg`, `--pane-border`, `--divider`, `--row-hover`, `--text-primary`, `--text-secondary`, `--text-muted`, `#f5f5f5`, `rgba(255, 255, 255, ...)`), preserving `R == G == B` with zero chromatic drift.
3. **1:1 App Fidelity in Hero Preview:** Styling `.rc-engine-badge` to match `translate-provider-badge` in `src/views/TranslateView.tsx` keeps the interactive hero replica visually aligned with the real v0.1.3 desktop window while fitting cleanly beside `.raycast-lang-pill`.
4. **Responsive Safety Without Clipping Glows:** Using `flex-wrap: wrap` and `min-width: 0` with `text-overflow: ellipsis` prevents narrow-viewport overflow in the new bento cards, and observing `.hero-app-bezel` via `ResizeObserver` keeps mobile scaling accurate without setting `overflow: hidden` on `.hero-stage` (which would clip the studio glow dome).

---

## 🧪 Testing & Verification Evidence

### 1. JavaScript Syntax Check (`node --check website/app.js`)
```text
NODE_CHECK_EXIT=0
```

### 2. Stale Reference Check (`website/` & `README.md`)
Command:
```powershell
Get-ChildItem -Path website, README.md -Recurse -File | Select-String -Pattern "0\.1\.1|2\.75|7\.65|gliss\.exe"
```
Output:
```text
STALE_COUNT=0
```

### 3. Local Asset Existence, Marquee Group Equality & CSS Monochrome Audit
```text
ASSET_REFS=./favicon.svg, ./assets/wf-1-highlight.webp, ./assets/wf-2-dock.webp, ./assets/wf-3-techsafe.webp, ./assets/wf-4-wordbook.webp
MISSING_ASSETS_COUNT=0
MARQUEE_GROUP_COUNT=2
MARQUEE_ITEM_COUNTS=16,16
MARQUEE_EQUAL=true
CSS_COLOR_VIOLATIONS=0
NODE_AUDIT_EXIT=0
```

### 4. Git Diff & File Boundary Check
```text
 M README.md
 M website/app.js
 M website/index.html
 M website/styles.css
```
No files under `src/**`, `crates/**`, `src-tauri/**`, `src-native/**`, `Cargo.toml`, `Cargo.lock`, `package.json`, or workflow files were modified.

---

## 🛡️ Security & Breaking Changes Check
- **Strict File Boundary:** Only the 6 allowed files (`website/index.html`, `website/styles.css`, `website/app.js`, `README.md`, `tickets/TKT-742-59-landing-page-readme-v0-1-3-sync/penjelasan.md`, and `REVIEW_TKT-742-59.md`) are touched.
- **No Secrets or External Dependencies:** Zero new packages, scripts, or third-party endpoints added. All release links point to `https://github.com/ifnuu01/Gliss-Translator/releases/latest/...`.
- **Breaking Changes:** None. Static marketing page and README documentation update only.
