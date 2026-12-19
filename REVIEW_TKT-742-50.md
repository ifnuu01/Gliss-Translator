# TKT-742-50: Check for Update (Tauri Updater), Single Instance & Release Pipeline

## Feature Overview
- Installed and configured official Tauri v2 auto-updater (`tauri-plugin-updater`, `@tauri-apps/plugin-updater`), process restart (`tauri-plugin-process`, `@tauri-apps/plugin-process`), and single-instance lock (`tauri-plugin-single-instance`).
- Generated a local Tauri minisign signing keypair outside the repository (`%USERPROFILE%\.tauri\gliss.key` and `.pub`) and embedded **only the public key** in `src-tauri/tauri.conf.json`.
- Added an **About & Updates** section to `src/views/SettingsView.tsx` styled with the monochrome Raycast palette, showing the running version, update status, release notes, download progress bar (determinate and indeterminate), and **Restart to Update** action.
- Added a **Check for Updates...** item to the system tray menu that shows/focuses the main window and emits `gliss://check-updates`.
- Added silent non-blocking startup update checking in `src/App.tsx` (swallows offline/timeout errors cleanly).
- Added `.github/workflows/release.yml` to validate tag versions against `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml`, run checks/tests, and publish signed Windows NSIS artifacts plus `latest.json` on `v*` tag pushes.
- Synced the worktree branch onto local `main` (`3d3548f`, unified root Cargo workspace, lints, tracing, and `v0.1.2`).

## Changes Breakdown
- `src-tauri/Cargo.toml`: Added `tauri-plugin-updater = "2"`, `tauri-plugin-process = "2"`, `tauri-plugin-single-instance = "2"`, and `serde_json = { workspace = true }` (required by `tauri::generate_context!()` when `plugins` is present in `tauri.conf.json`).
- `Cargo.lock`: Updated automatically by Cargo for the root workspace with the three new Tauri plugins.
- `src-tauri/tauri.conf.json`: Enabled `bundle.createUpdaterArtifacts: true` and added `plugins.updater` with the embedded public key and GitHub Releases `latest.json` endpoint. Kept `app.security.csp` unchanged.
- `src-tauri/capabilities/default.json`: Added `"updater:default"` and `"process:allow-restart"` permissions.
- `src-tauri/src/main.rs`: Minimal surgical changes only: registered `tauri_plugin_single_instance::init` first (to focus the existing window and prevent duplicate hotkey/DB conflicts), registered `tauri_plugin_updater::Builder::new().build()` and `tauri_plugin_process::init()`, added `MENU_CHECK_UPDATES`, `EVENT_CHECK_UPDATES`, `ShellRuntime::open_check_updates_view`, tray item `"Check for Updates..."`, and handler arm. Preserved all `3d3548f` `init_tracing()` code.
- `package.json` & `package-lock.json`: Added `@tauri-apps/plugin-updater` and `@tauri-apps/plugin-process` while staying on version `0.1.2`.
- `src/lib/updater.ts` (new): Typed SolidJS reactive updater state (`idle | checking | up-to-date | available | downloading | ready-to-restart | error`), timeout race guard, safe `computeProgressPercent` helper (handles missing/zero/NaN `contentLength`), non-Tauri runtime fallback, duplicate check/download guard, `downloadUpdate()`, and `installAndRelaunch()`.
- `src/views/SettingsView.tsx`: Added the **About & Updates** section, `loadAppVersion()` call on mount, optional `focusUpdatesSeq` prop with JSDOM-safe `scrollIntoView`, plain-text release notes panel, accessible progress bar (`role="progressbar"`), and error banner.
- `src/App.tsx`: Subscribed to `gliss://check-updates` (opens Settings, scrolls to About & Updates, starts manual check) and triggered a single silent startup check inside `isTauriRuntime()`.
- `src/views/__tests__/Updater.test.tsx` (new): 9 Vitest tests covering progress math edge cases, checking to up-to-date, available update + release notes + determinate download + install/relaunch, indeterminate download progress, offline error vs silent startup swallow, timeout handling, non-Tauri fallback, duplicate click guard, and `App.tsx` tray event routing.
- `.github/workflows/release.yml` (new): Windows release workflow on `push.tags: ["v*"]` and `workflow_dispatch`, validating version parity, verifying `TAURI_SIGNING_PRIVATE_KEY` exists, running `npm run typecheck`, `npm test`, and `cargo test -p gliss`, then building/signing via `tauri-apps/tauri-action@v0` with `releaseDraft: true` and `includeUpdaterJson: true`.

## Architectural Rationale ("The Why")
- **`tauri_plugin_single_instance` registered first:** Ensures a second Gliss launch hands focus to the running instance and exits immediately before initializing `AppState`, registering Win32 global hotkeys, or creating a second Edge Dock.
- **Separate `download()` and `install()` flow:** On Windows NSIS, `downloadAndInstall()` immediately launches the installer and terminates the app. Calling `download()` first keeps the app responsive with live progress until the user explicitly clicks **Restart to Update**.
- **Unchanged CSP (`connect-src 'self' ipc: http://ipc.localhost`):** `tauri-plugin-updater` performs all HTTP requests in Rust, not via WebView `fetch`, so loosening CSP is unnecessary and avoided.
- **Workspace `serde_json` dependency:** Adding a `"plugins"` block to `tauri.conf.json` makes `tauri::generate_context!()` emit code referencing `serde_json`; reusing `serde_json = { workspace = true }` keeps versions unified across the workspace.
- **Draft GitHub Releases (`releaseDraft: true`):** Allows maintainers to inspect installers, `.sig` files, and `latest.json` before publishing. Note: GitHub's `/releases/latest/download/latest.json` only resolves once a release is published (non-draft).
- **Non-Tauri runtime fallback & duplicate guard:** Prevents unhandled rejections in browser dev and Vitest, and guarantees repeated clicks while checking/downloading never start duplicate network requests.

## GitHub Secrets & Local Signing Keypair Setup
Local keypair generated outside the repo (via `npx tauri signer generate -w "$env:USERPROFILE\.tauri\gliss.key" --ci`):
- **Private key (DO NOT COMMIT):** `C:\Users\rivol\.tauri\gliss.key`
- **Public key (embedded in `src-tauri/tauri.conf.json`):** `C:\Users\rivol\.tauri\gliss.key.pub`

### Configure GitHub Actions Secrets
1. Open your GitHub repository -> **Settings** -> **Secrets and variables** -> **Actions** -> **New repository secret**.
2. Create `TAURI_SIGNING_PRIVATE_KEY` and paste the **entire contents** of `C:\Users\rivol\.tauri\gliss.key`.
3. Create `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`:
   - For the key generated non-interactively with `--ci`, the password is empty (`""`).
   - **Recommended before your first public release:** rotate to a passphrase-protected production keypair so a leaked key file alone cannot sign updates:
     ```powershell
     npx tauri signer generate -w "$env:USERPROFILE\.tauri\gliss.key" -f
     ```
     Then update:
     - `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` with the new contents of `%USERPROFILE%\.tauri\gliss.key.pub`
     - GitHub Secret `TAURI_SIGNING_PRIVATE_KEY` with the new `%USERPROFILE%\.tauri\gliss.key`
     - GitHub Secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` with the passphrase you chose
4. Back up your private key and password securely. Losing either prevents signing future auto-updates for installed users.

### Cutting a Release
1. Bump `version` identically in `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml`.
2. Commit and push a matching tag (e.g. `git tag v0.1.3 && git push origin v0.1.3`).
3. Review the generated draft release assets (`.exe`, `.sig`, `latest.json`) and click **Publish release** so `/releases/latest/download/latest.json` serves it.

## Testing & Verification Evidence
All commands were run after syncing onto `3d3548f` (`v0.1.2`):
- `npm run typecheck`: exited `0` (0 errors).
- `npm test`: exited `0` (`Test Files 8 passed (8)`, `Tests 75 passed (75)` including all 9 new `Updater.test.tsx` tests and all 9 `App.integration.test.tsx` tests).
- `npm run build`: exited `0` (`dist/` built cleanly with Vite 6.4.6).
- `cargo fmt --all -- --check`: exited `0`.
- `cargo check -p gliss`: exited `0`.
- `cargo clippy -p gliss --all-targets`: exited `0` (zero warnings introduced by our changes; pre-existing `expect()` warnings remain in `src-tauri/build.rs`, `crates/gliss-core/src/ipc.rs`, `crates/gliss-core/src/translator/tech_shield.rs`, and the existing `tauri::Builder::build().expect(...)` entry point).
- `cargo test -p gliss`: exited `0` (`9 passed; 0 failed`).
- `git status --short` & recursive `*.key` / `*.pub` scan: zero private or public key files exist anywhere in the repository; zero files modified under `crates/gliss-core/*`.

## Security & Breaking Changes Check
- **Private key safety:** No `.key` or `.pub` files are stored or committed in the repository. Only the public key is in `src-tauri/tauri.conf.json`.
- **CSP preserved:** `connect-src` was not widened; updater requests execute in Rust.
- **Release notes XSS safety:** Rendered as plain text (`whitespace-pre-wrap`), never `innerHTML`.
- **Minimal capabilities:** Added only `"updater:default"` and `"process:allow-restart"`.
- **Breaking changes:** None. Existing configs, IPC commands, hotkeys, and UI flows remain intact.

## Gap Findings & Notes
- `src/__tests__/App.integration.test.tsx` strictly asserts zero em-dash (`\u2014`) characters across rendered UI text in Settings; all new copy in `SettingsView.tsx` and `src/lib/updater.ts` obeys this rule.
- `scrollIntoView` is guarded with `typeof aboutUpdatesRef?.scrollIntoView === "function"` because JSDOM does not implement it.
- Synced cleanly onto local `main` (`3d3548f`) after the coordinator notice; only `src-tauri/Cargo.toml` needed manual conflict resolution, combining `3d3548f`'s workspace/tracing deps with the new updater/process/single-instance plugins.
