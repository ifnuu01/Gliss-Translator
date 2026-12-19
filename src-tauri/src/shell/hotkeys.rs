//! Win32 global hotkeys, Edge Dock, Z-Order Keeper, and dedicated platform message loop.

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use tauri::{Emitter, Manager};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PeekMessageW,
    TranslateMessage, MSG, PM_REMOVE, WM_HOTKEY,
};

use gliss_core::config::{parse_shortcut, ParsedShortcut, ShortcutConfig};
use gliss_core::ipc::{AppState, ErrorCode};
use gliss_core::platform::edge_dock::{EdgeDock, EdgeDockEvent};
use gliss_core::platform::extractor::extract_selected_text;
use gliss_core::platform::window_shell::AnchorTrigger;
use gliss_core::platform::z_order_keeper::ZOrderKeeper;

use super::runtime::ShellRuntime;
use super::{PlatformCommand, EVENT_CONFIG_UPDATED, WM_PLATFORM_COMMAND};

const HOTKEY_TRANSLATE_SELECTION: i32 = 1;
const HOTKEY_OPEN_WORDBOOK: i32 = 2;
const HOTKEY_SNAP_OCR: i32 = 3;

fn to_win32_hotkey(parsed: &ParsedShortcut) -> (HOT_KEY_MODIFIERS, u32) {
    let mut mods = MOD_NOREPEAT;
    if parsed.ctrl {
        mods |= MOD_CONTROL;
    }
    if parsed.alt {
        mods |= MOD_ALT;
    }
    if parsed.shift {
        mods |= MOD_SHIFT;
    }
    if parsed.win {
        mods |= MOD_WIN;
    }
    (mods, parsed.vk)
}

struct RegisteredHotkeySlot {
    spec: String,
    guard: Option<OwnedHotKey>,
}

fn register_hotkey_slot(
    id: i32,
    action_label: &str,
    spec: &str,
    fallback_spec: Option<&str>,
    runtime: &ShellRuntime,
) -> RegisteredHotkeySlot {
    match parse_shortcut(spec) {
        Ok(parsed) => {
            let (mods, vk) = to_win32_hotkey(&parsed);
            match OwnedHotKey::register(id, mods, vk) {
                Ok(guard) => {
                    return RegisteredHotkeySlot {
                        spec: parsed.canonical_label(),
                        guard: Some(guard),
                    };
                }
                Err(reason) => {
                    runtime.emit_status_warning(format!(
                        "Global shortcut {action_label} ({}) is already in use by another application ({reason}).",
                        parsed.canonical_label()
                    ));
                }
            }
        }
        Err(reason) => {
            runtime.emit_status_warning(format!(
                "Invalid global shortcut for {action_label}: {reason}"
            ));
        }
    }

    if let Some(prev) = fallback_spec {
        if prev != spec {
            if let Ok(parsed_prev) = parse_shortcut(prev) {
                let (mods, vk) = to_win32_hotkey(&parsed_prev);
                if let Ok(guard) = OwnedHotKey::register(id, mods, vk) {
                    return RegisteredHotkeySlot {
                        spec: parsed_prev.canonical_label(),
                        guard: Some(guard),
                    };
                }
            }
        }
    }

    RegisteredHotkeySlot {
        spec: spec.to_owned(),
        guard: None,
    }
}

fn register_all_hotkeys(
    shortcuts: &ShortcutConfig,
    previous: Option<&[RegisteredHotkeySlot; 3]>,
    runtime: &ShellRuntime,
) -> [RegisteredHotkeySlot; 3] {
    [
        register_hotkey_slot(
            HOTKEY_TRANSLATE_SELECTION,
            "Translate Selection",
            &shortcuts.translate_selection,
            previous.map(|p| p[0].spec.as_str()),
            runtime,
        ),
        register_hotkey_slot(
            HOTKEY_OPEN_WORDBOOK,
            "Open Wordbook",
            &shortcuts.open_wordbook,
            previous.map(|p| p[1].spec.as_str()),
            runtime,
        ),
        register_hotkey_slot(
            HOTKEY_SNAP_OCR,
            "Snap OCR",
            &shortcuts.snap_ocr,
            previous.map(|p| p[2].spec.as_str()),
            runtime,
        ),
    ]
}

/// RAII registration guard that unregisters a Win32 global hotkey on drop.
struct OwnedHotKey {
    id: i32,
}

impl OwnedHotKey {
    fn register(id: i32, modifiers: HOT_KEY_MODIFIERS, vk: u32) -> Result<Self, String> {
        // SAFETY: Registers a thread-level hotkey without hooks (`hwnd = None` posts `WM_HOTKEY`).
        unsafe { RegisterHotKey(None, id, modifiers, vk) }
            .map(|()| Self { id })
            .map_err(|err| format!("Hotkey registration failed: {err}"))
    }
}

impl Drop for OwnedHotKey {
    fn drop(&mut self) {
        // SAFETY: Unregisters hotkey owned by this thread.
        unsafe {
            let _ = UnregisterHotKey(None, self.id);
        }
    }
}

pub(crate) fn should_reposition_on_view_switch(already_visible: bool) -> bool {
    !already_visible
}

pub(crate) fn should_toggle_hide_on_translate_hotkey(
    window_visible: bool,
    own_foreground: bool,
) -> bool {
    window_visible && own_foreground
}

pub(crate) fn is_foreground_own_process() -> bool {
    // SAFETY: Read-only Win32 foreground HWND + PID comparison; never reads process names.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return false;
    }
    let mut fg_pid = 0u32;
    // SAFETY: Writes foreground process PID into stack variable.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
    }
    if fg_pid == 0 {
        return false;
    }
    // SAFETY: Read-only current PID query.
    let own_pid = unsafe { GetCurrentProcessId() };
    fg_pid == own_pid
}

fn reregister_hotkeys(
    owned_hotkeys: &mut [RegisteredHotkeySlot; 3],
    next_shortcuts: &ShortcutConfig,
    runtime: &ShellRuntime,
) {
    let prev_specs = [
        owned_hotkeys[0].spec.clone(),
        owned_hotkeys[1].spec.clone(),
        owned_hotkeys[2].spec.clone(),
    ];
    // Release prior registrations before claiming updated keys.
    for slot in owned_hotkeys.iter_mut() {
        slot.guard.take();
    }
    let prev_refs = [
        RegisteredHotkeySlot {
            spec: prev_specs[0].clone(),
            guard: None,
        },
        RegisteredHotkeySlot {
            spec: prev_specs[1].clone(),
            guard: None,
        },
        RegisteredHotkeySlot {
            spec: prev_specs[2].clone(),
            guard: None,
        },
    ];
    *owned_hotkeys = register_all_hotkeys(next_shortcuts, Some(&prev_refs), runtime);
}

fn trigger_translate_selection_hotkey(runtime: &Arc<ShellRuntime>) {
    if should_toggle_hide_on_translate_hotkey(
        runtime.is_main_window_visible(),
        is_foreground_own_process(),
    ) {
        runtime.hide_explicit();
        return;
    }
    let rt = Arc::clone(runtime);
    thread::spawn(move || {
        let cursor = ShellRuntime::current_cursor();
        let trigger = AnchorTrigger::Cursor { cursor };
        match extract_selected_text(true) {
            Ok(text) => rt.open_translate_view(trigger, Some(text), false),
            Err(err) if err.code == ErrorCode::ElevatedWindowRestricted => {
                rt.open_elevated_notice(trigger);
            }
            Err(_) => {
                rt.open_translate_view(trigger, None, false);
            }
        }
    });
}

fn trigger_snap_ocr_hotkey(runtime: &Arc<ShellRuntime>) {
    let rt = Arc::clone(runtime);
    thread::spawn(move || {
        let cursor = ShellRuntime::current_cursor();
        let trigger = AnchorTrigger::Cursor { cursor };
        let ocr_lang = rt.app().state::<AppState>().config_snapshot().ocr_language;
        match crate::platform::ocr_win::trigger_snap_ocr_with_lang(Some(&ocr_lang)) {
            Ok(text) => rt.open_translate_view(trigger, Some(text), false),
            Err(err) if err.code == ErrorCode::OcrCancelled => {}
            Err(err) => rt.emit_status_warning(err.message),
        }
    });
}

/// Spawns the dedicated Win32 thread that owns global hotkeys, Edge Dock, and Z-Order Keeper.
pub(crate) fn spawn_platform_shell_thread(runtime: &Arc<ShellRuntime>) {
    let rt = Arc::clone(runtime);
    let initial_snapshot = runtime.app().state::<AppState>().config_snapshot();
    let initial_dock = initial_snapshot.edge_dock;
    let initial_shortcuts = initial_snapshot.shortcuts;
    let (cmd_tx, cmd_rx) = mpsc::channel::<PlatformCommand>();
    runtime.set_platform_tx(cmd_tx);

    if let Ok(handle) = thread::Builder::new()
        .name("gliss-platform-shell".to_owned())
        .spawn(move || {
            // SAFETY: Queries current thread ID so shutdown/config updates can post messages.
            let tid = unsafe { GetCurrentThreadId() };
            rt.set_platform_tid(tid);

            let mut init_msg = MSG::default();
            // SAFETY: Ensures the Win32 thread message queue exists before registering hooks/hotkeys.
            let _ = unsafe { PeekMessageW(&mut init_msg, None, 0, 0, PM_REMOVE) };

            let mut owned_hotkeys: [RegisteredHotkeySlot; 3] =
                register_all_hotkeys(&initial_shortcuts, None, &rt);

            let dock_runtime = Arc::clone(&rt);
            let dock = match EdgeDock::create(initial_dock, move |event| match event {
                EdgeDockEvent::TogglePopup { side, dock_rect } => {
                    dock_runtime.set_last_dock_rect(dock_rect);
                    dock_runtime.handle_toggle(AnchorTrigger::EdgeDock { side, dock_rect });
                }
                EdgeDockEvent::PositionChanged { side, y_ratio } => {
                    let state = dock_runtime.app().state::<AppState>();
                    let mut next = state.config_snapshot().edge_dock;
                    next.side = side;
                    next.y_ratio = y_ratio;
                    if state.update_edge_dock(&next).is_ok() {
                        let _ = dock_runtime
                            .app()
                            .emit(EVENT_CONFIG_UPDATED, state.config_snapshot());
                    }
                }
            }) {
                Ok(dock) => {
                    if let Some(rect) = dock.current_rect() {
                        rt.set_last_dock_rect(rect);
                    }
                    Some(dock)
                }
                Err(err) => {
                    rt.emit_status_warning(format!("Could not initialize Edge Dock: {err}"));
                    None
                }
            };

            let _z_keeper = dock
                .as_ref()
                .and_then(|d| match ZOrderKeeper::start(d.hwnd()) {
                    Ok(keeper) => Some(keeper),
                    Err(err) => {
                        rt.emit_status_warning(format!(
                            "Edge Dock Z-Order Keeper could not start: {err}"
                        ));
                        None
                    }
                });

            let mut msg = MSG::default();
            // SAFETY: Standard Win32 thread message loop.
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                match msg.message {
                    WM_HOTKEY => match msg.wParam.0 as i32 {
                        HOTKEY_TRANSLATE_SELECTION => {
                            trigger_translate_selection_hotkey(&rt);
                        }
                        HOTKEY_OPEN_WORDBOOK => {
                            let trigger = rt.preferred_dock_trigger();
                            rt.open_wordbook_view(trigger);
                        }
                        HOTKEY_SNAP_OCR => {
                            trigger_snap_ocr_hotkey(&rt);
                        }
                        _ => {}
                    },
                    WM_PLATFORM_COMMAND => {
                        let mut should_exit = false;
                        while let Ok(cmd) = cmd_rx.try_recv() {
                            match cmd {
                                PlatformCommand::UpdateEdgeDock(cfg) => {
                                    if let Some(ref d) = dock {
                                        d.update_config(&cfg);
                                        if let Some(rect) = d.current_rect() {
                                            rt.set_last_dock_rect(rect);
                                        }
                                    }
                                }
                                PlatformCommand::UpdateShortcuts(next_shortcuts) => {
                                    reregister_hotkeys(&mut owned_hotkeys, &next_shortcuts, &rt);
                                }
                                PlatformCommand::Shutdown => {
                                    should_exit = true;
                                }
                            }
                        }
                        if should_exit {
                            break;
                        }
                    }
                    _ => {
                        // SAFETY: Dispatches messages to EdgeDock window procedure.
                        unsafe {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }

            // Explicit RAII teardown order: unhook ZOrderKeeper, destroy EdgeDock, unregister hotkeys.
            drop(_z_keeper);
            drop(dock);
            drop(owned_hotkeys);
        })
    {
        runtime.push_thread(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_helpers_switch_views_in_place_and_toggle_hide_when_focused() {
        assert!(should_reposition_on_view_switch(false));
        assert!(!should_reposition_on_view_switch(true));

        assert!(!should_toggle_hide_on_translate_hotkey(false, false));
        assert!(!should_toggle_hide_on_translate_hotkey(false, true));
        assert!(!should_toggle_hide_on_translate_hotkey(true, false));
        assert!(should_toggle_hide_on_translate_hotkey(true, true));
    }
}
