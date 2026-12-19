//! System tray menu builder and event routing.

use std::sync::Arc;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use super::runtime::ShellRuntime;

const TRAY_ICON_ID: &str = "gliss-tray";

const MENU_OPEN_TRANSLATE: &str = "open-translate";
const MENU_OPEN_WORDBOOK: &str = "open-wordbook";
const MENU_TOGGLE_EDGE_DOC: &str = "toggle-edge-dock";
const MENU_SETTINGS: &str = "open-settings";
const MENU_CHECK_UPDATES: &str = "check-updates";
const MENU_QUIT: &str = "quit";

fn build_tray_menu(app: &tauri::App) -> tauri::Result<Menu<tauri::Wry>> {
    let open_translate = MenuItem::with_id(
        app,
        MENU_OPEN_TRANSLATE,
        "Open Translate",
        true,
        None::<&str>,
    )?;
    let open_wordbook =
        MenuItem::with_id(app, MENU_OPEN_WORDBOOK, "Open Wordbook", true, None::<&str>)?;
    let toggle_dock = MenuItem::with_id(
        app,
        MENU_TOGGLE_EDGE_DOC,
        "Toggle Edge Dock",
        true,
        None::<&str>,
    )?;
    let open_settings = MenuItem::with_id(app, MENU_SETTINGS, "Settings", true, None::<&str>)?;
    let check_updates = MenuItem::with_id(
        app,
        MENU_CHECK_UPDATES,
        "Check for Updates...",
        true,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;

    Menu::with_items(
        app,
        &[
            &open_translate,
            &open_wordbook,
            &toggle_dock,
            &open_settings,
            &check_updates,
            &separator,
            &quit,
        ],
    )
}

fn handle_tray_menu_action(runtime: &Arc<ShellRuntime>, menu_id: &str) {
    match menu_id {
        MENU_OPEN_TRANSLATE => {
            let trigger = runtime.preferred_dock_trigger();
            runtime.open_translate_view(trigger, None, false);
        }
        MENU_OPEN_WORDBOOK => {
            let trigger = runtime.preferred_dock_trigger();
            runtime.open_wordbook_view(trigger);
        }
        MENU_TOGGLE_EDGE_DOC => {
            runtime.toggle_edge_dock_enabled();
        }
        MENU_SETTINGS => {
            let trigger = runtime.preferred_dock_trigger();
            runtime.open_settings_view(trigger);
        }
        MENU_CHECK_UPDATES => {
            let trigger = runtime.preferred_dock_trigger();
            runtime.open_check_updates_view(trigger);
        }
        MENU_QUIT => {
            runtime.shutdown();
            runtime.app().exit(0);
        }
        _ => {}
    }
}

/// Attaches the tray menu and click handlers to the configured system tray icon.
pub(crate) fn setup_system_tray(
    app: &tauri::App,
    runtime: &Arc<ShellRuntime>,
) -> tauri::Result<()> {
    let menu = build_tray_menu(app)?;
    let rt_menu = Arc::clone(runtime);
    let rt_click = Arc::clone(runtime);

    if let Some(tray) = app.tray_by_id(TRAY_ICON_ID) {
        tray.set_menu(Some(menu))?;
        tray.set_show_menu_on_left_click(false)?;
        tray.on_menu_event(move |_app, event| {
            handle_tray_menu_action(&rt_menu, event.id().as_ref());
        });
        tray.on_tray_icon_event(move |_tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let trigger = rt_click.preferred_dock_trigger();
                rt_click.handle_toggle(trigger);
            }
        });
    } else {
        let mut builder = TrayIconBuilder::with_id(TRAY_ICON_ID)
            .menu(&menu)
            .show_menu_on_left_click(false)
            .tooltip("Gliss");
        if let Some(icon) = app.default_window_icon().cloned() {
            builder = builder.icon(icon);
        }
        builder
            .on_menu_event(move |_app, event| {
                handle_tray_menu_action(&rt_menu, event.id().as_ref());
            })
            .on_tray_icon_event(move |_tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let trigger = rt_click.preferred_dock_trigger();
                    rt_click.handle_toggle(trigger);
                }
            })
            .build(app)?;
    }

    Ok(())
}
