//! Gliss Tauri desktop application entry point, plugins, managed state, and lifecycle.

mod commands;
mod platform;
mod shell;

use std::sync::{Arc, Mutex, PoisonError};

use tauri::{Manager, WindowEvent};

use gliss_core::config::ThemeMode;
use gliss_core::ipc::{AppState, PlatformBridge};
use gliss_core::platform::window_shell::DwmShellStyle;

use crate::platform::window_shell::apply_dwm_to_webview_window;
use crate::shell::runtime::ShellRuntime;
use crate::shell::tray::setup_system_tray;
use crate::shell::MAIN_WINDOW_LABEL;

fn resolve_log_dir_from(app_data: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    let base = app_data?;
    if base.is_empty() {
        return None;
    }
    Some(
        std::path::PathBuf::from(base)
            .join(gliss_core::config::CONFIG_DIR_NAME)
            .join("logs"),
    )
}

fn try_build_daily_file_appender(
    log_dir: &std::path::Path,
) -> Option<tracing_appender::rolling::RollingFileAppender> {
    std::fs::create_dir_all(log_dir).ok()?;
    tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("gliss")
        .filename_suffix("log")
        .build(log_dir)
        .ok()
}

fn init_tracing() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let appender = resolve_log_dir_from(std::env::var_os("APPDATA"))
        .and_then(|dir| try_build_daily_file_appender(&dir));

    if let Some(file_appender) = appender {
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
        let _ = tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_ansi(false)
            .with_writer(non_blocking)
            .try_init();
        return Some(guard);
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_writer(std::io::stderr)
        .try_init();
    None
}

#[allow(
    clippy::expect_used,
    reason = "the app cannot run without the Tauri runtime"
)]
pub fn run() {
    let _tracing_guard = init_tracing();

    let app_state = match AppState::try_from_env() {
        Ok(state) => state,
        Err(err) => {
            tracing::error!(error = %err, "Gliss failed to initialize AppState");
            return;
        }
    };

    let runtime_holder: Arc<Mutex<Option<Arc<ShellRuntime>>>> = Arc::new(Mutex::new(None));
    let runtime_for_single_instance = Arc::clone(&runtime_holder);
    let runtime_for_setup = Arc::clone(&runtime_holder);
    let runtime_for_events = Arc::clone(&runtime_holder);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(
            move |app, _args, _cwd| {
                if let Some(runtime) = runtime_for_single_instance
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                {
                    let trigger = runtime.preferred_dock_trigger();
                    runtime.show_explicit(trigger);
                } else if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                    let _ = window.unminimize();
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            },
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(app_state)
        .setup(move |app| {
            let runtime = ShellRuntime::new(app.handle().clone());
            *runtime_for_setup
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&runtime));

            let app_state = app.state::<AppState>();
            app_state.attach_bridge(Arc::clone(&runtime) as Arc<dyn PlatformBridge>);

            // Apply frameless transparent DWM shell styling while keeping the window hidden.
            if let Some(main_win) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                let theme = app_state.config_snapshot().theme;
                let style = DwmShellStyle {
                    dark_mode: theme == ThemeMode::Dark,
                    ..Default::default()
                };
                let _ = apply_dwm_to_webview_window(&main_win, style);
                let _ = main_win.hide();
            }

            setup_system_tray(app, &runtime)?;
            runtime.start_background_services();
            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() != MAIN_WINDOW_LABEL {
                return;
            }
            let rt_opt = runtime_for_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let Some(runtime) = rt_opt else {
                return;
            };

            match event {
                WindowEvent::Focused(false) => runtime.handle_blur(),
                WindowEvent::Moved(pos) => runtime.handle_window_moved(*pos),
                WindowEvent::CloseRequested { api, .. } => {
                    // Keep Gliss resident in System Tray + Edge Dock until explicit Quit.
                    api.prevent_close();
                    runtime.hide_explicit();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::translate::translate_text,
            commands::translate::inspect_word,
            commands::translate::cancel_translation,
            commands::translate::copy_clean_text,
            commands::translate::trigger_snap_ocr,
            commands::translate::list_ocr_languages,
            commands::wordbook::save_word,
            commands::wordbook::query_wordbook,
            commands::wordbook::list_wordbook_languages,
            commands::wordbook::update_word_notes,
            commands::wordbook::get_study_pulse,
            commands::wordbook::export_wordbook_tsv,
            commands::wordbook::export_wordbook_json,
            commands::wordbook::import_wordbook_json,
            commands::wordbook::delete_word,
            commands::wordbook::bulk_delete_words,
            commands::wordbook::get_due_review_cards,
            commands::wordbook::submit_word_review,
            commands::window::get_edge_dock_state,
            commands::window::set_edge_dock_state,
            commands::window::set_window_pinned,
            commands::window::set_window_compact_mode,
            commands::window::minimize_to_edge_dock,
            commands::config::get_config,
            commands::config::save_config,
            commands::config::patch_translate_preferences,
            commands::config::set_api_key,
            commands::config::clear_api_key,
            commands::config::test_ai_provider,
            commands::config::list_provider_models,
        ])
        .build(tauri::generate_context!())
        .expect("Gliss failed to build the Tauri application")
        .run(move |_app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                if let Some(runtime) = runtime_holder
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                {
                    runtime.shutdown();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracing_log_dir_resolves_appdata_gliss_logs_and_fails_gracefully() {
        assert_eq!(resolve_log_dir_from(None), None);
        assert_eq!(resolve_log_dir_from(Some(std::ffi::OsString::new())), None);

        let base = std::ffi::OsString::from("C:\\Users\\demo\\AppData\\Roaming");
        assert_eq!(
            resolve_log_dir_from(Some(base)),
            Some(
                std::path::PathBuf::from("C:\\Users\\demo\\AppData\\Roaming")
                    .join("Gliss")
                    .join("logs")
            )
        );

        let blocker =
            std::env::temp_dir().join(format!("gliss-tracing-test-{}-blocker", std::process::id()));
        let _ = std::fs::write(&blocker, b"not a directory");
        assert!(try_build_daily_file_appender(&blocker.join("logs")).is_none());
        let _ = std::fs::remove_file(&blocker);
    }
}
