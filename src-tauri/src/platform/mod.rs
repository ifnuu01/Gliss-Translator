#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08

//! Windows platform layer (Win32 + WinRT).
//!
//! Reserved for Wave 2 and Wave 4 tickets:
//! - TKT-742-04: zero-history text extractor, `SetWinEventHook` selection hook, Selection Mini-Capsule.
//! - TKT-742-05: Magnetic Edge Dock layered window, Z-Order Keeper, window shell anchoring.
//! - TKT-742-08: offline `Windows.Media.Ocr` Snap OCR.

pub mod edge_dock;
pub mod window_shell;
pub mod z_order_keeper;
