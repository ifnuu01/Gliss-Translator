# Review Report: TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll

## Scope & Isolation
- Worktree: `C:/Users/rivol/orca/workspaces/Translate/tkt-742-20-native-gpu-wgpu-vsync-smooth-scroll`
- Branch: `ifnuu01/tkt-742-20-native-gpu-wgpu-vsync-smooth-scroll`
- Modified source files:
  - `src-native/Cargo.toml`
  - `src-native/Cargo.lock`
  - `src-native/src/icons.rs`
  - `src-native/src/components.rs`
  - `src-native/src/app.rs`
  - `src-native/src/views/settings.rs`
  - `src-native/src/views/translate.rs`
  - `src-native/src/views/wordbook.rs`
- Untouched boundaries: `src/`, `src-tauri/`, and `crates/` have zero modifications.

## Acceptance Criteria Checklist
1. `iced` updated to `features = ["wgpu", "tiny-skia", "tokio", "image", "advanced"]` and `[profile.release]` uses `opt-level = 3`: **PASS**
2. `icons.rs` eliminates exclusive `Mutex` contention using `std::sync::RwLock` read-lock fast path: **PASS**
3. `app.rs` and `components.rs` use on-demand `iced::window::frames()` (`AnimationFrame(Instant)`) with frame-rate-independent `dt`, `150ms` cubic ease-out `SwitchAnim` thumb glide, zero idle frames when settled, and single-shot `window::resize`: **PASS**
4. `wordbook.rs` (`has_more`) and `translate.rs` (`should_track_output_scroll`) conditionally attach `.on_scroll(...)`, and `OutputScrolled` skips redundant state writes: **PASS**
5. All tests, Clippy (`-D warnings`), frontend checks, release build, and live `144 DPI` (`150%`) `PrintWindow` visual + memory + `WEBVIEW_CHILDREN=0` verification pass: **PASS**

## Verification Summary
- `crates/glossa-core`: 159 tests passed, clippy 0 warnings
- `src-tauri`: 7 tests passed, clippy 0 warnings
- `src-native`: 31 tests passed, clippy 0 warnings
- Frontend (`npm run typecheck`, `npm run test`, `npm run build`): 5 test files / 49 tests passed, Vite build passed
- Release binary: `src-native/target/release/glossa-native.exe` (`12,614,144` bytes)
- Live `144 DPI` (`150%`) QA (`tickets/TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/screenshots/`): all 5 PNGs verified visually via `read_file` with `WEBVIEW_CHILDREN=0`
