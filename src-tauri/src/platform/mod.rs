#![allow(dead_code)] // Wired into ipc.rs/main.rs in TKT-742-08

//! Windows platform layer (Win32 + WinRT).
//!
//! Modules:
//! - `extractor`: UIPI elevation check, `IUIAutomationTextPattern` reader, zero-history clipboard fallback, and clean text copy.
//! - `selection_hook`: out-of-context `SetWinEventHook` selection watcher with 80ms debounce and I-beam verification.
//! - `mini_capsule`: native `WS_EX_LAYERED` Selection Mini-Capsule with Direct2D Smoked Glass rendering.

pub mod extractor;
pub mod mini_capsule;
pub mod selection_hook;
