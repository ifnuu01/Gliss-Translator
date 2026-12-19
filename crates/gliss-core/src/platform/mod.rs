//! Windows platform layer (Win32 + WinRT).
//!
//! Modules:
//! - `autostart`: Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` autostart registry helpers.
//! - `extractor`: UIPI elevation check, `IUIAutomationTextPattern` reader, zero-history clipboard fallback, and clean text copy.
//! - `selection_hook`: out-of-context `SetWinEventHook` selection watcher with 80ms debounce and I-beam verification.
//! - `mini_capsule`: native `WS_EX_LAYERED` Selection Mini-Capsule with Direct2D Smoked Glass rendering.
//! - `edge_dock`: native `WS_EX_LAYERED` Magnetic Edge Dock with drag morphing, magnetic snap, and Idle Edge Peek.
//! - `z_order_keeper`: `EVENT_SYSTEM_FOREGROUND` topmost re-assertion guard.
//! - `window_shell`: DWM rounded/acrylic styling, deterministic Pop-up anchoring, blur guard, and coordinator state.
//! - `ocr_win`: DPI-aware desktop selection overlay and offline `Windows.Media.Ocr` Snap OCR.

pub mod autostart;
pub mod edge_dock;
pub mod extractor;
pub mod mini_capsule;
pub mod ocr_win;
pub mod selection_hook;
pub mod window_shell;
pub mod z_order_keeper;
