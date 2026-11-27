---
id: TKT-742-04-win32-extractor-selection-capsule
title: Win32 Zero-History Extractor, UIPI Admin Check & Selection Capsule
status: TODO
priority: P1
assignee: AI Worker (agy)
created_at: 2026-11-27
wave: 2
depends_on: [TKT-742-01-foundation-tauri-solid-tokens]
tags: [rust, win32, uiautomation, clipboard, selection-capsule, direct2d]
---

* **Type**: Backend / Windows Platform
* **Assigned Agent**: `agy`
* **File Targets**: `src-tauri/src/platform/extractor.rs`, `src-tauri/src/platform/selection_hook.rs`, `src-tauri/src/platform/mini_capsule.rs` (plus module declarations in `src-tauri/src/platform/mod.rs` scoped strictly to these modules)
* **Status**: Todo

# TKT-742-04: Win32 Zero-History Extractor, UIPI Admin Check & Selection Capsule

### Execution Plan (Tracer-Bullet Steps)
- [ ] **Step 1:** Implement `extractor.rs`: UIPI elevated-window detector (`is_foreground_elevated`), `IUIAutomationTextPattern` primary reader, and fallback `SendInput(Ctrl+C)` with `Alt` key release, `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, `GetClipboardSequenceNumber()` polling, and original clipboard restoration.
- [ ] **Step 2:** Implement `selection_hook.rs`: out-of-context `SetWinEventHook` (`EVENT_OBJECT_TEXTSELECTIONCHANGED`, `EVENT_SYSTEM_SCROLLINGSTART`), `80ms` debounce, `GetCursorInfo() == IDC_IBEAM` verification, pure-code-noise guard, and strictly ZERO `WH_MOUSE_LL`/`WH_KEYBOARD_LL`.
- [ ] **Step 3:** Implement `mini_capsule.rs`: native Win32 Layered Window (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) drawing `[ G Translate Alt+Q | Save Word ]` matching `34px` Smoked Glass pill geometry, `rcWork` DPI clamping, `"Saved"` `900ms` feedback, and clean auto-dismiss triggers.
- [ ] **Step 4:** Add pure-Rust unit tests (symbol-noise filter, elevation guard state, coordinate clamping, clipboard guard RAII) and pass `cargo test` + `cargo clippy -- -D warnings`.

## 1. Context & Objective ("The Why & What")
- **Problem:** Pengguna ingin memblok teks di mana saja di Windows (IDE, browser, PDF, Slack) dan langsung mendapatkan kapsul ringan `[ G Translate Alt+Q | Save Word ]` tanpa mencuri fokus teks yang sedang diblok, tanpa mengotori `Win + V` Clipboard History, tanpa membaca nama proses aplikasi, serta aman saat mengenai jendela *Administrator* (`UIPI`).
- **End Goal:** Sistem pembacaan teks & Selection Capsule ber-RAM < 300 KB berbasis Win32 Native (`< 1ms` muncul, zero `WH_MOUSE_LL`, zero lag mouse) yang mengirim event `SelectionAction` ke koordinator aplikasi.

## 2. Seams & Blast Radius (Work Boundary)
- **Allowed Target Files (Create / Modify):**
  - `src-tauri/src/platform/extractor.rs`
  - `src-tauri/src/platform/selection_hook.rs`
  - `src-tauri/src/platform/mini_capsule.rs`
  - `src-tauri/src/platform/mod.rs` (only module exports for your own modules; leave space or stub-free separation for `TKT-742-05`)
- **Forbidden Files / Directories:**
  - DO NOT create or edit `edge_dock.rs`, `z_order_keeper.rs`, `window_shell.rs`, `ocr_win.rs`, `translator/*`, `wordbook/*`, or `src/*`.
- **Dependencies:**
  - `windows` crate Win32 bindings already configured in `src-tauri/Cargo.toml`.

## 3. Acceptance Criteria
- [ ] 1. `extractor::extract_selected_text(from_hotkey)` checks `is_foreground_elevated()` via `OpenProcessToken` + `TokenElevation` first; if foreground process is elevated and Glossa is standard user, returns `Err(GlossaError::ElevatedWindowRestricted)`.
- [ ] 2. Extraction attempts `IUIAutomation` (`IUIAutomationTextPattern::GetSelection`) before touching clipboard; when falling back to clipboard: releases `VK_MENU` if pressed, opens clipboard, backs up CF_UNICODETEXT/prior payload via RAII guard, registers `ExcludeClipboardContentFromMonitorProcessing` + `CanIncludeInClipboardHistory = DWORD(0)`, sends `Ctrl+C`, polls `GetClipboardSequenceNumber()` up to `180ms`, reads text, and restores user clipboard cleanly.
- [ ] 3. `selection_hook.rs` uses ONLY out-of-context `SetWinEventHook` (`EVENT_OBJECT_TEXTSELECTIONCHANGED`, `EVENT_SYSTEM_SCROLLINGSTART`), NEVER `WH_MOUSE_LL` or `WH_KEYBOARD_LL`. Enforces `80ms` debounce, `GetCursorInfo() == IDC_IBEAM` check, and skips empty or pure-code-symbol strings.
- [ ] 4. `mini_capsule.rs` renders a native `WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` capsule (`34px` height, `9999px` pill radius, Smoked Glass `#252525 -> #141414` + hairline border, `1px` vertical divider, **Folded Monolith G** + `"Translate"` + `Alt+Q` keycap | bookmark + `"Save Word"`) `6px` below selection/cursor clamped inside `MonitorFromPoint` `rcWork`. Clicking `"Save Word"` flips label to `"Saved"` for `900ms` without opening main pop-up; clicking elsewhere, scrolling (`EVENT_SYSTEM_SCROLLINGSTART`), typing, or `6s` idle dismisses it.
- [ ] 5. No tracking or storage of foreground app names (`VS Code`, `Chrome`, etc.) anywhere in payload structs.

## 4. Edge Cases & Failure Scenarios
1. **Elevated / Run-as-Admin Terminal or Task Manager:** Must never hang waiting `180ms` on blocked `SendInput`; detect elevation early and surface `ElevatedWindowRestricted`.
2. **User Holds `Alt` During `Alt+Q` Hotkey:** Explicitly release `VK_MENU` before `SendInput(Ctrl+C)` so target app does not receive `Ctrl+Alt+C`.
3. **Selection Near Bottom / Right Edge of Screen or Taskbar:** Clamp capsule coordinates strictly inside `MONITORINFO.rcWork`, flipping `6px` ABOVE cursor/selection if insufficient space below.
4. **Clipboard Locked by Another Process:** Retry `OpenClipboard` briefly (`3x` with `10ms` backoff), fail gracefully without crashing or wiping user's existing clipboard.

## 5. Worker Gap-Finding & Improvement Protocol
- Ensure every Win32 `HANDLE`, `HWND`, `HWINEVENTHOOK`, clipboard lock, and GDI/Direct2D resource has an RAII `Drop` wrapper so zero handle leaks occur across thousands of selections per day.
- Document any `SendInput` / `IUIAutomation` nuances discovered in `tickets/TKT-742-04-win32-extractor-selection-capsule/penjelasan.md`.

## 6. Verification Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml platform::
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

## 7. Deliverable Documentation
- Create `tickets/TKT-742-04-win32-extractor-selection-capsule/penjelasan.md` (and mirror to `REVIEW_TKT-742-04.md`).
