//! Window state, pin, compact mode, and Edge Dock commands.

use tauri::{AppHandle, Manager, State};

use gliss_core::config::EdgeDockConfig;
use gliss_core::ipc::{AppState, GlissError};

use super::run_blocking;

#[tauri::command]
pub fn get_edge_dock_state(state: State<'_, AppState>) -> EdgeDockConfig {
    state.config_snapshot().edge_dock
}

#[tauri::command]
pub async fn set_edge_dock_state(app: AppHandle, cfg: EdgeDockConfig) -> Result<(), GlissError> {
    run_blocking("set_edge_dock_state", move || {
        let state = app.state::<AppState>();
        let saved = state.update_edge_dock(&cfg)?;
        state.notify_edge_dock_updated(&saved);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn set_window_pinned(state: State<'_, AppState>, pinned: bool) {
    state.set_pinned(pinned);
    state.notify_pinned_changed(pinned);
}

#[tauri::command]
pub fn set_window_compact_mode(state: State<'_, AppState>, compact: bool) {
    state.notify_set_compact_mode(compact);
}

#[tauri::command]
pub fn minimize_to_edge_dock(state: State<'_, AppState>) {
    state.notify_minimize_to_edge_dock();
}
