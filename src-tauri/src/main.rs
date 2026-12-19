// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ipc;
mod platform;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size, WindowEvent,
};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    PeekMessageW, PostThreadMessageW, TranslateMessage, MSG, PM_REMOVE, WM_HOTKEY, WM_QUIT,
    WM_USER,
};

use crate::platform::window_shell::{
    apply_dwm_to_webview_window, resume_webview, try_suspend_webview,
};
use gliss_core::config::{
    parse_shortcut, Direction, EdgeDockConfig, ParsedShortcut, ShortcutConfig, ThemeMode,
};
use gliss_core::ipc::{AppState, ErrorCode, PlatformBridge};
use gliss_core::platform::edge_dock::{EdgeDock, EdgeDockEvent};
use gliss_core::platform::extractor::extract_selected_text;
use gliss_core::platform::mini_capsule::{CapsuleAction, DismissReason, MiniCapsuleHandle};
use gliss_core::platform::selection_hook::{SelectionHookEvent, SelectionHookHandle};
use gliss_core::platform::window_shell::{
    compute_popup_anchor, monitor_metrics_for_point, scale_dip_px, AnchorTrigger, BlurAction,
    DwmShellStyle, PointPx, PopupAnchorRequest, RectPx, SizePx, ToggleAction, WindowCoordinator,
};
use gliss_core::platform::z_order_keeper::ZOrderKeeper;

const MAIN_WINDOW_LABEL: &str = "main";
const TRAY_ICON_ID: &str = "gliss-tray";

const MENU_OPEN_TRANSLATE: &str = "open-translate";
const MENU_OPEN_WORDBOOK: &str = "open-wordbook";
const MENU_TOGGLE_EDGE_DOC: &str = "toggle-edge-dock";
const MENU_SETTINGS: &str = "open-settings";
const MENU_CHECK_UPDATES: &str = "check-updates";
const MENU_QUIT: &str = "quit";

const EVENT_OPEN_TRANSLATE: &str = "gliss://open-translate";
const EVENT_OPEN_WORDBOOK: &str = "gliss://open-wordbook";
const EVENT_OPEN_SETTINGS: &str = "gliss://open-settings";
const EVENT_CHECK_UPDATES: &str = "gliss://check-updates";
const EVENT_ELEVATED_RESTRICTED: &str = "gliss://elevated-restricted";
const EVENT_WORD_SAVED: &str = "gliss://word-saved";
const EVENT_STATUS_WARNING: &str = "gliss://status-warning";
const EVENT_WINDOW_ANIMATE_IN: &str = "gliss://window-animate-in";
const EVENT_WINDOW_ANIMATE_OUT: &str = "gliss://window-animate-out";
const EVENT_CONFIG_UPDATED: &str = "gliss://config-updated";

const HOTKEY_TRANSLATE_SELECTION: i32 = 1;
const HOTKEY_OPEN_WORDBOOK: i32 = 2;
const HOTKEY_SNAP_OCR: i32 = 3;

const WM_PLATFORM_COMMAND: u32 = WM_USER + 101;
const IDLE_SUSPEND_POLL_SECS: u64 = 15;
const HIDE_ANIMATION_DELAY_MS: u64 = 130;

/// Advances the monotonic window-hide sequence counter and returns the new token.
///
/// Any show or newer hide bumps this counter, cancelling previously scheduled delayed hides.
fn bump_hide_seq(hide_seq: &AtomicU64) -> u64 {
    hide_seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
}

/// Returns `true` only when `expected_seq` is still the active hide sequence token.
fn should_commit_delayed_hide(hide_seq: &AtomicU64, expected_seq: u64) -> bool {
    hide_seq.load(Ordering::Acquire) == expected_seq
}

/// Computes the target physical window height and top Y coordinate when toggling Compact Mode.
///
/// - Entering compact mode (`compact == true`) shrinks the bottom edge upward by 148 DIP (min 340 DIP)
///   while keeping `current_y` fixed.
/// - Leaving compact mode (`compact == false`) expands downward by 148 DIP (clamped to `[488..820]` DIP),
///   shifting `new_y` upward only if expanding would overflow `work_area.bottom`.
pub fn compute_compact_window_height(
    current_h: i32,
    current_y: i32,
    work_area: RectPx,
    dpi: u32,
    compact: bool,
) -> (i32, i32) {
    let expanded_min_h = scale_dip_px(488, dpi);
    let compact_h = scale_dip_px(340, dpi);
    let max_h = scale_dip_px(820, dpi);
    let delta_h = scale_dip_px(148, dpi);

    if compact {
        let new_h = (current_h - delta_h).max(compact_h);
        (new_h, current_y)
    } else {
        let new_h = (current_h + delta_h).max(expanded_min_h).min(max_h);
        let new_y = if current_y + new_h > work_area.bottom {
            (work_area.bottom - new_h).max(work_area.top)
        } else {
            current_y
        };
        (new_h, new_y)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenTranslatePayload {
    text: Option<String>,
    direction: Option<Direction>,
    open_empty_notice: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusWarningPayload {
    message: String,
}

enum PlatformCommand {
    UpdateEdgeDock(EdgeDockConfig),
    UpdateShortcuts(ShortcutConfig),
    Shutdown,
}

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

/// Shared runtime controller coordinating the main WebView2 popup, Edge Dock, Selection Hook,
/// Mini-Capsule, Z-Order Keeper, global hotkeys, and 180s idle WebView2 suspend timer.
struct ShellRuntime {
    app: AppHandle,
    clock_start: Instant,
    coordinator: Arc<Mutex<WindowCoordinator>>,
    last_dock_rect: Mutex<Option<RectPx>>,
    platform_tid: Mutex<u32>,
    platform_tx: Mutex<Option<Sender<PlatformCommand>>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    selection_hook: Mutex<Option<SelectionHookHandle>>,
    mini_capsule: Mutex<Option<MiniCapsuleHandle>>,
    hide_seq: Arc<AtomicU64>,
    shutdown_flag: AtomicBool,
    shutdown_pair: (Mutex<bool>, Condvar),
}

fn should_reposition_on_view_switch(already_visible: bool) -> bool {
    !already_visible
}

fn should_toggle_hide_on_translate_hotkey(window_visible: bool, own_foreground: bool) -> bool {
    window_visible && own_foreground
}

fn is_foreground_own_process() -> bool {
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

fn is_main_window_visible_in(coordinator: &Mutex<WindowCoordinator>) -> bool {
    coordinator
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_visible()
}

impl ShellRuntime {
    fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            clock_start: Instant::now(),
            coordinator: Arc::new(Mutex::new(WindowCoordinator::new(0))),
            last_dock_rect: Mutex::new(None),
            platform_tid: Mutex::new(0),
            platform_tx: Mutex::new(None),
            threads: Mutex::new(Vec::new()),
            selection_hook: Mutex::new(None),
            mini_capsule: Mutex::new(None),
            hide_seq: Arc::new(AtomicU64::new(0)),
            shutdown_flag: AtomicBool::new(false),
            shutdown_pair: (Mutex::new(false), Condvar::new()),
        })
    }

    fn now_ms(&self) -> u64 {
        self.clock_start.elapsed().as_millis() as u64
    }

    fn current_cursor() -> PointPx {
        let mut pt = POINT::default();
        // SAFETY: Standard read-only Win32 cursor query.
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            PointPx::new(pt.x, pt.y)
        } else {
            PointPx::new(0, 0)
        }
    }

    fn preferred_dock_trigger(&self) -> AnchorTrigger {
        let dock_cfg = self.app.state::<AppState>().config_snapshot().edge_dock;
        if let Some(dock_rect) = *self
            .last_dock_rect
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return AnchorTrigger::EdgeDock {
                side: dock_cfg.side,
                dock_rect,
            };
        }
        AnchorTrigger::Cursor {
            cursor: Self::current_cursor(),
        }
    }

    fn run_on_main_window<F>(&self, task: F)
    where
        F: FnOnce(tauri::WebviewWindow) + Send + 'static,
    {
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                task(window);
            }
        });
    }

    fn position_and_show_main(&self, trigger: AnchorTrigger, needs_resume: bool) {
        // Cancel any in-flight delayed hide before presenting the window.
        let _ = bump_hide_seq(&self.hide_seq);
        let _ = self.app.emit(EVENT_WINDOW_ANIMATE_IN, ());

        let (pinned, pinned_origin) = {
            let guard = self
                .coordinator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (guard.is_pinned(), guard.pinned_origin())
        };

        self.run_on_main_window(move |window| {
            if needs_resume {
                let _ = resume_webview(&window);
            }

            let probe_point = match trigger {
                AnchorTrigger::EdgeDock { dock_rect, .. } => {
                    PointPx::new(dock_rect.center_x(), dock_rect.center_y())
                }
                AnchorTrigger::Selection { selection_rect } => {
                    PointPx::new(selection_rect.center_x(), selection_rect.center_y())
                }
                AnchorTrigger::Cursor { cursor } => cursor,
            };

            let popup_size = window
                .outer_size()
                .map(|sz| SizePx::new(sz.width as i32, sz.height as i32))
                .unwrap_or(SizePx::new(680, 340));

            if let Ok(metrics) = monitor_metrics_for_point(probe_point) {
                let origin = compute_popup_anchor(PopupAnchorRequest {
                    pinned,
                    pinned_origin,
                    trigger,
                    popup_size,
                    work_area: metrics.work_area,
                    dpi: metrics.dpi,
                });

                let _ = window.set_position(Position::Physical(PhysicalPosition::new(
                    origin.x, origin.y,
                )));
            }

            let _ = window.set_always_on_top(pinned);
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        });
    }

    fn begin_smooth_hide(&self) {
        let seq = bump_hide_seq(&self.hide_seq);
        let _ = self.app.emit(EVENT_WINDOW_ANIMATE_OUT, ());

        let app = self.app.clone();
        let hide_seq = Arc::clone(&self.hide_seq);
        let _ = thread::Builder::new()
            .name("gliss-smooth-hide".to_owned())
            .spawn(move || {
                thread::sleep(Duration::from_millis(HIDE_ANIMATION_DELAY_MS));
                if !should_commit_delayed_hide(&hide_seq, seq) {
                    return;
                }
                let app_for_main = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if should_commit_delayed_hide(&hide_seq, seq) {
                        if let Some(window) = app_for_main.get_webview_window(MAIN_WINDOW_LABEL) {
                            let _ = window.hide();
                        }
                    }
                });
            });
    }

    fn is_main_window_visible(&self) -> bool {
        is_main_window_visible_in(&self.coordinator)
    }

    fn show_explicit(&self, trigger: AnchorTrigger) {
        let needs_resume = {
            let mut guard = self
                .coordinator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            guard.on_explicit_show()
        };
        self.position_and_show_main(trigger, needs_resume);
    }

    fn hide_explicit(&self) {
        {
            let mut guard = self
                .coordinator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            guard.on_explicit_hide(self.now_ms());
        }
        self.begin_smooth_hide();
    }

    fn handle_toggle(&self, trigger: AnchorTrigger) {
        let action = {
            let mut guard = self
                .coordinator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            guard.on_toggle(self.now_ms())
        };
        match action {
            ToggleAction::Show { needs_resume } => {
                self.position_and_show_main(trigger, needs_resume);
            }
            ToggleAction::Hide => {
                self.begin_smooth_hide();
            }
            ToggleAction::SuppressRecentBlur => {}
        }
    }

    fn handle_blur(&self) {
        let action = {
            let mut guard = self
                .coordinator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            guard.on_blur(self.now_ms())
        };
        if action == BlurAction::Hide {
            self.begin_smooth_hide();
        }
    }

    fn handle_window_moved(&self, pos: PhysicalPosition<i32>) {
        let mut guard = self
            .coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.is_pinned() {
            guard.record_user_origin(PointPx::new(pos.x, pos.y));
        }
    }

    fn open_translate_view(
        &self,
        trigger: AnchorTrigger,
        text: Option<String>,
        open_empty_notice: bool,
    ) {
        self.show_explicit(trigger);
        let app = self.app.clone();
        self.run_on_main_window(move |_window| {
            let _ = app.emit(
                EVENT_OPEN_TRANSLATE,
                OpenTranslatePayload {
                    text,
                    direction: None,
                    open_empty_notice,
                },
            );
        });
    }

    fn open_wordbook_view(&self, trigger: AnchorTrigger) {
        if should_reposition_on_view_switch(self.is_main_window_visible()) {
            self.show_explicit(trigger);
        } else {
            let _ = bump_hide_seq(&self.hide_seq);
            self.run_on_main_window(|window| {
                let _ = window.set_focus();
            });
        }
        let _ = self.app.emit(EVENT_OPEN_WORDBOOK, ());
    }

    fn open_settings_view(&self, trigger: AnchorTrigger) {
        if should_reposition_on_view_switch(self.is_main_window_visible()) {
            self.show_explicit(trigger);
        } else {
            let _ = bump_hide_seq(&self.hide_seq);
            self.run_on_main_window(|window| {
                let _ = window.set_focus();
            });
        }
        let _ = self.app.emit(EVENT_OPEN_SETTINGS, ());
    }

    fn open_check_updates_view(&self, trigger: AnchorTrigger) {
        if should_reposition_on_view_switch(self.is_main_window_visible()) {
            self.show_explicit(trigger);
        } else {
            let _ = bump_hide_seq(&self.hide_seq);
            self.run_on_main_window(|window| {
                let _ = window.set_focus();
            });
        }
        let _ = self.app.emit(EVENT_CHECK_UPDATES, ());
    }

    fn open_elevated_notice(&self, trigger: AnchorTrigger) {
        self.show_explicit(trigger);
        let _ = self.app.emit(EVENT_ELEVATED_RESTRICTED, ());
    }

    fn emit_status_warning(&self, message: String) {
        tracing::warn!("{message}");
        let _ = self
            .app
            .emit(EVENT_STATUS_WARNING, StatusWarningPayload { message });
    }

    fn send_platform_command(&self, cmd: PlatformCommand) {
        let tx = self
            .platform_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let tid = *self
            .platform_tid
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(sender) = tx {
            if sender.send(cmd).is_ok() && tid != 0 {
                // SAFETY: Posts a wake-up message to our dedicated Win32 platform thread.
                let _ =
                    unsafe { PostThreadMessageW(tid, WM_PLATFORM_COMMAND, WPARAM(0), LPARAM(0)) };
            }
        }
    }

    fn toggle_edge_dock_enabled(&self) {
        let state = self.app.state::<AppState>();
        let mut dock = state.config_snapshot().edge_dock;
        dock.enabled = !dock.enabled;
        match state.update_edge_dock(&dock) {
            Ok(saved) => {
                self.send_platform_command(PlatformCommand::UpdateEdgeDock(saved));
                let _ = self.app.emit(EVENT_CONFIG_UPDATED, state.config_snapshot());
            }
            Err(err) => self.emit_status_warning(format!("Could not toggle Edge Dock: {err}")),
        }
    }

    fn trigger_translate_selection_hotkey(self: &Arc<Self>) {
        if should_toggle_hide_on_translate_hotkey(
            self.is_main_window_visible(),
            is_foreground_own_process(),
        ) {
            self.hide_explicit();
            return;
        }
        let runtime = Arc::clone(self);
        thread::spawn(move || {
            let cursor = Self::current_cursor();
            let trigger = AnchorTrigger::Cursor { cursor };
            match extract_selected_text(true) {
                Ok(text) => runtime.open_translate_view(trigger, Some(text), false),
                Err(err) if err.code == ErrorCode::ElevatedWindowRestricted => {
                    runtime.open_elevated_notice(trigger);
                }
                Err(_) => {
                    runtime.open_translate_view(trigger, None, false);
                }
            }
        });
    }

    fn trigger_snap_ocr_hotkey(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        thread::spawn(move || {
            let cursor = Self::current_cursor();
            let trigger = AnchorTrigger::Cursor { cursor };
            let ocr_lang = runtime
                .app
                .state::<AppState>()
                .config_snapshot()
                .ocr_language;
            match crate::platform::ocr_win::trigger_snap_ocr_with_lang(Some(&ocr_lang)) {
                Ok(text) => runtime.open_translate_view(trigger, Some(text), false),
                Err(err) if err.code == ErrorCode::OcrCancelled => {}
                Err(err) => runtime.emit_status_warning(err.message),
            }
        });
    }

    fn save_selection_silently(self: &Arc<Self>, preview_text: Option<String>) {
        let runtime = Arc::clone(self);
        thread::spawn(move || {
            let extracted = match preview_text.filter(|t| !t.trim().is_empty()) {
                Some(text) => Ok(text),
                None => extract_selected_text(false),
            };
            let Ok(term) = extracted else {
                return;
            };

            let app_handle = runtime.app.clone();
            let runtime_bg = Arc::clone(&runtime);
            tauri::async_runtime::spawn(async move {
                let state = app_handle.state::<AppState>();
                let cfg = state.config_snapshot();
                let (tentative_src, tentative_tgt) = if cfg.source_lang == "auto" {
                    match gliss_core::translator::lang_detect::suggest_direction(&term, false) {
                        Some(Direction::IdEn) => ("id", cfg.secondary_target_lang.as_str()),
                        _ => ("en", cfg.target_lang.as_str()),
                    }
                } else {
                    (cfg.source_lang.as_str(), cfg.target_lang.as_str())
                };

                let optimistic_id =
                    if !state
                        .wordbook()
                        .has_word_entry(&term, tentative_src, tentative_tgt)
                    {
                        if let Ok(entry) = state.save_word_full(
                            &term,
                            "...",
                            None,
                            None,
                            Some(tentative_src),
                            Some(tentative_tgt),
                            None,
                        ) {
                            let _ = app_handle.emit(EVENT_WORD_SAVED, &entry);
                            Some(entry.id)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                let translated = state
                    .translator()
                    .translate_background(
                        &term,
                        &cfg.source_lang,
                        &cfg.target_lang,
                        cfg.tech_safe,
                        &cfg.ai_provider,
                        &cfg.secondary_target_lang,
                        &cfg.custom_glossary,
                    )
                    .await;

                match translated {
                    Ok(resp) => {
                        let resolved_src = resp
                            .detected_source_lang
                            .as_deref()
                            .filter(|s| *s != "auto")
                            .unwrap_or(tentative_src);
                        let resolved_tgt = resp
                            .effective_target_lang
                            .as_deref()
                            .unwrap_or(tentative_tgt);
                        if let Some(opt_id) = optimistic_id {
                            if !resolved_src.eq_ignore_ascii_case(tentative_src)
                                || !resolved_tgt.eq_ignore_ascii_case(tentative_tgt)
                            {
                                let _ = state.delete_word_checked(opt_id);
                            }
                        }
                        if let Ok(entry) = state.save_word_full(
                            &term,
                            &resp.translated_text,
                            resp.phonetic.as_deref(),
                            resp.part_of_speech.as_deref(),
                            Some(resolved_src),
                            Some(resolved_tgt),
                            resp.lexicon.as_ref().and_then(|l| l.example.as_deref()),
                        ) {
                            let _ = app_handle.emit(EVENT_WORD_SAVED, entry);
                        }
                    }
                    Err(err) => {
                        if let Some(opt_id) = optimistic_id {
                            let _ = state.delete_word_checked(opt_id);
                            let _ = app_handle.emit(EVENT_WORD_SAVED, ());
                        }
                        runtime_bg.emit_status_warning(format!(
                            "Could not save selected word: {}",
                            err.message
                        ));
                    }
                }
            });
        });
    }

    fn start_background_services(self: &Arc<Self>) {
        self.start_platform_shell_thread();
        self.start_selection_and_capsule_pipeline();
        self.start_idle_suspend_watcher();
    }

    fn start_platform_shell_thread(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        let initial_snapshot = self.app.state::<AppState>().config_snapshot();
        let initial_dock = initial_snapshot.edge_dock;
        let initial_shortcuts = initial_snapshot.shortcuts;
        let (cmd_tx, cmd_rx) = mpsc::channel::<PlatformCommand>();
        *self
            .platform_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(cmd_tx);

        if let Ok(handle) = thread::Builder::new()
            .name("gliss-platform-shell".to_owned())
            .spawn(move || {
                // SAFETY: Queries current thread ID so shutdown/config updates can post messages.
                let tid = unsafe { GetCurrentThreadId() };
                *runtime
                    .platform_tid
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = tid;

                let mut init_msg = MSG::default();
                // SAFETY: Ensures the Win32 thread message queue exists before registering hooks/hotkeys.
                let _ = unsafe { PeekMessageW(&mut init_msg, None, 0, 0, PM_REMOVE) };

                // 1. Register configured global hotkeys gracefully (never panic if another app owns a shortcut).
                let mut owned_hotkeys: [RegisteredHotkeySlot; 3] =
                    register_all_hotkeys(&initial_shortcuts, None, &runtime);

                // 2. Create native Win32 Magnetic Edge Dock + Foreground Z-Order Keeper.
                let dock_runtime = Arc::clone(&runtime);
                let dock = match EdgeDock::create(initial_dock, move |event| match event {
                    EdgeDockEvent::TogglePopup { side, dock_rect } => {
                        *dock_runtime
                            .last_dock_rect
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = Some(dock_rect);
                        dock_runtime.handle_toggle(AnchorTrigger::EdgeDock { side, dock_rect });
                    }
                    EdgeDockEvent::PositionChanged { side, y_ratio } => {
                        let state = dock_runtime.app.state::<AppState>();
                        let mut next = state.config_snapshot().edge_dock;
                        next.side = side;
                        next.y_ratio = y_ratio;
                        if state.update_edge_dock(&next).is_ok() {
                            let _ = dock_runtime
                                .app
                                .emit(EVENT_CONFIG_UPDATED, state.config_snapshot());
                        }
                    }
                }) {
                    Ok(dock) => {
                        if let Some(rect) = dock.current_rect() {
                            *runtime
                                .last_dock_rect
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner) = Some(rect);
                        }
                        Some(dock)
                    }
                    Err(err) => {
                        runtime
                            .emit_status_warning(format!("Could not initialize Edge Dock: {err}"));
                        None
                    }
                };

                let _z_keeper = dock
                    .as_ref()
                    .and_then(|d| match ZOrderKeeper::start(d.hwnd()) {
                        Ok(keeper) => Some(keeper),
                        Err(err) => {
                            runtime.emit_status_warning(format!(
                                "Edge Dock Z-Order Keeper could not start: {err}"
                            ));
                            None
                        }
                    });

                // 3. Pump Win32 messages for Edge Dock, ZOrderKeeper, Global Hotkeys, and commands.
                let mut msg = MSG::default();
                // SAFETY: Standard Win32 thread message loop.
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                    match msg.message {
                        WM_HOTKEY => {
                            let id = msg.wParam.0 as i32;
                            match id {
                                HOTKEY_TRANSLATE_SELECTION => {
                                    runtime.trigger_translate_selection_hotkey();
                                }
                                HOTKEY_OPEN_WORDBOOK => {
                                    let trigger = runtime.preferred_dock_trigger();
                                    runtime.open_wordbook_view(trigger);
                                }
                                HOTKEY_SNAP_OCR => {
                                    runtime.trigger_snap_ocr_hotkey();
                                }
                                _ => {}
                            }
                        }
                        WM_PLATFORM_COMMAND => {
                            let mut should_exit = false;
                            while let Ok(cmd) = cmd_rx.try_recv() {
                                match cmd {
                                    PlatformCommand::UpdateEdgeDock(cfg) => {
                                        if let Some(ref d) = dock {
                                            d.update_config(&cfg);
                                            if let Some(rect) = d.current_rect() {
                                                *runtime
                                                    .last_dock_rect
                                                    .lock()
                                                    .unwrap_or_else(PoisonError::into_inner) =
                                                    Some(rect);
                                            }
                                        }
                                    }
                                    PlatformCommand::UpdateShortcuts(next_shortcuts) => {
                                        let prev_specs = [
                                            owned_hotkeys[0].spec.clone(),
                                            owned_hotkeys[1].spec.clone(),
                                            owned_hotkeys[2].spec.clone(),
                                        ];
                                        // Release prior registrations before claiming updated keys.
                                        for slot in &mut owned_hotkeys {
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
                                        owned_hotkeys = register_all_hotkeys(
                                            &next_shortcuts,
                                            Some(&prev_refs),
                                            &runtime,
                                        );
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
            self.threads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(handle);
        }
    }

    fn start_selection_and_capsule_pipeline(self: &Arc<Self>) {
        let (sel_tx, sel_rx) = mpsc::channel::<SelectionHookEvent>();
        let (cap_tx, cap_rx) = mpsc::channel::<CapsuleAction>();

        let capsule = match MiniCapsuleHandle::spawn(cap_tx) {
            Ok(handle) => Arc::new(handle),
            Err(err) => {
                self.emit_status_warning(format!("Selection Mini-Capsule could not start: {err}"));
                return;
            }
        };

        let hook = match SelectionHookHandle::start(sel_tx) {
            Ok(handle) => handle,
            Err(err) => {
                self.emit_status_warning(format!("Selection hook could not start: {err}"));
                return;
            }
        };

        *self
            .selection_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(hook);

        let capsule_for_sel = Arc::clone(&capsule);
        let runtime_for_sel = Arc::clone(self);
        if let Ok(sel_thread) = thread::Builder::new()
            .name("gliss-selection-router".to_owned())
            .spawn(move || {
                while let Ok(event) = sel_rx.recv() {
                    if runtime_for_sel.shutdown_flag.load(Ordering::Acquire) {
                        break;
                    }
                    match event {
                        SelectionHookEvent::SelectionReady {
                            anchor,
                            preview_text,
                        } => {
                            let enabled = runtime_for_sel
                                .app
                                .state::<AppState>()
                                .config_snapshot()
                                .selection_pill_enabled;
                            if enabled {
                                capsule_for_sel.show(anchor, preview_text);
                            }
                        }
                        SelectionHookEvent::ScrollDismiss => {
                            capsule_for_sel.dismiss(DismissReason::Scroll);
                        }
                    }
                }
            })
        {
            self.threads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(sel_thread);
        }

        let runtime_for_cap = Arc::clone(self);
        if let Ok(cap_thread) = thread::Builder::new()
            .name("gliss-capsule-router".to_owned())
            .spawn(move || {
                while let Ok(action) = cap_rx.recv() {
                    if runtime_for_cap.shutdown_flag.load(Ordering::Acquire) {
                        break;
                    }
                    match action {
                        CapsuleAction::Translate {
                            anchor,
                            preview_text,
                        } => {
                            let selection_rect =
                                RectPx::new(anchor.left, anchor.top, anchor.right, anchor.bottom);
                            let trigger = AnchorTrigger::Selection { selection_rect };
                            let rt = Arc::clone(&runtime_for_cap);
                            thread::spawn(move || {
                                let extracted = match preview_text.filter(|t| !t.trim().is_empty())
                                {
                                    Some(text) => Ok(text),
                                    None => extract_selected_text(false),
                                };
                                match extracted {
                                    Ok(text) => rt.open_translate_view(trigger, Some(text), false),
                                    Err(err) if err.code == ErrorCode::ElevatedWindowRestricted => {
                                        rt.open_elevated_notice(trigger);
                                    }
                                    Err(_) => rt.open_translate_view(trigger, None, true),
                                }
                            });
                        }
                        CapsuleAction::SaveWord { preview_text, .. } => {
                            runtime_for_cap.save_selection_silently(preview_text);
                        }
                        CapsuleAction::Dismissed(_) => {}
                    }
                }
            })
        {
            self.threads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(cap_thread);
        }

        // Retain owned handle via Arc-unwrap only if no other reference exists; keep capsule alive
        // by storing an owned wrapper in `mini_capsule` when possible or moving into router.
        if let Ok(owned) = Arc::try_unwrap(capsule) {
            *self
                .mini_capsule
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(owned);
        }
    }

    fn start_idle_suspend_watcher(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        if let Ok(handle) = thread::Builder::new()
            .name("gliss-idle-suspend".to_owned())
            .spawn(move || {
                let (lock, cvar) = &runtime.shutdown_pair;
                let mut stopped = lock.lock().unwrap_or_else(PoisonError::into_inner);
                while !*stopped {
                    let (next, _) = cvar
                        .wait_timeout(stopped, Duration::from_secs(IDLE_SUSPEND_POLL_SECS))
                        .unwrap_or_else(PoisonError::into_inner);
                    stopped = next;
                    if *stopped {
                        break;
                    }

                    let should_suspend = {
                        let mut coord = runtime
                            .coordinator
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner);
                        let now = runtime.now_ms();
                        if coord.should_try_suspend(now) {
                            coord.mark_suspend_requested()
                        } else {
                            false
                        }
                    };

                    if should_suspend {
                        if let Some(window) = runtime.app.get_webview_window(MAIN_WINDOW_LABEL) {
                            let rt_cb = Arc::clone(&runtime);
                            if try_suspend_webview(&window, move |succeeded| {
                                let mut coord = rt_cb
                                    .coordinator
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner);
                                coord.on_suspend_completed(succeeded);
                            })
                            .is_err()
                            {
                                let mut coord = runtime
                                    .coordinator
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner);
                                coord.on_suspend_completed(false);
                            }
                        }
                    }
                }
            })
        {
            self.threads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(handle);
        }
    }

    fn shutdown(&self) {
        if self.shutdown_flag.swap(true, Ordering::AcqRel) {
            return;
        }

        // Wake the idle-suspend watcher thread.
        {
            let (lock, cvar) = &self.shutdown_pair;
            let mut stopped = lock.lock().unwrap_or_else(PoisonError::into_inner);
            *stopped = true;
            cvar.notify_all();
        }

        // Stop selection hook and mini-capsule threads via RAII Drop.
        let _ = self
            .selection_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let _ = self
            .mini_capsule
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();

        // Stop Edge Dock + ZOrderKeeper + Hotkeys Win32 thread cleanly.
        self.send_platform_command(PlatformCommand::Shutdown);
        let tid = *self
            .platform_tid
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if tid != 0 {
            // SAFETY: Posts `WM_QUIT` to break `GetMessageW` on our platform shell thread.
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }

        let handles: Vec<JoinHandle<()>> = {
            let mut guard = self.threads.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        for handle in handles {
            let _ = handle.join();
        }
    }
}

impl PlatformBridge for ShellRuntime {
    fn on_edge_dock_updated(&self, cfg: &EdgeDockConfig) {
        self.send_platform_command(PlatformCommand::UpdateEdgeDock(cfg.clone()));
    }

    fn on_shortcuts_updated(&self, shortcuts: &ShortcutConfig) {
        self.send_platform_command(PlatformCommand::UpdateShortcuts(shortcuts.clone()));
    }

    fn on_pinned_changed(&self, pinned: bool) {
        let current_origin = self
            .app
            .get_webview_window(MAIN_WINDOW_LABEL)
            .and_then(|win| win.outer_position().ok())
            .map(|pos| PointPx::new(pos.x, pos.y));
        {
            let mut guard = self
                .coordinator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            guard.set_pinned(pinned, current_origin);
        }

        let coordinator = Arc::clone(&self.coordinator);
        self.run_on_main_window(move |window| {
            let _ = window.set_always_on_top(pinned);
            if pinned && current_origin.is_none() {
                if let Ok(pos) = window.outer_position() {
                    let mut guard = coordinator.lock().unwrap_or_else(PoisonError::into_inner);
                    if guard.is_pinned() && guard.pinned_origin().is_none() {
                        guard.record_user_origin(PointPx::new(pos.x, pos.y));
                    }
                }
            }
        });
    }

    fn on_minimize_to_edge_dock(&self) {
        self.hide_explicit();
    }

    fn on_theme_changed(&self, theme: ThemeMode) {
        let style = DwmShellStyle {
            dark_mode: theme == ThemeMode::Dark,
            ..Default::default()
        };
        self.run_on_main_window(move |window| {
            let _ = apply_dwm_to_webview_window(&window, style);
        });
    }

    fn on_set_compact_mode(&self, compact: bool) {
        self.run_on_main_window(move |window| {
            let Ok(size) = window.outer_size() else {
                return;
            };
            let Ok(pos) = window.outer_position() else {
                return;
            };
            let probe = PointPx::new(
                pos.x + (size.width as i32) / 2,
                pos.y + (size.height as i32) / 2,
            );
            let Ok(metrics) = monitor_metrics_for_point(probe) else {
                return;
            };
            let (new_h, new_y) = compute_compact_window_height(
                size.height as i32,
                pos.y,
                metrics.work_area,
                metrics.dpi,
                compact,
            );
            let _ = window.set_size(Size::Physical(PhysicalSize::new(
                size.width,
                new_h.max(1) as u32,
            )));
            if new_y != pos.y {
                let _ =
                    window.set_position(Position::Physical(PhysicalPosition::new(pos.x, new_y)));
            }
        });
    }
}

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
            runtime.app.exit(0);
        }
        _ => {}
    }
}

fn setup_system_tray(app: &tauri::App, runtime: &Arc<ShellRuntime>) -> tauri::Result<()> {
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

fn main() {
    let _tracing_guard = init_tracing();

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
        .manage(AppState::from_env())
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
                WindowEvent::Focused(false) => {
                    runtime.handle_blur();
                }
                WindowEvent::Moved(pos) => {
                    runtime.handle_window_moved(*pos);
                }
                WindowEvent::CloseRequested { api, .. } => {
                    // Keep Gliss resident in System Tray + Edge Dock until explicit Quit.
                    api.prevent_close();
                    runtime.hide_explicit();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            ipc::translate_text,
            ipc::inspect_word,
            ipc::cancel_translation,
            ipc::copy_clean_text,
            ipc::save_word,
            ipc::query_wordbook,
            ipc::list_wordbook_languages,
            ipc::update_word_notes,
            ipc::get_study_pulse,
            ipc::export_wordbook_tsv,
            ipc::export_wordbook_json,
            ipc::import_wordbook_json,
            ipc::delete_word,
            ipc::bulk_delete_words,
            ipc::get_due_review_cards,
            ipc::submit_word_review,
            ipc::get_edge_dock_state,
            ipc::set_edge_dock_state,
            ipc::set_window_pinned,
            ipc::set_window_compact_mode,
            ipc::minimize_to_edge_dock,
            ipc::trigger_snap_ocr,
            ipc::list_ocr_languages,
            ipc::get_config,
            ipc::save_config,
            ipc::patch_translate_preferences,
        ])
        .build(tauri::generate_context!())
        .expect("Gliss failed to build the Tauri application")
        .run(move |_app, event| {
            if matches!(
                event,
                tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. }
            ) {
                if let Some(runtime) = runtime_holder
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
                {
                    if matches!(event, tauri::RunEvent::Exit) {
                        runtime.shutdown();
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_seq_commits_delayed_hide_when_uninterrupted() {
        let hide_seq = AtomicU64::new(0);
        let hide_token = bump_hide_seq(&hide_seq);
        assert_eq!(hide_token, 1);
        assert!(should_commit_delayed_hide(&hide_seq, hide_token));
        assert_eq!(HIDE_ANIMATION_DELAY_MS, 130);
    }

    #[test]
    fn hide_seq_cancels_pending_hide_when_reopened_mid_fade() {
        let hide_seq = AtomicU64::new(0);
        let pending_hide = bump_hide_seq(&hide_seq);
        assert!(should_commit_delayed_hide(&hide_seq, pending_hide));

        // User re-opens popup within 130ms; position_and_show_main bumps hide_seq.
        let reopen_token = bump_hide_seq(&hide_seq);
        assert!(reopen_token > pending_hide);
        assert!(!should_commit_delayed_hide(&hide_seq, pending_hide));
    }

    #[test]
    fn hide_seq_supersedes_older_hide_tokens() {
        let hide_seq = AtomicU64::new(0);
        let first_hide = bump_hide_seq(&hide_seq);
        let second_hide = bump_hide_seq(&hide_seq);

        assert!(!should_commit_delayed_hide(&hide_seq, first_hide));
        assert!(should_commit_delayed_hide(&hide_seq, second_hide));
    }

    #[test]
    fn compact_window_height_shrinks_upward_keeping_top_fixed() {
        let work = RectPx::new(0, 0, 1920, 1040);
        let (new_h, new_y) = compute_compact_window_height(488, 200, work, 96, true);
        assert_eq!(new_h, 340);
        assert_eq!(new_y, 200);

        // Tall window shrinks by 148 DIP rather than snapping all the way to 340.
        let (tall_h, tall_y) = compute_compact_window_height(640, 150, work, 96, true);
        assert_eq!(tall_h, 492);
        assert_eq!(tall_y, 150);

        // Short window never shrinks below compact floor (340 DIP).
        let (floor_h, floor_y) = compute_compact_window_height(380, 150, work, 96, true);
        assert_eq!(floor_h, 340);
        assert_eq!(floor_y, 150);
    }

    #[test]
    fn compact_window_height_expands_downward_and_clamps_above_taskbar() {
        let work = RectPx::new(0, 0, 1920, 1040);

        // Ample room below: expands downward with top fixed.
        let (exp_h, exp_y) = compute_compact_window_height(340, 200, work, 96, false);
        assert_eq!(exp_h, 488);
        assert_eq!(exp_y, 200);

        // Near taskbar: expands to 488 and shifts top upward so bottom stays inside work_area.
        let (clamped_h, clamped_y) = compute_compact_window_height(340, 700, work, 96, false);
        assert_eq!(clamped_h, 488);
        assert_eq!(clamped_y, 1040 - 488);
        assert!(clamped_y + clamped_h <= work.bottom);

        // Respects max height ceiling (820 DIP) and scales cleanly at 150% DPI (144).
        let (max_h, _) = compute_compact_window_height(780, 40, work, 96, false);
        assert_eq!(max_h, 820);

        let work_hidpi = RectPx::new(0, 0, 2880, 1560);
        let (hidpi_h, hidpi_y) = compute_compact_window_height(510, 200, work_hidpi, 144, false);
        assert_eq!(hidpi_h, scale_dip_px(488, 144));
        assert_eq!(hidpi_y, 200);
    }

    #[test]
    fn pinned_z_order_state_stays_visible_across_blur_and_captures_main_thread_origin() {
        let mut coordinator = WindowCoordinator::new(0);
        assert!(!coordinator.on_explicit_show());
        assert!(coordinator.is_visible());

        // Simulates on_pinned_changed(true) when outer_position is captured later on main thread.
        coordinator.set_pinned(true, None);
        assert!(coordinator.is_pinned());
        assert_eq!(coordinator.pinned_origin(), None);

        let captured_origin = PointPx::new(420, 260);
        if coordinator.is_pinned() && coordinator.pinned_origin().is_none() {
            coordinator.record_user_origin(captured_origin);
        }
        assert_eq!(coordinator.pinned_origin(), Some(captured_origin));

        // Multiple external-window focus changes must keep the pinned window visible and topmost.
        assert_eq!(coordinator.on_blur(1_000), BlurAction::KeepVisiblePinned);
        assert_eq!(coordinator.on_blur(2_500), BlurAction::KeepVisiblePinned);
        assert!(coordinator.is_visible());
        assert!(coordinator.is_pinned());

        // Re-showing preserves the pinned coordinates over cursor/dock triggers.
        let anchor = compute_popup_anchor(PopupAnchorRequest {
            pinned: coordinator.is_pinned(),
            pinned_origin: coordinator.pinned_origin(),
            trigger: AnchorTrigger::Cursor {
                cursor: PointPx::new(900, 700),
            },
            popup_size: SizePx::new(680, 488),
            work_area: RectPx::new(0, 0, 1920, 1040),
            dpi: 96,
        });
        assert_eq!(anchor, captured_origin);

        // Unpinning restores normal blur auto-hide behavior.
        coordinator.set_pinned(false, None);
        assert!(!coordinator.is_pinned());
        assert_eq!(coordinator.on_blur(3_000), BlurAction::Hide);
        assert!(!coordinator.is_visible());
    }

    #[test]
    fn hotkey_helpers_switch_views_in_place_and_toggle_hide_when_focused() {
        assert!(should_reposition_on_view_switch(false));
        assert!(!should_reposition_on_view_switch(true));

        assert!(!should_toggle_hide_on_translate_hotkey(false, false));
        assert!(!should_toggle_hide_on_translate_hotkey(false, true));
        assert!(!should_toggle_hide_on_translate_hotkey(true, false));
        assert!(should_toggle_hide_on_translate_hotkey(true, true));
    }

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
