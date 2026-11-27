#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08

//! Windows platform layer (Win32 + WinRT).
//!
//! Modules:
//! - `extractor`: UIPI elevation check, `IUIAutomationTextPattern` reader, zero-history clipboard fallback, and clean text copy.
//! - `selection_hook`: out-of-context `SetWinEventHook` selection watcher with 80ms debounce and I-beam verification.
//! - `mini_capsule`: native `WS_EX_LAYERED` Selection Mini-Capsule with Direct2D Smoked Glass rendering.
//! - `edge_dock`: native `WS_EX_LAYERED` Magnetic Edge Dock with drag morphing, magnetic snap, and Idle Edge Peek.
//! - `z_order_keeper`: `EVENT_SYSTEM_FOREGROUND` topmost re-assertion guard.
//! - `window_shell`: DWM rounded/acrylic styling, deterministic Pop-up anchoring, blur guard, and WebView2 `TrySuspend`.
//! - `ocr_win` (Wave 4 / TKT-742-08): offline `Windows.Media.Ocr` Snap OCR.

pub mod edge_dock;
pub mod extractor;
pub mod mini_capsule;
pub mod selection_hook;
pub mod window_shell;
pub mod z_order_keeper;
