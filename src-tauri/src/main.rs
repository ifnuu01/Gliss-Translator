// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod ipc;
mod platform;
mod translator;
mod wordbook;

fn main() {
    tauri::Builder::default()
        .manage(ipc::AppState::from_env())
        .invoke_handler(tauri::generate_handler![
            ipc::translate_text,
            ipc::cancel_translation,
            ipc::copy_clean_text,
            ipc::save_word,
            ipc::query_wordbook,
            ipc::delete_word,
            ipc::get_edge_dock_state,
            ipc::set_edge_dock_state,
            ipc::set_window_pinned,
            ipc::minimize_to_edge_dock,
            ipc::trigger_snap_ocr,
            ipc::get_config,
            ipc::save_config,
        ])
        .run(tauri::generate_context!())
        .expect("Glossa failed to start the Tauri runtime");
}
