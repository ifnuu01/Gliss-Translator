# TKT-742-51: Async Tauri Commands, Shell Refactor, Shutdown Bug Fix & hasApiKey UI

## 📌 Feature Overview
- Refactored the monolithic `src-tauri/src/main.rs` (1,716 lines) and `src-tauri/src/ipc.rs` (239 lines) into the clean `rust-craft` Tauri v2 architecture (`main.rs`, `lib.rs`, `commands/`, `shell/`, `platform/`), keeping every file focused and modular (~6–505 lines).
- Converted all blocking Tauri IPC commands (`save_word`, `query_wordbook`, `list_wordbook_languages`, `update_word_notes`, `get_study_pulse`, `export_wordbook_tsv`, `export_wordbook_json`, `import_wordbook_json`, `delete_word`, `bulk_delete_words`, `get_due_review_cards`, `submit_word_review`, `set_edge_dock_state`, `save_config`, `patch_translate_preferences`, `copy_clean_text`, `set_api_key`, `clear_api_key`, plus `trigger_snap_ocr` and `list_ocr_languages`) into `pub async fn` backed by `tauri::async_runtime::spawn_blocking`.
- Wrapped every blocking Win32 text-extraction and `rusqlite` call in `save_selection_silently` inside `spawn_blocking`, mapping join errors to `tracing::error!` logs without unwrapping.
- Fixed the real `MiniCapsuleHandle` shutdown bug where `Arc::try_unwrap(capsule)` always failed because `gliss-selection-router` held a strong clone: `ShellRuntime` now owns the sole strong `Arc<MiniCapsuleHandle>`, `gliss-selection-router` holds a `Weak<MiniCapsuleHandle>`, and `ShellRuntime::shutdown()` explicitly dismisses and drops the capsule.
- Replaced per-hide OS thread spawning + `thread::sleep(130ms)` in `begin_smooth_hide` with `tauri::async_runtime::spawn` + `tokio::time::sleep` while retaining the `hide_seq: Arc<AtomicU64>` cancellation guard against rapid show/hide races.
- Migrated `src-tauri/src/lib.rs` to `AppState::try_from_env()` and added `#[allow(clippy::expect_used, reason = "the app cannot run without the Tauri runtime")]` on the `.build(...).expect(...)` entry point.
- Eliminated both `clippy::expect_used` warnings in `src-tauri/build.rs` by returning `Result<(), Box<dyn std::error::Error>>` and using `?` / `.ok_or(...)`.
- Preserved all `TKT-742-50` functionality intact: `tauri-plugin-single-instance` (registered first), `tauri-plugin-updater`, `tauri-plugin-process`, system tray `"Check for Updates..."`, and `gliss://check-updates`.
- Wired frontend `hasApiKey` support across `src/lib/types.ts`, `src/lib/ipc.ts` (`setApiKey`, `clearApiKey`, redacted MockBridge `saveConfig`), and `src/views/SettingsView.tsx` (status badge `"Saved in Windows Credential Manager"`, dedicated **Save Key** / **Replace Key** and **Clear Key** actions, password input draft cleared on save, saving other fields never clears stored API keys).

## 🔍 Changes Breakdown

### Rust (`src-tauri/`)
| File | Lines | Summary |
|---|---:|---|
| `src-tauri/Cargo.toml` | — | Added `[lib] name = "gliss_lib"` target and enabled Tokio `"time"` feature (no new crates added). |
| `src-tauri/build.rs` | — | Changed `main()` to return `Result<(), Box<dyn std::error::Error>>` and replaced both `.expect(...)` calls (lines 16, 19) with `.ok_or("OUT_DIR not set")?` and `?`. |
| `src-tauri/src/main.rs` | 6 | Slimmed to delegate directly to `gliss_lib::run()`. |
| `src-tauri/src/lib.rs` | 225 | Tauri builder, `single-instance`/`updater`/`process` plugins, `AppState::try_from_env()`, `invoke_handler` (28 commands), `RunEvent::Exit` shutdown, `init_tracing()`, and tracing unit test. |
| `src-tauri/src/commands/mod.rs` | 58 | Shared `run_blocking` helper mapping join failures to `ErrorCode::Internal` + unit test for `Ok`, `Err`, and panicking join error. |
| `src-tauri/src/commands/translate.rs` | 59 | `translate_text`, `inspect_word`, `cancel_translation`, async `copy_clean_text`, `trigger_snap_ocr`, `list_ocr_languages`. |
| `src-tauri/src/commands/wordbook.rs` | 157 | All 12 wordbook & SRS commands converted to `pub async fn` + `run_blocking`. |
| `src-tauri/src/commands/window.rs` | 40 | `get_edge_dock_state`, async `set_edge_dock_state` + `run_blocking`, `set_window_pinned`, `set_window_compact_mode`, `minimize_to_edge_dock`. |
| `src-tauri/src/commands/config.rs` | 198 | `get_config`, async `save_config`, `patch_translate_preferences`, `set_api_key`, `clear_api_key` (all returning redacted `public_view()`), plus `set_api_key_in_state` helper and 2 unit tests. |
| `src-tauri/src/shell/mod.rs` | 49 | Shared shell constants, IPC event names, payload structs, and `PlatformCommand`. |
| `src-tauri/src/shell/runtime.rs` | 505 | `ShellRuntime` state, async `begin_smooth_hide`, `Arc<MiniCapsuleHandle>` ownership, explicit `shutdown()`, idle WebView2 suspend watcher, and view-routing helpers. |
| `src-tauri/src/shell/bridge.rs` | 260 | `PlatformBridge` impl for `ShellRuntime`, `bump_hide_seq`, `should_commit_delayed_hide`, `compute_compact_window_height`, and 6 migrated unit tests. |
| `src-tauri/src/shell/hotkeys.rs` | 398 | `OwnedHotKey`, shortcut registration/re-registration, Win32 platform message loop (`EdgeDock`, `ZOrderKeeper`, `WM_HOTKEY`), hotkey action triggers, and migrated hotkey unit test. |
| `src-tauri/src/shell/tray.rs` | 143 | System tray menu builder and click/menu event handler preserving `"Check for Updates..."`. |
| `src-tauri/src/shell/selection_pipeline.rs` | 351 | `Weak<MiniCapsuleHandle>` router ownership, async `save_selection_silently` with every DB/Win32 call inside `spawn_blocking`, and `Weak`/`Arc` drop unit test. |
| `src-tauri/src/ipc.rs` | deleted | Replaced by `src-tauri/src/commands/*`. |
| `src-tauri/src/platform/window_shell_tauri.rs` | 365 | Unchanged (reviewed for gap-finding below). |
| `src-tauri/src/platform/mod.rs` | 15 | Unchanged. |

### Frontend (`src/`)
- `src/lib/types.ts`: Added `hasApiKey?: boolean` to `AiProviderConfig` and initialized `hasApiKey: false` in `createDefaultConfig()`.
- `src/lib/ipc.ts`: Added `setApiKey(apiKey)` and `clearApiKey()` with MockBridge parity and updated MockBridge `saveConfig` so empty `apiKey` preserves `hasApiKey` and non-empty `apiKey` clears plaintext while setting `hasApiKey: true`.
- `src/views/SettingsView.tsx`: Bound password input to `apiKeyDraft` (never `config().aiProvider.apiKey`), added `"Saved in Windows Credential Manager"` badge (`data-testid="settings-api-key-status"`), **Save Key** / **Replace Key** and **Clear Key** buttons, Enter-to-save support, and forced `apiKey: ""` on `persistConfig` so editing endpoint/model/shortcuts never overwrites or clears stored keys.
- `src/lib/__tests__/ipc.test.ts`: Added MockBridge and Tauri invoke tests for `setApiKey`, `clearApiKey`, and redacted `hasApiKey` preservation.
- `src/views/__tests__/SettingsView.test.tsx` (new): Added 3 tests covering badge rendering, save/replace/clear flows, input draft clearing, and preserving `hasApiKey` when updating model/endpoint.
- `src/views/__tests__/WordbookView.test.tsx`: Updated `"masks BYOK API key strictly with type='password' and never logs raw secrets"` to test the new `setApiKey` flow and assert `saveConfig` never carries plaintext `apiKey`.

## 💡 Architectural Rationale ("The Why")
1. **`AppHandle` instead of `State<'_, AppState>` in `spawn_blocking` commands:** Tauri's `State<'_, T>` borrows from the request lifetime and is not `'static`, so it cannot be moved into `spawn_blocking`. Passing `AppHandle` (cheap `Arc` clone) and calling `app.state::<AppState>()` inside the blocking closure keeps all commands `async` without duplicating `Arc` around managed state.
2. **`Arc<MiniCapsuleHandle>` + `Weak<MiniCapsuleHandle>` instead of `Arc::try_unwrap`:** Previously `capsule_for_sel` held a strong `Arc` clone on `gliss-selection-router`, so `Arc::try_unwrap(capsule)` always failed and `ShellRuntime.mini_capsule` stayed `None`. Downgrading the router's reference to `Weak` keeps `ShellRuntime` as the sole strong owner without modifying `crates/gliss-core` (forbidden in this ticket), so `ShellRuntime::shutdown()` immediately dismisses, drops, and joins the capsule thread.
3. **Async `begin_smooth_hide` with `hide_seq` guard:** Using `tauri::async_runtime::spawn` + `tokio::time::sleep(130ms)` avoids spawning a short-lived OS thread on every blur/hide. Checking `should_commit_delayed_hide(&hide_seq, seq)` both right after `sleep().await` and again inside `run_on_main_thread` prevents a stale hide from closing a window that was reopened mid-fade.
4. **Separate `set_api_key` / `clear_api_key` commands and `apiKeyDraft`:** Separating secret mutations from `save_config` ensures routine edits (endpoint, model, theme, shortcuts) always send `apiKey: ""` and never accidentally erase or leak credentials stored in Windows Credential Manager.

## 🧪 Testing & Verification Evidence
- `cargo fmt --all -- --check`: exited `0`.
- `npm run typecheck`: exited `0` (0 errors).
- `npm test`: exited `0` (`Test Files 9 passed (9)`, `Tests 79 passed (79)` — including new `SettingsView.test.tsx` (3 tests), updated `ipc.test.ts` (8 tests), all 9 `Updater.test.tsx` tests, and all 9 `App.integration.test.tsx` tests).
- `npm run build`: exited `0` (`dist/` built cleanly in 2.83s).
- `cargo clippy -p gliss --all-targets -- -D warnings`: exited `0` (0 warnings, 0 errors, including `build.rs` and `lib.rs`).
- `cargo test -p gliss`: exited `0` (`13 passed; 0 failed` in `gliss_lib`, including all 9 migrated tests plus 4 new tests: `commands::tests::run_blocking_propagates_ok_err_and_join_panic`, `commands::config::tests::set_api_key_rejects_empty_and_whitespace`, `commands::config::tests::set_replace_preserve_and_clear_api_key_redacts_output`, `shell::selection_pipeline::tests::weak_router_handle_allows_immediate_drop_on_shutdown`).
- Blast radius check (`git diff --name-only` / `git status --short`): zero modifications to `crates/gliss-core/*`, `src-native/*`, `src-tauri/tauri.conf.json`, or `src-tauri/capabilities/default.json`.

## 🛡️ Security & Breaking Changes Check
- **Secrets handling:** `get_config`, `save_config`, `patch_translate_preferences`, `set_api_key`, `clear_api_key`, and `gliss://config-updated` all emit `public_view()` (`apiKey: ""`, `hasApiKey: bool`). Plaintext keys are never written to `config.json`, kept in component config state, or logged.
- **IPC compatibility:** All existing command names and argument names remain unchanged (camelCase in JS matches snake_case in Rust). Two additive commands were introduced (`set_api_key`, `clear_api_key`).
- **TKT-742-50 preservation:** `tauri-plugin-single-instance` (first), `tauri-plugin-updater`, `tauri-plugin-process`, tray menu `"Check for Updates..."`, and `gliss://check-updates` are preserved verbatim.
- **CSP & capabilities:** Unchanged.

## 🔎 Gap Findings & Recommendations
1. **`src-tauri/build.rs` `clippy::expect_used` cleanup (Fixed):** Replaced both `.expect(...)` calls on lines 16 and 19 with `Result`-returning `?` / `.ok_or(...)`, keeping the crate clean under workspace-wide `expect_used = "deny"` when merged with `TKT-742-52`.
2. **MinGW `lib test` manifest linker warning (Observed, non-blocking):** `cargo test -p gliss` emits one GNU linker message (`ld.exe: .rsrc merge failure: multiple non-default manifests`) on the `gliss (lib test)` harness only, because `src-tauri/build.rs` passes `cargo:rustc-link-arg-bins=-specs=...` (applies to binaries, not lib tests). The `gliss` binary itself is unaffected; if desired later, passing `-specs=...` for `gliss` test targets can be evaluated separately.
3. **`src-tauri/src/platform/window_shell_tauri.rs` COM bridge (Recommendation, deferred out of scope):** Currently performs manual `QueryInterface` and hard-coded vtable calls (`TrySuspend` slot 68, `Resume` slot 69) plus a hand-written `TrySuspendHandlerVtbl` on `#[repr(transparent)]` pointers from transitive `webview2-com`. It is safe and tested today, and avoiding a new direct crate dependency kept this PR minimal. In a future ticket, depending directly on the matching `webview2-com` / `windows-core` version would let `try_suspend_webview` and `resume_webview` use generated `ICoreWebView2_3` and `#[implement]` bindings instead of hard-coded slot offsets and `transmute`.
4. **Line-count note:** `src-tauri/src/shell/runtime.rs` is 505 lines (right at the `~500 baris` target) after splitting `PlatformBridge`, hide-sequence helpers, compact-mode geometry, and their tests into `src-tauri/src/shell/bridge.rs` (260 lines) and moving hotkey trigger handlers into `src-tauri/src/shell/hotkeys.rs` (398 lines). Every other file in `src-tauri/src/` is under 400 lines.
