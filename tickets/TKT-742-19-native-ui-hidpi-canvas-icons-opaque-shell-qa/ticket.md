---
id: TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa
title: Fix Native HiDPI Double-Scaled SVG Icons, Dirty-Rect Alpha Dimming, Glyphs, Interaction Bugs & Full Visual QA
status: IN PROGRESS
priority: P0
assignee: AI Worker (agy)
created_at: 2026-11-28
wave: 15
depends_on: [TKT-742-18-native-wordbook-settings-release-qa]
tags: [bugfix, native-gui, iced, hidpi, canvas-icons, opaque-shell, visual-qa]
---

* **Type**: Bugfix & Live Visual End-User QA (`src-native`)
* **Assigned Agent**: `agy`
* **Architectural Mandate**:
  - Keep `src-native` (`glossa-native.exe`) strictly separate from `src-tauri` (`glossa.exe`). Do NOT touch `src/`, `src-tauri/`, or `crates/`. ZERO Settings edition switcher.
* **Verified Root Causes Fixed**:
  1. **Double-DPI `iced::widget::svg` rendering bug in `iced_tiny_skia 0.13`**: At `144 DPI` (`150%`), `svg` multiplied coordinates by `scale_factor` twice, displacing `G` over header text, pushing `Swap` under `"Indonesian"`, and clipping `Pin`, Footer icons, `Search`, `Speaker`, `Trash`, `CloseX`. Fixed by switching `src-native` from `svg` to resolution-independent vector `iced::widget::canvas` primitives (`icons.rs`).
  2. **Dirty-rect alpha dimming & ghost rectangles**: `transparent: true` + translucent `win_bg` caused partial framebuffer redraws (shimmer ticks, hovers) to darken/ghost panels. Fixed by `transparent: false` + 100% opaque `DARK_PALETTE`/`LIGHT_PALETTE` shell gradients + `.style(GlossaNativeApp::app_style)` + Windows 11 `DWMWCP_ROUND`.
  3. **Missing glyph (`□` tofu box) for `↵`**: Fixed via vector `IconKind::ReturnArrow` (`return_keycap`).
  4. **Top-aligned fixed-height pill labels**: Fixed by wrapping pill/capsule contents cleanly with vertical centering (`align_y(Vertical::Center)` + `height(Length::Fill)`).
  5. **Interaction & focus race bugs**: Separated `brand_btn` from `mouse_area(StartHeaderDrag)`, un-nested Wordbook `Speaker`/`Trash`/`checkbox` from outer `button`, separated delete modal card from outer scrim in `stack![]`, added `250ms` post-show `Unfocused` grace window + `window::gain_focus` + Win32 `BringWindowToTop`/`AttachThreadInput`, prevented `Enter` from inserting newline when copying translation (preserving `Shift+Enter`), and wrapped `StatusNoticeView` cleanly at `500px`.
* **Seams & Blast Radius**:
  - `src-native/Cargo.toml`
  - `src-native/src/icons.rs`
  - `src-native/src/main.rs`
  - `src-native/src/theme.rs`
  - `src-native/src/components.rs`
  - `src-native/src/app.rs`
  - `src-native/src/views/{translate.rs,wordbook.rs,settings.rs,status_notice.rs}`
  - Deliverables: `tickets/TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/{penjelasan.md,screenshots/*.png}`, `REVIEW_TKT-742-19.md`
* **Status**: In Review

# TKT-742-19: Native HiDPI Canvas Icons, Opaque Shell, Interaction Fixes & Live Visual QA

## 1. Acceptance Criteria
- [x] 1. `src-native/Cargo.toml` switches `"svg"` to `"image"` (avoiding upstream `iced_tiny_skia 0.13.0` `svg`/`canvas` HiDPI bugs), and `icons.rs` renders all 18 monochrome vector icons cleanly via `4x4` supersampled RGBA `image::Handle`s (`LogoG`, `Swap`, `Pin`, `PinFilled`, `Bookmark`, `Wordbook`, `Settings`, `MinimizeBar`, `CompactToggle`, `Speaker`, `CloseX`, `Trash`, `Search`, `ChevronLeft`, `ChevronDown`, `Check`, `AlertTriangle`, `ReturnArrow`).
- [x] 2. `transparent: false`, 100% opaque `DARK_PALETTE`/`LIGHT_PALETTE` shell gradients, `.style(GlossaNativeApp::app_style)`, and DWM `DWMWCP_ROUND` eliminate all dirty-rect alpha dimming, ghost rectangles, and clipped borders.
- [x] 3. Every pill, capsule, segmented control, and keycap is vertically centered (`return_keycap` renders crisp vector `ReturnArrow` with zero tofu boxes).
- [x] 4. All interactive/focus bugs resolved: `brand_btn` click independent of drag, Wordbook `Speaker`/`Trash`/`checkbox` independent of row container, delete modal click isolated from scrim via `stack![]`, `250ms` post-show focus grace + Win32 `BringWindowToTop`/`AttachThreadInput` + `window::gain_focus`, `Enter` vs `Shift+Enter` in `text_editor`, `500px` `StatusNotice` wrapping.
- [x] 5. Live 144 DPI (`150%`) `PrintWindow` screenshot verification across Dark Translate Compact, Dark Translate Expanded, Dark Wordbook Seeded (`30` entries), Dark Settings, Light Translate Compact, and Light Settings visually inspected with zero clipped/misplaced icons or dimming artifacts; zero Clippy warnings & zero frontend regressions.
