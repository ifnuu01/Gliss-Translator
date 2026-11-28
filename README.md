<div align="center">
  <img src="./design-refs/glossa-logo.svg" alt="Glossa Logo" width="64" height="64" />
  <h1>Glossa</h1>
  <p><strong>System-wide floating translator, selection mini-capsule, magnetic edge dock, offline Snap OCR, and local SQLite wordbook for Windows 11.</strong></p>
  <p>
    Windows 11 &middot; Tauri v2 + SolidJS + Rust &middot; Embedded SQLite &middot; MIT License &middot; <a href="./website/index.html">Landing Page</a>
  </p>
</div>

---

Glossa is a free, open-source Windows 11 desktop utility built for fast bilingual reading and technical writing (`EN <-> ID`). Highlight text in any editor, browser, PDF viewer, or terminal, press `Alt+Q` or click the floating Selection Mini-Capsule, inspect a clean tech-safe translation without leaving your window, copy with `Enter`, and save vocabulary into a permanent local SQLite wordbook.

## Core Features

- **Unified Bidirectional Split-Card (`EN <-> ID`)**: Automatic language detection (`>= 2` words when direction is not manually locked via `Alt+S`), `Casual` and `Formal` tone switch, debounced translation, clear button, and a copy-only `Enter` flow.
- **Tech-Safe Code Shield**: Preserves inline backticks, `camelCase` and `snake_case` identifiers, CLI flags, file paths, and URLs so technical snippets stay intact across translations.
- **Selection Mini-Capsule (`34px`)**: Non-activating Win32 Direct2D overlay (`WS_EX_NOACTIVATE`) anchored `10px` below highlighted text using out-of-context `SetWinEventHook` and `UIAutomation`, with zero-history clipboard fallback (`ExcludeClipboardContentFromMonitorProcessing`).
- **Magnetic Edge Dock (`44x44`)**: Always-on-top native Direct2D tab docked to the left or right monitor work area (`rcWork`), turning into a floating pill during drag and tucking to a `6px` idle edge peek.
- **Offline Snap OCR (`Alt+Shift+Q`)**: Drag to capture text from screenshots, images, dialog boxes, and non-selectable PDFs using Windows' built-in offline `Windows.Media.Ocr` engine.
- **Lifelong Local Wordbook (`Alt+W`)**: Persistent SQLite database (`rusqlite` bundled, WAL mode) at `%APPDATA%\Glossa\wordbook.db` with instant search, `[ All | Today ]` filters, chronological groups (`Today`, `Yesterday`, `Earlier`), infinite scroll, sub-selection saving, bulk delete confirmation, and plain JSON export/import.

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt+Q` | Translate selected text or toggle the Glossa window |
| `Alt+W` | Open Wordbook view directly |
| `Alt+Shift+Q` | Start Snap OCR region capture |
| `Alt+S` | Swap translation direction (`EN <-> ID`) |
| `Ctrl+S` | Save current entry (or highlighted source phrase) to Wordbook |
| `Enter` | Copy translated output to clipboard |
| `Esc` | Cancel OCR capture or hide the floating window |

## Translation Engines

- **Default (No API Key Required)**: Google GTX endpoint with automatic retry, in-memory cache, and MyMemory fallback.
- **Optional BYOK & Local Models**: Configure OpenAI-compatible endpoints, Google Gemini, or a local Ollama instance directly in Settings (`%APPDATA%\Glossa\config.json`).

## Privacy & System Guarantees

- **Zero Low-Level Global Hooks**: `WH_MOUSE_LL` and `WH_KEYBOARD_LL` are never used. Selection detection and global hotkeys rely strictly on out-of-context `SetWinEventHook` and Win32 `RegisterHotKey`.
- **Zero App or Process Tracking**: Glossa never queries or logs the foreground application name or window process.
- **Copy-Only Action Model**: Pressing `Enter` copies the translation to your clipboard. Glossa never injects synthetic `Ctrl+V` keystrokes into external windows.
- **Low Idle Footprint**: Uses a single Tauri `WebView2` instance suspended automatically via `ICoreWebView2_3::TrySuspend` after 3 minutes of inactivity.

## Editions & Architecture

All platform, database, and translation logic lives in a shared Rust crate so desktop frontends remain thin:

- **`crates/glossa-core`**: Shared Rust library (`159` unit and integration tests) covering the translation pipeline, Tech-Safe Shield, SQLite Wordbook store, Win32 `SetWinEventHook` / `UIAutomation` extractor, Direct2D Magnetic Edge Dock, Selection Mini-Capsule, and `Windows.Media.Ocr`.
- **`src/` + `src-tauri/` (Primary Edition)**: Tauri v2 + SolidJS + Tailwind CSS v4 (`Glossa_0.1.0_x64-setup.exe` NSIS installer at `2.64 MiB`, portable `glossa.exe` at `7.35 MiB`).
- **`src-native/` (Experimental, On Hold)**: Standalone `iced 0.13` (`tiny-skia`) zero-WebView2 experiment (`31` tests). Currently on hold due to desktop mouse-wheel stepping ergonomics in `iced`; the Tauri + WebView2 build is the supported daily driver.

## Download & Build From Source

### Prebuilt Windows 11 Releases

Download the latest installer (`Glossa_0.1.0_x64-setup.exe`) or portable binary (`glossa.exe`) from [GitHub Releases](https://github.com/ifnuu01/Glossa-/releases).

### Prerequisites

- Windows 11 (x64) with Evergreen Microsoft Edge WebView2 Runtime
- Node.js `20+` and `npm`
- Rust stable toolchain (`rustc` + `cargo`)

### Development & Release Commands

```powershell
# Clone repository
git clone https://github.com/ifnuu01/Glossa-.git
cd Glossa-

# Install frontend dependencies
npm install

# Run Glossa in development mode
npm run tauri dev

# Build production portable binary + NSIS installer
npm run tauri build
```

Built artifacts are emitted to:
- `src-tauri/target/release/glossa.exe`
- `src-tauri/target/release/bundle/nsis/Glossa_0.1.0_x64-setup.exe`

### Preview the Landing Page Locally

The open-source project website lives in [`website/`](./website) with zero external build dependencies:

```powershell
npx serve website
# or
python -m http.server 4173 --directory website
```

### Verification & Test Suite

```powershell
# Frontend typecheck, unit tests (49 tests), and production Vite build
npm run typecheck
npm run test
npm run build

# Rust core, Tauri shell, and Clippy lint gate
cargo test --manifest-path crates/glossa-core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-native/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## Project Layout

```text
.
├── crates/glossa-core/   # Shared Rust translation pipeline, Tech Shield, SQLite, Win32 & OCR
├── src/                  # SolidJS + Tailwind v4 frontend views & IPC bridge
├── src-tauri/            # Tauri v2 desktop host, tray icon & release bundler
├── src-native/           # Experimental standalone iced (tiny-skia) edition (on hold)
├── website/              # Standalone static landing page (zero external dependencies)
├── design-refs/          # Glossa SVG brand mark, UI prototype & architecture specs
├── LICENSE               # MIT License
└── README.md
```

## License

Licensed under the [MIT License](./LICENSE).
