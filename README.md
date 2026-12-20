<p align="center">
  <img src="website/favicon.svg" alt="Gliss Logo" width="64" height="64" />
</p>

<h1 align="center">Gliss</h1>

<p align="center">
  <b>Translate anywhere on Windows 11, without breaking your flow.</b><br>
  Instant 34px mini-capsule · Magnetic edge dock · Tech-safe code shield · Offline Snap OCR · Local SQLite wordbook.
</p>

<p align="center">
  <a href="https://github.com/ifnuu01/Gliss-Translator/releases/latest"><img alt="Latest Release" src="https://img.shields.io/github/v/release/ifnuu01/Gliss-Translator?style=for-the-badge&color=252525&labelColor=141414&logo=windows&logoColor=white"></a>
  <a href="https://github.com/ifnuu01/Gliss-Translator/releases/latest"><img alt="Download Installer" src="https://img.shields.io/badge/Download-Installer%202.94%20MiB-white?style=for-the-badge&color=252525&labelColor=141414"></a>
  <a href="https://github.com/ifnuu01/Gliss-Translator/releases/latest"><img alt="Signed Auto-Updates" src="https://img.shields.io/badge/Auto--Updates-Signed-white?style=for-the-badge&color=252525&labelColor=141414"></a>
  <img alt="Windows 11" src="https://img.shields.io/badge/Windows-11%20x64-252525?style=for-the-badge&logo=windows11&logoColor=white&labelColor=141414">
  <a href="LICENSE"><img alt="License MIT" src="https://img.shields.io/badge/license-MIT-252525?style=for-the-badge&labelColor=141414"></a>
</p>

<br>

<p align="center">
  <a href="https://ifnuu01.github.io/Gliss-Translator/">
    <img src="website/assets/og-image.png" alt="Gliss System-Wide Floating Translator for Windows 11" width="100%">
  </a>
</p>

## Features

- **Selection Mini-Capsule (`34px`)**: Highlight text in any browser, editor, PDF viewer, or terminal to summon a non-activating floating capsule right below your cursor.
- **Magnetic Edge Dock (`44x44`)**: Always-on-top tab snapped to your screen edge that tucks to a 6px peek when idle. Drag anywhere or summon instantly with `Alt+Q`.
- **Tech-Safe Code Shield**: Preserves inline \`code\`, `camelCase` and `snake_case` identifiers, CLI flags (`--flag`), file paths, URLs, and up to 200 custom glossary rules.
- **Rich Lexicon & Inline Inspect**: Short lookups surface part-of-speech, clickable synonyms, romanization, and definitions. Double-click or `Alt+Click` any translated word to inspect it inline.
- **Offline Snap OCR (`Alt+Shift+Q`)**: Drag across locked PDFs, images, error dialogs, or video subtitles using Windows 11's offline `Windows.Media.Ocr`.
- **Local SQLite Wordbook & Quizzes (`Alt+W`)**: Press `Ctrl+S` to save terms and sentences permanently to local SQLite (`%APPDATA%\Gliss\wordbook.db`). Practice with randomized 3-choice word quizzes (`Alt+R`) and export anytime.
- **8 Provider Presets & Live Model Picker**: 1-click setup for DeepL (auto-routes `:fx` Free and Pro keys), Groq, Google Gemini, DeepSeek, OpenRouter, OpenAI, Local Ollama, and free Google GTX. Fetches active models live from each provider API with inline search, Refresh, Test Connection, engine badge, and smart GTX auto-fallback.
- **Signed In-App Auto-Updater**: Check, download, verify signature, and install updates right from Settings or System Tray.

## Quick Shortcuts

| Key | Action |
|---|---|
| `Alt+Q` | Summon floating translator or translate highlighted text |
| `Alt+W` | Open Wordbook vocabulary library |
| `Alt+Shift+Q` | Launch offline Snap OCR region capture |
| `Alt+S` | Swap source and target languages |
| `Enter` | Copy translation directly to clipboard |
| `Ctrl+S` | Save current term / translation to Wordbook |
| `Alt+R` | Start randomized 3-choice Word Quiz inside Wordbook |
| `Double-Click` | Inspect single translated word for synonyms and definitions |
| `Esc` | Dismiss popover, quiz, or hide the floating window |

## Download

Get the latest release for **Windows 11 (64-bit)** from [GitHub Releases](https://github.com/ifnuu01/Gliss-Translator/releases/latest):

| Package | Size | Description |
|---|---|---|
| [**Gliss_0.1.3_x64-setup.exe**](https://github.com/ifnuu01/Gliss-Translator/releases/latest/download/Gliss_0.1.3_x64-setup.exe) | **2.94 MiB** (3.08 MB) | **Recommended.** Official Windows installer with Start Menu shortcut, optional auto-start, clean uninstaller, and built-in signed auto-updates. |

## Privacy & Guarantees

- **Zero Low-Level Global Hooks**: No `WH_MOUSE_LL` or `WH_KEYBOARD_LL`. Selection detection strictly uses out-of-context `SetWinEventHook` and Win32 `RegisterHotKey`.
- **Zero App Tracking**: Gliss never monitors, logs, or queries the active foreground application name or process.
- **Copy-Only Action Model**: Gliss never injects synthetic `Ctrl+V` keystrokes into external windows. Translations are cleanly copied with `Enter`.
- **Low Idle Memory**: Automatic suspension via `ICoreWebView2_3::TrySuspend` after 3 minutes of idle time.
- **Offline First Persistence**: Wordbook data lives in embedded SQLite (`rusqlite` bundled with WAL mode) on your local disk at `%APPDATA%\Gliss\wordbook.db`.
- **Per-Provider Windows Credential Manager**: Each provider's API key is stored in its own isolated Windows Credential Manager entry, never written as plaintext to `config.json`.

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

## License

Gliss is open-source software licensed under the [MIT License](LICENSE).
