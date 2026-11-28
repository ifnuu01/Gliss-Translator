# Glossa Project Progress & Execution Plan (`tickets/MAIN_PROGRESS.md`)

> **Orchestrator Rule**: Main conversation (Antigravity IDE) only maintains planning, tickets, and orchestration on `main`. All application code MUST be implemented inside dedicated **Orca Child Worktrees** (`tkt-742-01` .. `tkt-742-08`) and merged into `main` only after passing verification, `REVIEW_<ticket-id>.md`, and `penjelasan.md`.

---

## 1. Executive Summary

**Glossa** adalah aplikasi Windows 11 ultra-ringan (**Tauri v2 + SolidJS ~7 KB + Tailwind CSS v4 + embedded SQLite `rusqlite` + Win32 Direct2D native overlays**) dengan tiga pengalaman terintegrasi dalam tampilan **Raycast Monochrome Smoked Glass** (`#252525` ke `#141414`, 100% English UI Chrome):

1. **Always-on-Top Magnetic Edge Dock (`G`)**: Tab `44x44px` (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) yang menempel di tepi kiri (`rounded-r-full`) atau kanan (`rounded-l-full`) layar, berubah menjadi lingkaran penuh saat di-drag, meluncur magnetis ke tepi terdekat di dalam `rcWork`, serta mendukung `Idle Edge Peek` (`6px`).
2. **Global Selection Mini-Capsule**: Kapsul `34px` (`WS_EX_NOACTIVATE`) tepat di bawah teks terpilih berisi `[ G Translate Alt+Q | Save Word ]`, ditenagai ekstraksi zero-history (`UIAutomation` lalu fallback `Ctrl+C` dengan `ExcludeClipboardContentFromMonitorProcessing`), tanpa membaca nama aplikasi sumber.
3. **Unified Bidirectional Translate & Lifelong Wordbook**: Satu WebView2 dengan `TrySuspend` saat idle; panel Split Card 2-arah (`EN <-> ID`, `Tech-Safe`, `[ Casual | Formal ]`, scrollbar-free CSS `mask` fade, `Copy Translation [Enter] | Save [Ctrl+S]`) serta Wordbook permanen (`Search saved words...`, `[ All | Today ]`, grup `Today / Yesterday / Earlier`).

---

## 2. Host Toolchain Readiness & Pre-Execution Flow Audit

- **Toolchain Saat Ini**: `Node v24.21.0`, `npm 11.19.0`, `rustc 1.100.0`, `cargo 1.100.0`, dan `WinLibs GCC 16.2.0 (UCRT)` sudah terpasang dan terverifikasi; `MockBridge` deterministik di `src/lib/ipc.ts` aktif saat `__TAURI_INTERNALS__` tidak tersedia agar frontend worktree tetap berjalan independen.
- **6 Hasil Audit Alur yang Dikunci ke Tiket**:
  1. `MockBridge` otomatis di `src/lib/ipc.ts` bila `!("__TAURI_INTERNALS__" in window)` sehingga `npm run test` dan `npm run build` di Wave 3 tidak tergantung Rust daemon.
  2. Prioritas penempatan Pop-up deterministik: `Pinned` > `Edge Dock` (`12px` ke arah dalam `rcWork`) > `Selection Cursor` (`10px` di bawah area seleksi, clamped inside `rcWork`).
  3. Penjaga race blur-vs-click `150ms` (`last_blur_hide_ms`) agar klik pada `Edge Dock` tidak menutup lalu membuka ulang pop-up, dan `WM_ACTIVATE(WA_INACTIVE)` tidak menyembunyikan jendela saat `pinned == true`.
  4. Auto-detect bahasa (`>= 2` kata) tunduk pada `directionLockedByUser` yang terkunci otomatis ketika pengguna menekan tombol Swap (`⇄` / `Alt+S`).
  5. Sub-selection aware `Save [Ctrl+S]`: jika ada sorotan kata di `<textarea>` kiri, hanya frasa tersebut yang disimpan ke SQLite (`term` dibatasi `240` karakter).
  6. Dilarang memakai `WH_MOUSE_LL` / `WH_KEYBOARD_LL`; seluruh deteksi memakai out-of-context `SetWinEventHook` + `RegisterHotKey`.

---

## 3. Wave Execution DAG (Dependensi & Paralelisme)

```mermaid
flowchart TD
    W1["Wave 1: TKT-742-01\nFoundation, Tauri v2, SolidJS Shell,\nDesign Tokens & IPC Contracts (P0)"]
    W2A["Wave 2: TKT-742-02\nTranslation Pipeline,\nTech-Safe Shield & Tone"]
    W2B["Wave 2: TKT-742-03\nSQLite Wordbook Engine\n(rusqlite + Date Buckets)"]
    W2C["Wave 2: TKT-742-04\nWin32 Text Extractor,\nUIPI Check & Selection Capsule"]
    W2D["Wave 2: TKT-742-05\nWin32 Magnetic Edge Dock,\nZ-Order Keeper & Window Shell"]
    W3A["Wave 3: TKT-742-06\nUI Unified TranslateView,\nShimmer & Status Notice"]
    W3B["Wave 3: TKT-742-07\nUI WordbookView &\nSettingsView"]
    W4["Wave 4: TKT-742-08\nSnap OCR (Windows.Media.Ocr),\nTray, E2E Wiring & Release"]

    W1 --> W2A
    W1 --> W2B
    W1 --> W2C
    W1 --> W2D
    W1 --> W3A
    W1 --> W3B
    W2A --> W4
    W2B --> W4
    W2C --> W4
    W2D --> W4
    W3A --> W4
    W3B --> W4
```

---

## 4. Master Ticket Progress Table

| Code         | Folder                                                                                                                         | Title                                                                                                                                            | Wave         | Depends On         | Assigned Agent | Status        | Deliverable                                                                              |
| :----------- | :----------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- | :----------- | :----------------- | :------------- | :------------ | :--------------------------------------------------------------------------------------- |
| `TKT-742-01` | [TKT-742-01-foundation-tauri-solid-tokens](./TKT-742-01-foundation-tauri-solid-tokens/ticket.md)                               | Foundation: Tauri v2, SolidJS Primitives, Tokens & IPC Contracts                                                                                 | Wave 1 (P0)  | None               | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-01-foundation-tauri-solid-tokens/penjelasan.md)                |
| `TKT-742-02` | [TKT-742-02-translation-pipeline-tech-shield](./TKT-742-02-translation-pipeline-tech-shield/ticket.md)                         | Rust Translation Pipeline, Tech-Safe Shield, Tone & Cancellation                                                                                 | Wave 2 (P1)  | `TKT-742-01`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-02-translation-pipeline-tech-shield/penjelasan.md)             |
| `TKT-742-03` | [TKT-742-03-sqlite-wordbook-engine](./TKT-742-03-sqlite-wordbook-engine/ticket.md)                                             | SQLite Wordbook Engine, Upsert & Chronological Date Buckets                                                                                      | Wave 2 (P1)  | `TKT-742-01`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-03-sqlite-wordbook-engine/penjelasan.md)                       |
| `TKT-742-04` | [TKT-742-04-win32-extractor-selection-capsule](./TKT-742-04-win32-extractor-selection-capsule/ticket.md)                       | Win32 Zero-History Extractor, UIPI Check & Selection Capsule                                                                                     | Wave 2 (P1)  | `TKT-742-01`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-04-win32-extractor-selection-capsule/penjelasan.md)            |
| `TKT-742-05` | [TKT-742-05-win32-magnetic-edge-dock-shell](./TKT-742-05-win32-magnetic-edge-dock-shell/ticket.md)                             | Win32 Magnetic Edge Dock, Z-Order Keeper & Window Shell                                                                                          | Wave 2 (P1)  | `TKT-742-01`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-05-win32-magnetic-edge-dock-shell/penjelasan.md)               |
| `TKT-742-06` | [TKT-742-06-ui-unified-translate-and-states](./TKT-742-06-ui-unified-translate-and-states/ticket.md)                           | SolidJS UI: Unified Translate Split Card, Shimmer & Notices                                                                                      | Wave 3 (P1)  | `TKT-742-01`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-06-ui-unified-translate-and-states/penjelasan.md)              |
| `TKT-742-07` | [TKT-742-07-ui-wordbook-and-settings](./TKT-742-07-ui-wordbook-and-settings/ticket.md)                                         | SolidJS UI: Lifelong Wordbook & Raycast Settings View                                                                                            | Wave 3 (P1)  | `TKT-742-01`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-07-ui-wordbook-and-settings/penjelasan.md)                     |
| `TKT-742-08` | [TKT-742-08-snap-ocr-wiring-and-release](./TKT-742-08-snap-ocr-wiring-and-release/ticket.md)                                   | Windows.Media.Ocr Snap, System Tray, E2E Wiring & Release                                                                                        | Wave 4 (P1)  | `TKT-742-02`..`07` | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-08-snap-ocr-wiring-and-release/penjelasan.md)                  |
| `TKT-742-09` | [TKT-742-09-ux-window-dock-polish](./TKT-742-09-ux-window-dock-polish/ticket.md)                                               | Floating Window Transparency, Resizable Bounds, Dragging, Edge Dock & Search Polish                                                              | Wave 5 (P0)  | `TKT-742-08`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-09-ux-window-dock-polish/penjelasan.md)                        |
| `TKT-742-10` | [TKT-742-10-responsive-transparency-motion-qa](./TKT-742-10-responsive-transparency-motion-qa/ticket.md)                       | Eliminate Black Corners, Fix Responsive Layout, Smooth Open/Hide Motion, Drag Cursors & Selection Capsule QA                                     | Wave 6 (P0)  | `TKT-742-09`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-10-responsive-transparency-motion-qa/penjelasan.md)            |
| `TKT-742-11` | [TKT-742-11-qa-polish-auto-detect-tone-wordbook-capsule](./TKT-742-11-qa-polish-auto-detect-tone-wordbook-capsule/ticket.md)   | Compact Mode Expand/Shrink, Wordbook Confirmation & Bulk Delete, Auto-Detect Language, Casual/Formal Tone, Capsule Placement & Settings Clean-Up | Wave 7 (P0)  | `TKT-742-10`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-11-qa-polish-auto-detect-tone-wordbook-capsule/penjelasan.md)  |
| `TKT-742-12` | [TKT-742-12-pin-topmost-hide-icon-gtx-cache](./TKT-742-12-pin-topmost-hide-icon-gtx-cache/ticket.md)                           | Pin Always-on-Top Z-Order, Hide Window Icon & Google GTX Cache + 429 Fallback                                                                    | Wave 8 (P0)  | `TKT-742-11`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-12-pin-topmost-hide-icon-gtx-cache/penjelasan.md)              |
| `TKT-742-13` | [TKT-742-13-hide-window-minimize-bar-icon](./TKT-742-13-hide-window-minimize-bar-icon/ticket.md)                               | Replace Hide Window Icon with Minimalist Windows Minimize Bar                                                                                    | Wave 9 (P1)  | `TKT-742-12`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-13-hide-window-minimize-bar-icon/penjelasan.md)                |
| `TKT-742-14` | [TKT-742-14-scroll-fade-clear-compact-infinite-wb](./TKT-742-14-scroll-fade-clear-compact-infinite-wb/ticket.md)               | Phantom Top Scroll Fade Fix, Translate Clear Button, Default Collapsed Quick Actions & Wordbook Infinite Scroll                                  | Wave 10 (P0) | `TKT-742-13`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-14-scroll-fade-clear-compact-infinite-wb/penjelasan.md)        |
| `TKT-742-15` | [TKT-742-15-reselect-paste-gtx-resilience](./TKT-742-15-reselect-paste-gtx-resilience/ticket.md)                               | Re-Select Same-Text Paste Fix, Google GTX Timeout/Retry/Fallback Resilience & Selection Capsule Reliability                                      | Wave 11 (P0) | `TKT-742-14`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-15-reselect-paste-gtx-resilience/penjelasan.md)                |
| `TKT-742-16` | [TKT-742-16-native-core-iced-shell-win32](./TKT-742-16-native-core-iced-shell-win32/ticket.md)                                 | Extract Shared `glossa-core` & Build Standalone Native Iced Shell + Win32 Bridge                                                                 | Wave 12 (P0) | `TKT-742-15`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-16-native-core-iced-shell-win32/penjelasan.md)                 |
| `TKT-742-17` | [TKT-742-17-native-translate-and-status-views](./TKT-742-17-native-translate-and-status-views/ticket.md)                       | Pixel-Faithful Native TranslateView, Compact Quick Actions & StatusNoticeView                                                                    | Wave 13 (P0) | `TKT-742-16`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-17-native-translate-and-status-views/penjelasan.md)            |
| `TKT-742-18` | [TKT-742-18-native-wordbook-settings-release-qa](./TKT-742-18-native-wordbook-settings-release-qa/ticket.md)                   | Pixel-Faithful Native WordbookView, SettingsView, Release `glossa-native.exe` & Memory/Visual QA                                                 | Wave 14 (P0) | `TKT-742-17`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-18-native-wordbook-settings-release-qa/penjelasan.md)          |
| `TKT-742-19` | [TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa](./TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/ticket.md) | Fix Native HiDPI Double-Scaled SVG Icons, Dirty-Rect Alpha Dimming, Glyphs, Interaction Bugs & Full Visual QA                                    | Wave 15 (P0) | `TKT-742-18`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-19-native-ui-hidpi-canvas-icons-opaque-shell-qa/penjelasan.md) |
| `TKT-742-20` | [TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll](./TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/ticket.md)                   | Ultra-Fast `tiny-skia` (`opt-level = 3`), Zero CPU Gradient/Blur, VSync Animations & Smooth Scroll                                               | Wave 16 (P0) | `TKT-742-19`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-20-native-gpu-wgpu-vsync-smooth-scroll/penjelasan.md)          |
| `TKT-742-21` | [TKT-742-21-readme-and-sokudo-landing-page](./TKT-742-21-readme-and-sokudo-landing-page/ticket.md)                             | Open-Source `README.md`, MIT `LICENSE`, and Sokudo-Inspired Landing Page                                                                         | Wave 17 (P1) | `TKT-742-15`       | `agy`          | `DONE`        | [penjelasan.md](./TKT-742-21-readme-and-sokudo-landing-page/penjelasan.md)                 |

---

## 5. Wave Execution Status (21 / 21 Done, 100%)

- **Wave 17 (`TKT-742-21`)**: `DONE` & merged (added MIT `LICENSE`, proper open-source `README.md`, and standalone `website/` landing page with Sokudo-matched 3-zone liquid-glass navbar & GitHub CTA button, 5 clean open-source sections with zero pricing/slop, verified WCAG AA contrast >= 4.78:1 across 10 pairs, zero em-dashes, headless Chrome `1x DPI` desktop + mobile visual QA, and 49/49 Vitest + `tsc --noEmit` + `vite build` pass).
- **Wave 16 (`TKT-742-20`)**: `DONE` & merged (benchmarked `wgpu-dx12` `445.82 MB` / `wgpu-gl` `166.52 MB` / `wgpu-vulkan` `125.22 MB` vs `tiny-skia` `26.96 MB` and kept `tiny-skia` at `opt-level = 3`, eliminated full-window CPU gradients & Gaussian blur shadows, shrunk cached icon raster to `32x32` with `RwLock`, replaced `45ms` timer with on-demand display-VSync `window::frames()` + `150ms` cubic ease-out `SwitchAnim`, removed per-row Wordbook tooltips & unnecessary `on_scroll` rebuilds; `cargo test`: 159 `glossa-core` + 7 `src-tauri` + 31 `src-native` passed; `cargo clippy -- -D warnings`: 0 warnings; `vitest`: 49 passed; `glossa-native.exe` `8,338,432` B / `7.95 MiB`, live `WorkingSet64` `21,311,488` B / `20.32 MiB`, `PrivateMemorySize64` `9,846,784` B / `9.39 MiB`, `0` WebView2 processes).
- **Wave 15 (`TKT-742-19`)**: `DONE` & merged (switched double-scaled `svg`/`canvas` icons to `4x4` SSAA cached RGBA raster icons, eliminated dirty-rect alpha dimming via opaque shell + `transparent: false` + DWM `DWMWCP_ROUND`, added vector `ReturnArrow`, vertically centered pills/capsules, fixed nested Wordbook/Modal/Header click & focus grace bugs, visually verified 6 live `144 DPI` PNGs across Dark & Light; `cargo test`: 159 `glossa-core` + 7 `src-tauri` + 26 `src-native` passed; `cargo clippy -- -D warnings`: 0 warnings; `vitest`: 49 passed; `glossa-native.exe` `6,141,440` B / `5.86 MiB`, `WorkingSet64` `21,254,144` B / `20.27 MiB`, `PrivateMemorySize64` `10,596,352` B / `10.11 MiB`, `0` WebView2 processes).
- **Wave 14 (`TKT-742-18`)**: `DONE` & merged (`src-native/` pixel-faithful `WordbookView` with 25-item infinite scroll + skeletons + multi-select bulk delete + confirmation modal + `SettingsView` with 6 Raycast groups and zero edition switcher; `cargo test`: 159 `glossa-core` + 7 `src-tauri` + 25 `src-native` passed; `cargo clippy -- -D warnings`: 0 warnings across all 3 crates; `vitest`: 49 passed; release binaries built independently on `main`: `glossa-native.exe` `5,601,792` bytes / `5.34 MiB` and `glossa.exe` `7,671,296` bytes / `7.32 MiB`; live 4s `glossa-native.exe` runtime check: `WorkingSet64` `25,616,384` bytes / `24.43 MiB`, `PrivateMemorySize64` `10,321,920` bytes / `9.84 MiB`, `0` WebView2 child processes).
- **Wave 13 (`TKT-742-17`)**: `DONE` & merged (`src-native/` Raycast components, Split Card with overlapping Swap disc, floating Clear/Speaker, dynamic scroll fades without phantom top fade, 45ms shimmer, auto-detect EN/ID, sub-selection save, compact Quick Actions resize, 3-icon footer bar, `StatusNoticeView`, Win32 edge resize; `cargo test`: 159 `glossa-core` + 7 `src-tauri` + 14 `src-native` passed; `cargo clippy -- -D warnings`: 0 warnings; `vitest`: 49 passed; `src/` & `src-tauri/` untouched).
- **Wave 12 (`TKT-742-16`)**: `DONE` & merged (`glossa-core` extracted cleanly; `cargo test`: 159 `glossa-core` + 7 `src-tauri` + 10 `src-native` passed; `cargo clippy -- -D warnings`: 0 warnings across all 3 crates; `npm run typecheck`: 0 errors; `npm run test`: 49 passed across 5 files; `npm run build`: PASS; strictly separate standalone `src-native/` edition with zero Settings toggle).
- **Wave 11 (`TKT-742-15`)**: `DONE` & merged (`npm run typecheck`: 0 errors; `npm run test`: 49 passed across 5 files; `npm run build`: PASS; `cargo test`: 166 passed; `cargo clippy -- -D warnings`: 0 warnings; live Orca Browser QA verified UI, Clear button & `0` console errors; `glossa.exe` `7,680,000` bytes / `7.32 MiB` and `Glossa_0.1.0_x64-setup.exe` `2,760,570` bytes / `2.63 MiB`).
- **Wave 10 (`TKT-742-14`)**: `DONE` & merged (`npm run typecheck`: 0 errors; `npm run test`: 47 passed across 5 files; `npm run build`: PASS; `cargo test`: 161 passed; `cargo clippy -- -D warnings`: 0 warnings; live Orca Browser QA verified `--fade-start: 0px` at `scrollTop === 0`, Clear button, collapsed default Quick Actions, and Wordbook zero-pagination list with `0` console errors; `glossa.exe` `7,672,320` bytes / `7.32 MiB` and `Glossa_0.1.0_x64-setup.exe` `2,755,546` bytes / `2.63 MiB`).
- **Wave 9 (`TKT-742-13`)**: `DONE` & merged (`npm run typecheck`: 0 errors; `npm run test`: 44 passed across 5 files; `npm run build`: PASS; `cargo test`: 160 passed; `cargo clippy -- -D warnings`: 0 warnings; live Orca Browser QA verified `"Hide Window"` tooltip and single-path `<path d="M3.25 8h9.5" />` minimize bar centered next to Settings with `0` console errors; `glossa.exe` `7,668,224` bytes and `Glossa_0.1.0_x64-setup.exe` `2,755,075` bytes / `2.63 MiB`).
- **Wave 8 (`TKT-742-12`)**: `DONE` & merged (`npm run test`: 44 passed across 5 files; `cargo test`: 160 passed; `cargo clippy -- -D warnings`: 0 warnings; live Orca Browser QA verified `"Hide Window"` tooltip, 3-path arrow-down hide icon, Pin toggle `aria-pressed`, and `0` console errors; `glossa.exe` `7,668,224` bytes / `7.31 MiB` and `Glossa_0.1.0_x64-setup.exe` `2,755,682` bytes / `2.63 MiB`).
- **Wave 7 (`TKT-742-11`)**: `DONE` & merged (`npm run test`: 44 passed across 5 files; `cargo test`: 153 passed; `cargo clippy -- -D warnings`: 0 warnings; live Orca Browser QA verified Compact Mode / Show Quick Actions state, 1px bottom border clearance, auto-detect EN/ID + Casual/Formal styling, Wordbook delete confirmation modal & bulk delete, and clean Settings header without watermark badge; `glossa.exe` `7,648,768` bytes / `7.29 MiB` and `Glossa_0.1.0_x64-setup.exe` `2,748,291` bytes / `2.62 MiB`).
- **Wave 6 (`TKT-742-10`)**: `DONE` & merged (`npm run test`: 41 passed across 5 files; `cargo test`: 134 passed; `cargo clippy -- -D warnings`: 0 warnings; live Orca Browser QA verified across `500x340`, `540x400`, `680x488`, `1080x820` + Wordbook/Settings/Translate/Swap/Tooltip flows with `0` console errors; `glossa.exe` `7,616,000` bytes / `7.26 MiB` and `Glossa_0.1.0_x64-setup.exe` `2,734,534` bytes / `2.61 MiB`).
- **Wave 5 (`TKT-742-09`)**: `DONE` & merged (`npm run test`: 39 passed across 5 files; `cargo test`: 125 passed; `cargo clippy -- -D warnings`: 0 warnings; `glossa.exe` `7,609,856` bytes / `7.26 MiB` and `Glossa_0.1.0_x64-setup.exe` `2,735,091` bytes / `2.61 MiB`).

- **Wave 1 (`TKT-742-01`)**: `DONE` & merged (`7aad36e`).
- **Wave 2 (`TKT-742-02`, `03`, `04`, `05`)**: `DONE` & merged (`eae4aa3`, `cargo test`: 115 passed).
- **Wave 3 (`TKT-742-06`, `07`)**: `DONE` & merged (`a8aaa3f`, `npm run test`: 31 passed).
- **Wave 4 (`TKT-742-08`)**: `DONE` & merged to `main` (`npm run test`: 36 passed across 5 files; `cargo test`: 123 passed; `cargo clippy -- -D warnings`: 0 warnings). Release outputs built cleanly: `src-tauri/target/release/glossa.exe` (`7,600,640` bytes / `7.25 MiB`) and `src-tauri/target/release/bundle/nsis/Glossa_0.1.0_x64-setup.exe` (`2,726,153` bytes / `2.60 MiB`).

---

## 6. Reference Artifacts Locked Before Execution

- UI Interactive Prototype: [design-refs/popup_ui_prototype.html](../design-refs/popup_ui_prototype.html)
- Design System & CSS Spec: [design-refs/DESIGN.md](../design-refs/DESIGN.md)
- System Design, Code Contracts & Sequence Diagrams: [design-refs/ARCHITECTURE.md](../design-refs/ARCHITECTURE.md)
- Brand Mark SVG (Folded Monolith G): [design-refs/glossa-logo.svg](../design-refs/glossa-logo.svg)
