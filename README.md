<p align="center">
  <img src="website/favicon.svg" alt="Gliss Logo" width="72" height="72" />
</p>

<h1 align="center">Gliss</h1>

<p align="center">
  <b>Translate anywhere on Windows 11, without breaking your flow.</b><br>
  Instant 34px mini-capsule · Magnetic edge dock · Tech-safe code shield · Offline Snap OCR · Local SQLite wordbook.
</p>

<p align="center">
  <a href="https://github.com/ifnuu01/Gliss-Translator/releases/latest"><img alt="Latest Release" src="https://img.shields.io/github/v/release/ifnuu01/Gliss-Translator?style=for-the-badge&color=252525&labelColor=141414&logo=windows&logoColor=white"></a>
  <a href="https://github.com/ifnuu01/Gliss-Translator/releases/latest"><img alt="Download Installer" src="https://img.shields.io/badge/Download-Installer%202.75%20MB-white?style=for-the-badge&color=252525&labelColor=141414"></a>
  <a href="https://github.com/ifnuu01/Gliss-Translator/releases/latest"><img alt="Download Portable" src="https://img.shields.io/badge/Download-Portable%207.65%20MB-white?style=for-the-badge&color=252525&labelColor=141414"></a>
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11%20x64-252525?style=for-the-badge&logo=windows11&logoColor=white&labelColor=141414">
  <a href="LICENSE"><img alt="License MIT" src="https://img.shields.io/badge/license-MIT-252525?style=for-the-badge&labelColor=141414"></a>
</p>

<br>

<p align="center">
  <img src="website/assets/wf-1-highlight.webp" alt="Gliss in action: text highlighted in code editor with floating selection mini-capsule and clean translation window" width="100%">
</p>
<p align="center"><sub>Highlight anywhere in Windows 11. Press <code>Alt+Q</code> or click the 34px mini-capsule to translate instantly.</sub></p>

<br>

## What it does

| Feature | Description |
|---|---|
| **Selection Mini-Capsule** | Highlight text in any editor, browser, or terminal. A discreet 34px floating capsule appears silently beneath your cursor. |
| **Magnetic Edge Dock** | An always-on-top 44x44 tab docked to your screen edge that tucks to a 6px peek when idle. Drag anywhere or summon instantly with `Alt+Q`. |
| **Tech-Safe Code Shield** | Preserves inline \`code\`, `camelCase` and `snake_case` identifiers, CLI flags (`--flag`), file paths, URLs, and up to 200 custom glossary rules. |
| **Rich Lexicon & Inline Inspect** | Short lookups surface part-of-speech, clickable synonyms, romanization, and definitions. Double-click or `Alt+Click` any translated word to inspect it inline. |
| **Offline Snap OCR** | Press `Alt+Shift+Q` to drag across locked PDFs, images, error dialogs, or video subtitles using Windows 11's offline `Windows.Media.Ocr`. |
| **Local SQLite Wordbook & Quizzes** | Press `Ctrl+S` to save terms and sentences permanently to local SQLite (`%APPDATA%\Gliss\wordbook.db`). Practice with randomized 3-choice word quizzes (`Alt+R`) and export anytime. |

<br>

## Showcase Tour

### 1. Zero-Interruption Selection
<p align="center">
  <img src="website/assets/wf-1-highlight.webp" alt="Selection Mini-Capsule" width="100%">
</p>
<p align="center"><sub>Highlight text across any application. The mini-capsule never steals window focus and preserves multi-format clipboard content.</sub></p>

<br>

### 2. Magnetic Edge Dock
<p align="center">
  <img src="website/assets/wf-2-dock.webp" alt="Magnetic Edge Dock" width="100%">
</p>
<p align="center"><sub>Clings gently to the edge of your monitor work area. Pull out to translate, or let it rest quietly with a 6px idle edge peek.</sub></p>

<br>

### 3. Tech-Safe Code Shield
<p align="center">
  <img src="website/assets/wf-3-techsafe.webp" alt="Tech-Safe Code Shield" width="100%">
</p>
<p align="center"><sub>Translates sentences while safeguarding variable names, CLI arguments, and programming syntax.</sub></p>

<br>

### 4. Lifelong Wordbook & 3-Choice Word Quiz
<p align="center">
  <img src="website/assets/wf-4-wordbook.webp" alt="Local SQLite Wordbook and Word Quiz" width="100%">
</p>
<p align="center"><sub>Store words locally, filter by language or type (Words vs Sentences), and drill your vocabulary with rapid 3-choice quizzes.</sub></p>

<br>

## Quick Shortcuts

| Key | Action |
|---|---|
| `Alt+Q` | Summon floating translator or translate highlighted selection |
| `Alt+W` | Open Wordbook vocabulary library |
| `Alt+Shift+Q` | Launch offline Snap OCR region capture |
| `Alt+S` | Swap source and target languages |
| `Enter` | Copy translation directly to clipboard |
| `Ctrl+S` | Save current term / translation to Wordbook |
| `Alt+R` | Start randomized 3-choice Word Quiz inside Wordbook |
| `Double-Click` | Inspect single translated word for synonyms and definitions |
| `Esc` | Dismiss popover, quiz, or hide the floating window |

<br>

## Download

Get the latest release for **Windows 11 (64-bit)** from [GitHub Releases](https://github.com/ifnuu01/Gliss-Translator/releases/latest):

| Package | Size | Description |
|---|---|---|
| [**Gliss_0.1.0_x64-setup.exe**](https://github.com/ifnuu01/Gliss-Translator/releases/latest/download/Gliss_0.1.0_x64-setup.exe) | **2.75 MB** | **Recommended.** Official Windows installer with Start Menu shortcut, auto-start, and clean uninstaller. |
| [**gliss.exe**](https://github.com/ifnuu01/Gliss-Translator/releases/latest/download/gliss.exe) | **7.65 MB** | **Portable.** Zero-install standalone executable. Double-click and run anywhere. |

<br>

## Privacy & Engineering Invariants

- **Zero Low-Level Global Hooks**: No `WH_MOUSE_LL` or `WH_KEYBOARD_LL`. Selection detection strictly uses out-of-context `SetWinEventHook` and Win32 `RegisterHotKey`.
- **Zero App Tracking**: Gliss never monitors, logs, or queries the active foreground application name or process.
- **Copy-Only Action Model**: Gliss never injects synthetic `Ctrl+V` keystrokes into external windows. Translations are cleanly copied with `Enter`.
- **Low Idle Memory**: Automatic suspension via `ICoreWebView2_3::TrySuspend` after 3 minutes of idle time.
- **Offline First Persistence**: Wordbook data lives in embedded SQLite (`rusqlite` bundled with WAL mode) on your local disk at `%APPDATA%\Gliss\wordbook.db`.

<br>

<details>
<summary><b>Building From Source</b></summary>
<br>

Requires Windows 11 (x64), Node.js 20+, and Rust stable toolchain.

```powershell
# Clone repository
git clone https://github.com/ifnuu01/Gliss-Translator.git
cd Gliss-Translator

# Install dependencies
npm install

# Run in development mode
npm run tauri dev

# Build production binaries
npm run tauri build
```
</details>

<br>

## License

Gliss is open-source software licensed under the [MIT License](LICENSE).
