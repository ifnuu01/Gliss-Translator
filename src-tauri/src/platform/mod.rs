//! Windows platform layer re-exports plus Tauri-specific WebView2 shell helpers.

#[allow(unused_imports)]
pub use glossa_core::platform::{
    edge_dock, extractor, mini_capsule, ocr_win, selection_hook, z_order_keeper,
};

pub mod window_shell_tauri;

#[allow(dead_code)]
pub mod window_shell {
    #[allow(unused_imports)]
    pub use glossa_core::platform::window_shell::*;
    pub use super::window_shell_tauri::*;
}
