# Review Report: TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa

## Summary
Resolved all HiDPI (`144 DPI` / `150%`) icon displacement/clipping, dirty-rect alpha dimming, missing `ReturnArrow` tofu glyph, pill vertical alignment, interaction nesting, and focus-race bugs in `glossa-native` (`src-native/`), verified with full Rust + frontend tests, Clippy `-D warnings`, release build, and 6 visually inspected live `PrintWindow` screenshots.

> **Upstream Renderer Finding (`iced_tiny_skia 0.13.0`)**: Both `iced::widget::svg` and `iced::widget::canvas` exhibit HiDPI coordinate bugs in `iced_tiny_skia 0.13.0` (`vector.rs:47` double-scales SVG bounds, while `lib.rs:158,170` skips scaling `Canvas` translations and uses un-translated `clip_bounds`). Replacing `"svg"` with `"image"` in `src-native/Cargo.toml` and rasterizing all 18 vector icons in `src-native/src/icons.rs` via `4x4` supersampled (`64x64`) cached RGBA `image::Handle`s routes icons through `Image::Raster` (`raster.rs:40-57`), producing razor-sharp, accurately positioned icons at `144 DPI`.

## Files Changed
- `src-native/Cargo.toml` (modified)
- `src-native/src/icons.rs` (rewritten)
- `src-native/src/main.rs` (modified)
- `src-native/src/theme.rs` (modified)
- `src-native/src/components.rs` (modified)
- `src-native/src/app.rs` (modified)
- `src-native/src/views/translate.rs` (modified)
- `src-native/src/views/wordbook.rs` (modified)
- `src-native/src/views/settings.rs` (modified)
- `src-native/src/views/status_notice.rs` (modified)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/penjelasan.md` (new)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/ticket.md` (updated)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/01_translate_compact_dark.png` (new)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/02_translate_expanded_dark.png` (new)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/03_wordbook_seeded_dark.png` (new)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/04_settings_dark.png` (new)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/05_translate_light.png` (new)
- `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/screenshots/06_settings_light.png` (new)
- `REVIEW_TKT-742-19.md` (new)

## Acceptance Criteria Verification
- [x] `src-native/Cargo.toml` removes `"svg"` (using `"image"` instead of `"canvas"` due to upstream `iced_tiny_skia 0.13.0` `Canvas` translation/clip HiDPI bug) and `src-native/src/icons.rs` renders all 18 monochrome vector icons (`LogoG`, `Swap`, `Pin`, `PinFilled`, `Bookmark`, `Wordbook`, `Settings`, `MinimizeBar`, `CompactToggle`, `Speaker`, `CloseX`, `Trash`, `Search`, `ChevronLeft`, `ChevronDown`, `Check`, `AlertTriangle`, `ReturnArrow`) with `4x4` SSAA at `144 DPI`.
- [x] `transparent: false`, 100% opaque `DARK_PALETTE`/`LIGHT_PALETTE` shell & surface tokens, `.style(GlossaNativeApp::app_style)`, `DwmCornerStyle::Round`, `Shadow::default()` on `segmented_item_style`, and `settings.rs` spacing adjustment eliminate dirty-rect alpha dimming, ghost boxes, and footer bleed.
- [x] Every pill, capsule, segmented control, and keycap is vertically centered; `return_keycap` renders crisp vector `ReturnArrow` with zero tofu boxes.
- [x] Interaction & focus fixes verified: `brand_btn` sibling before header drag `mouse_area`, un-nested Wordbook `Speaker`/`Trash`/`checkbox` controls, `stack![]` delete confirmation modal isolation, `250ms` post-show `Unfocused` grace + `was_focused_since_show` + Win32 `BringWindowToTop`/`AttachThreadInput` + `window::gain_focus`, `Enter` copy without newline (preserving `Shift+Enter`), and `500px` `StatusNotice` wrapping.
- [x] Live `144 DPI` (`150%`) `PrintWindow` screenshot QA across all 6 scenes visually inspected clean with zero clipped/misplaced icons, zero WebView2 child processes, and zero Clippy/TypeScript/test regressions.

## Verification Matrix
| Check | Result |
| :--- | :--- |
| Em-dash (`\u2014`) check in `src-native/src/` | 0 matches |
| `cargo test --manifest-path crates/glossa-core/Cargo.toml` | 159 passed, 0 failed |
| `cargo clippy --manifest-path crates/glossa-core/Cargo.toml -- -D warnings` | 0 warnings |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 7 passed, 0 failed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | 0 warnings |
| `cargo test --manifest-path src-native/Cargo.toml` | 26 passed, 0 failed |
| `cargo clippy --manifest-path src-native/Cargo.toml -- -D warnings` | 0 warnings |
| `npm run typecheck` | Passed |
| `npm run test` | 5 files, 49 tests passed |
| `npm run build` | Passed (`built in 1.69s`) |
| `src-native/target/release/glossa-native.exe` | 6,142,464 bytes (~5.86 MB) |
| Live `144 DPI` QA (`PrintWindow`, 6 PNGs) | WS 24.62-26.88 MB, Private 10.67-12.98 MB, `CHILDREN=0` across all 6 views |
