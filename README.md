<div align="center">
  <img src="./website/favicon.svg" alt="Gliss Logo" width="64" height="64" />
  <h1>Gliss</h1>
  <p><strong>System-wide floating translator, selection mini-capsule, magnetic edge dock, offline Snap OCR, and local SQLite wordbook for Windows 11.</strong></p>
  <p>
    Windows 11 &middot; Tauri v2 + SolidJS + Rust &middot; Embedded SQLite &middot; MIT License &middot; <a href="./website/index.html">Landing Page</a>
  </p>
</div>

---

Gliss is a lightweight Windows 11 desktop translator and vocabulary workbench supporting **18 languages** with auto-detect. Highlight text in any editor, browser, PDF viewer, or terminal, press `Alt+Q` or click the floating Selection Mini-Capsule, copy a tech-safe translation with `Enter`, and retain new vocabulary with a local SQLite Wordbook and randomized 3-choice word quizzes.

## Core Features

- **18-Language Split-Card with Smart Auto-Detect**: Searchable language picker (`Auto Detect` + 18 target languages), automatic secondary-target flip when source matches target, `Casual` and `Formal` English tone switch, language-aware BCP-47 speech playback, and copy-only `Enter` flow.
- **Tech-Safe Code Shield & Custom Glossary**: Preserves inline backticks, `camelCase` and `snake_case` identifiers, CLI flags, file paths, URLs, plus up to `200` user-defined Custom Glossary rules (never-translate or preferred replacement) configured in Settings.
- **Inline Synonyms, Lexicon & Word Inspect**: Short lookups (`<= 4` words) display part of speech, romanization, clickable copyable synonyms, concise definitions, and plain-text example sentences directly inside the right translation pane. `Double-Click` or `Alt+Click` any word in the translated output to inspect its meaning and save it inline without disturbing the main text.
- **Selection Mini-Capsule (`34px`)**: Non-activating Win32 Direct2D overlay (`WS_EX_NOACTIVATE`) anchored `10px` below highlighted text using out-of-context `SetWinEventHook` and `UIAutomation`, with multi-format clipboard preservation (`ExcludeClipboardContentFromMonitorProcessing`).
- **Magnetic Edge Dock (`44x44`)**: Always-on-top native Direct2D tab docked to the left or right monitor work area (`rcWork`), turning into a floating pill during drag and tucking to a `6px` idle edge peek.
- **Offline Snap OCR (`Alt+Shift+Q`)**: Drag to capture text from screenshots, images, dialog boxes, and non-selectable PDFs using Windows' built-in offline `Windows.Media.Ocr` engine with selectable installed OCR language packs.
- **Lifelong Wordbook, Word Quiz & Export/Import (`Alt+W`)**: Persistent SQLite database (`rusqlite` bundled, WAL mode) at `%APPDATA%\Gliss\wordbook.db` featuring type & language filters (`All | Words | Sentences`, `All Langs`), inline personal notes & tags (`E`), local study streak pulse, `Alt+R` Randomized Word Quiz (`5 | 10 | 15 | All` words-only pool, speaker shortcut `S`, `1/2/3` meaning choices), and unified `Export` / `Import` (`.json` and `.tsv`).

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt+Q` | Translate selected text or toggle the Gliss window (customizable) |
| `Alt+W` | Open Wordbook view directly (customizable) |
| `Alt+Shift+Q` | Start Snap OCR region capture (customizable) |
| `Alt+S` | Swap source and target languages |
| `Alt+R` | Toggle Randomized Word Quiz inside Wordbook |
| `E` | Edit personal note & tags on the selected Wordbook entry |
| `Double-Click` / `Alt+Click` | Inspect any single word inside translated output |
| `Ctrl+S` | Save current entry (or highlighted source phrase) + example to Wordbook |
| `Enter` | Copy translated output to clipboard |
| `Esc` | Dismiss active popover/editor, exit Review Mode, or hide the floating window |

## Translation Engines

- **Default (No API Key Required)**: Google GTX endpoint with automatic retry, in-memory cache, and MyMemory fallback.
- **Optional BYOK & Local Models**: Configure OpenAI-compatible endpoints, Google Gemini, or a local Ollama instance directly in Settings (`%APPDATA%\Gliss\config.json`).

## Privacy & System Guarantees

- **Zero Low-Level Global Hooks**: `WH_MOUSE_LL` and `WH_KEYBOARD_LL` are never used. Selection detection and global hotkeys rely strictly on out-of-context `SetWinEventHook` and Win32 `RegisterHotKey`.
- **Zero App or Process Tracking**: Gliss never queries or logs the foreground application name or window process.
- **Copy-Only Action Model**: Pressing `Enter` copies the translation to your clipboard. Gliss never injects synthetic `Ctrl+V` keystrokes into external windows.
- **Low Idle Footprint**: Uses a single Tauri `WebView2` instance suspended automatically via `ICoreWebView2_3::TrySuspend` after 3 minutes of inactivity.

## Editions & Architecture

All platform, database, and translation logic lives in a shared Rust crate so desktop frontends remain thin:

- **`crates/gliss-core`**: Shared Rust library (`181` unit and integration tests) covering the translation pipeline with multi-mirror Google GTX failover, Tech-Safe Shield, Custom Glossary, SQLite Wordbook store, Win32 `SetWinEventHook` / `UIAutomation` extractor, Direct2D Magnetic Edge Dock, Selection Mini-Capsule, and `Windows.Media.Ocr`.
- **`src/` + `src-tauri/` (Primary Edition)**: Tauri v2 + SolidJS + Tailwind CSS v4 (`Gliss_0.1.0_x64-setup.exe` NSIS installer at `2.75 MiB`, portable `gliss.exe` at `7.65 MiB`).
- **`src-native/` (Experimental, On Hold)**: Standalone `iced 0.13` (`tiny-skia`) zero-WebView2 experiment (`31` tests). Currently on hold due to desktop mouse-wheel stepping ergonomics in `iced`; the Tauri + WebView2 build is the supported daily driver.

## Download & Build From Source

### Prebuilt Windows 11 Releases

Download the latest installer (`Gliss_0.1.0_x64-setup.exe`) or portable binary (`gliss.exe`) from [GitHub Releases](https://github.com/ifnuu01/Gliss-Translator/releases).

### Prerequisites

- Windows 11 (x64) with Evergreen Microsoft Edge WebView2 Runtime
- Node.js `20+` and `npm`
- Rust stable toolchain (`rustc` + `cargo`)

### Development & Release Commands

```powershell
# Clone repository
git clone https://github.com/ifnuu01/Gliss-Translator.git
cd Gliss-Translator

# Install frontend dependencies
npm install

# Run Gliss in development mode
npm run tauri dev

# Build production portable binary + NSIS installer
npm run tauri build
```

Built artifacts are emitted to:
- `src-tauri/target/release/gliss.exe`
- `src-tauri/target/release/bundle/nsis/Gliss_0.1.0_x64-setup.exe`

### Preview the Landing Page Locally

The open-source project website lives in [`website/`](./website) with zero external build dependencies:

```powershell
npx serve website
# or
python -m http.server 4173 --directory website
```

### Verification & Test Suite

```powershell
# Frontend typecheck, unit tests (66 tests), and production Vite build
npm run typecheck
npm run test
npm run build

# Rust core, Tauri shell, and Clippy lint gate
cargo test --manifest-path crates/gliss-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-native/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## Project Layout

```text
.
├── crates/gliss-core/   # Shared Rust translation pipeline, Tech Shield, SQLite, Win32 & OCR
├── src/                  # SolidJS + Tailwind v4 frontend views & IPC bridge
├── src-tauri/            # Tauri v2 desktop host, tray icon & release bundler
├── src-native/           # Experimental standalone iced (tiny-skia) edition (on hold)
├── website/              # Standalone static landing page (zero external dependencies)
├── LICENSE               # MIT License
└── README.md
```

## License

Licensed under the [MIT License](./LICENSE).
