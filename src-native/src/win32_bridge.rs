//! Dedicated Win32 background bridge for `gliss-native`.
//!
//! Runs a hidden Win32 message loop thread owning:
//! - Global hotkeys (`Alt+Q`, `Alt+W`, `Alt+Shift+Q`) via `RegisterHotKey`
//! - Native Win32 System Tray icon (`Shell_NotifyIconW`) with context menu (`CreatePopupMenu`)
//! - Native `EdgeDock` + `ZOrderKeeper`
//! - Out-of-context `SelectionHookHandle` + `MiniCapsuleHandle` router threads
//! - Snap OCR (`ocr_win::trigger_snap_ocr`) and silent Wordbook save tasks

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};

use tokio::runtime::Handle as TokioHandle;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{self as tokio_mpsc, Receiver, Sender as TokioSender};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    PeekMessageW, PostMessageW, PostThreadMessageW, RegisterClassExW, SetForegroundWindow,
    SetWindowLongPtrW, TrackPopupMenuEx, TranslateMessage, GWLP_USERDATA, HICON, HMENU, ICONINFO,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PM_REMOVE, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_QUIT,
    WM_RBUTTONUP, WM_USER, WNDCLASSEXW, WS_POPUP,
};

use gliss_core::config::{
    parse_shortcut, DockSide, EdgeDockConfig, ParsedShortcut, ReplyTone, ShortcutConfig,
};
use gliss_core::ipc::{AppState, ErrorCode, GlissError, PlatformBridge, TranslateRequest};
use gliss_core::platform::edge_dock::{EdgeDock, EdgeDockEvent};
use gliss_core::platform::extractor::extract_selected_text;
use gliss_core::platform::mini_capsule::{CapsuleAction, DismissReason, MiniCapsuleHandle};
use gliss_core::platform::ocr_win::trigger_snap_ocr;
use gliss_core::platform::selection_hook::{SelectionHookEvent, SelectionHookHandle};
use gliss_core::platform::window_shell::{AnchorTrigger, PointPx, RectPx};
use gliss_core::platform::z_order_keeper::ZOrderKeeper;

/// Bounded capacity for events emitted from Win32 background threads to the Iced UI thread.
pub const BRIDGE_EVENT_CHANNEL_CAPACITY: usize = 256;

const HOTKEY_TRANSLATE_SELECTION: i32 = 1;
const HOTKEY_OPEN_WORDBOOK: i32 = 2;
const HOTKEY_SNAP_OCR: i32 = 3;

const WM_PLATFORM_COMMAND: u32 = WM_USER + 101;
const WM_TRAY_CALLBACK: u32 = WM_USER + 102;
const TRAY_ICON_UID: u32 = 1;
const TRAY_WINDOW_CLASS: PCWSTR = w!("GlissNativeTrayWindowClass");

const ID_TRAY_OPEN_GLISS: usize = 1001;
const ID_TRAY_WORDBOOK: usize = 1002;
const ID_TRAY_SETTINGS: usize = 1003;
const ID_TRAY_DOCK_LEFT: usize = 1004;
const ID_TRAY_DOCK_RIGHT: usize = 1005;
const ID_TRAY_QUIT: usize = 1006;

const MONOLITH_G_VERTICES: [(f32, f32); 17] = [
    (6.5, 3.0),
    (19.5, 3.0),
    (16.7, 6.2),
    (7.8, 6.2),
    (5.8, 8.5),
    (5.8, 15.5),
    (7.8, 17.8),
    (16.2, 17.8),
    (16.2, 13.6),
    (11.6, 13.6),
    (13.8, 10.6),
    (19.5, 10.6),
    (19.5, 19.2),
    (17.2, 21.0),
    (6.5, 21.0),
    (2.8, 16.8),
    (2.8, 7.2),
];

/// Events pushed from the Win32 platform threads into the Iced UI subscription.
#[derive(Debug, Clone)]
pub enum NativeShellEvent {
    ToggleRequested(AnchorTrigger),
    OpenTranslate {
        trigger: AnchorTrigger,
        text: Option<String>,
        open_empty_notice: bool,
    },
    OpenWordbook(AnchorTrigger),
    OpenSettings(AnchorTrigger),
    OpenElevatedNotice(AnchorTrigger),
    WordSavedSilently,
    EdgeDockPositionChanged {
        side: DockSide,
        y_ratio: f64,
    },
    EdgeDockUpdated(EdgeDockConfig),
    StatusWarning(String),
    QuitRequested,
}

/// Commands sent from the Iced UI into the Win32 bridge.
#[derive(Debug, Clone)]
pub enum BridgeCommand {
    UpdateEdgeDock(EdgeDockConfig),
    UpdateShortcuts(ShortcutConfig),
    TriggerSnapOcr,
    Shutdown,
}

/// Live controller for the Win32 platform threads.
pub struct Win32Bridge {
    inner: Arc<BridgeInner>,
}

struct BridgeInner {
    state: Arc<AppState>,
    tokio: Option<TokioHandle>,
    events_tx: TokioSender<NativeShellEvent>,
    last_dock_rect: Mutex<Option<RectPx>>,
    platform_tid: Mutex<u32>,
    platform_tx: Mutex<Option<Sender<BridgeCommand>>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    selection_hook: Mutex<Option<SelectionHookHandle>>,
    mini_capsule: Mutex<Option<MiniCapsuleHandle>>,
    shutdown_flag: AtomicBool,
}

impl Win32Bridge {
    pub fn start(
        state: Arc<AppState>,
        tokio: Option<TokioHandle>,
    ) -> (Arc<Self>, Receiver<NativeShellEvent>) {
        let (events_tx, events_rx) =
            tokio_mpsc::channel::<NativeShellEvent>(BRIDGE_EVENT_CHANNEL_CAPACITY);
        let inner = Arc::new(BridgeInner {
            state,
            tokio,
            events_tx,
            last_dock_rect: Mutex::new(None),
            platform_tid: Mutex::new(0),
            platform_tx: Mutex::new(None),
            threads: Mutex::new(Vec::new()),
            selection_hook: Mutex::new(None),
            mini_capsule: Mutex::new(None),
            shutdown_flag: AtomicBool::new(false),
        });

        inner.start_platform_shell_thread();
        inner.start_selection_and_capsule_pipeline();

        (Arc::new(Self { inner }), events_rx)
    }

    pub fn send(&self, cmd: BridgeCommand) {
        match cmd {
            BridgeCommand::TriggerSnapOcr => self.inner.trigger_snap_ocr_async(),
            other => self.inner.post_platform_command(other),
        }
    }

    pub fn shutdown(&self) {
        self.inner.shutdown();
    }
}

impl Drop for Win32Bridge {
    fn drop(&mut self) {
        self.inner.shutdown();
    }
}

impl PlatformBridge for Win32Bridge {
    fn on_edge_dock_updated(&self, cfg: &EdgeDockConfig) {
        self.send(BridgeCommand::UpdateEdgeDock(cfg.clone()));
    }

    fn on_pinned_changed(&self, _pinned: bool) {}

    fn on_minimize_to_edge_dock(&self) {}

    fn on_theme_changed(&self, _theme: gliss_core::config::ThemeMode) {}

    fn on_set_compact_mode(&self, _compact: bool) {}

    fn on_shortcuts_updated(&self, shortcuts: &ShortcutConfig) {
        self.send(BridgeCommand::UpdateShortcuts(shortcuts.clone()));
    }
}

struct OwnedHotKey {
    id: i32,
}

impl OwnedHotKey {
    fn register(id: i32, modifiers: HOT_KEY_MODIFIERS, vk: u32) -> Result<Self, GlissError> {
        // SAFETY: Registers a thread-level hotkey without low-level keyboard hooks.
        unsafe { RegisterHotKey(None, id, modifiers, vk) }
            .map(|()| Self { id })
            .map_err(|err| {
                GlissError::new(
                    ErrorCode::Platform,
                    format!("Hotkey registration failed: {err}"),
                )
            })
    }
}

pub(crate) fn to_win32_hotkey(parsed: &ParsedShortcut) -> (HOT_KEY_MODIFIERS, u32) {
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
    _guard: Option<OwnedHotKey>,
}

fn register_hotkey_slot(
    id: i32,
    action_label: &str,
    spec: &str,
    fallback_spec: Option<&str>,
    inner: &BridgeInner,
) -> RegisteredHotkeySlot {
    match parse_shortcut(spec) {
        Ok(parsed) => {
            let (mods, vk) = to_win32_hotkey(&parsed);
            match OwnedHotKey::register(id, mods, vk) {
                Ok(guard) => {
                    return RegisteredHotkeySlot {
                        spec: parsed.canonical_label(),
                        _guard: Some(guard),
                    };
                }
                Err(err) => {
                    inner.emit_warning(format!(
                        "Global shortcut {action_label} ({}) is already in use by another application ({}).",
                        parsed.canonical_label(),
                        err.message
                    ));
                }
            }
        }
        Err(err) => {
            inner.emit_warning(format!("Invalid global shortcut for {action_label}: {err}"));
        }
    }

    if let Some(fallback) = fallback_spec {
        if fallback != spec {
            if let Ok(parsed_fb) = parse_shortcut(fallback) {
                let (mods, vk) = to_win32_hotkey(&parsed_fb);
                if let Ok(guard) = OwnedHotKey::register(id, mods, vk) {
                    return RegisteredHotkeySlot {
                        spec: parsed_fb.canonical_label(),
                        _guard: Some(guard),
                    };
                }
            }
        }
    }

    RegisteredHotkeySlot {
        spec: spec.to_owned(),
        _guard: None,
    }
}

fn register_all_hotkeys(
    shortcuts: &ShortcutConfig,
    fallback: &ShortcutConfig,
    inner: &BridgeInner,
) -> [RegisteredHotkeySlot; 3] {
    [
        register_hotkey_slot(
            HOTKEY_TRANSLATE_SELECTION,
            "Translate Selection",
            &shortcuts.translate_selection,
            Some(&fallback.translate_selection),
            inner,
        ),
        register_hotkey_slot(
            HOTKEY_OPEN_WORDBOOK,
            "Open Wordbook",
            &shortcuts.open_wordbook,
            Some(&fallback.open_wordbook),
            inner,
        ),
        register_hotkey_slot(
            HOTKEY_SNAP_OCR,
            "Snap OCR",
            &shortcuts.snap_ocr,
            Some(&fallback.snap_ocr),
            inner,
        ),
    ]
}

impl Drop for OwnedHotKey {
    fn drop(&mut self) {
        // SAFETY: Unregisters hotkey owned by this thread.
        unsafe {
            let _ = UnregisterHotKey(None, self.id);
        }
    }
}

struct OwnedIcon(HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Destroys HICON created by `CreateIconIndirect`.
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

struct OwnedTrayIcon {
    hwnd: HWND,
    added: bool,
    _icon: Option<OwnedIcon>,
}

impl OwnedTrayIcon {
    fn create(hwnd: HWND) -> Self {
        let icon = create_monolith_tray_icon();
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_UID,
            uFlags: NIF_MESSAGE
                | NIF_TIP
                | if icon.is_some() {
                    NIF_ICON
                } else {
                    Default::default()
                },
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: icon.as_ref().map(|i| i.0).unwrap_or_default(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Gliss".encode_utf16().chain(std::iter::once(0)).collect();
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);

        // SAFETY: Registers tray icon bound to our hidden thread window.
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        Self {
            hwnd,
            added,
            _icon: icon,
        }
    }
}

impl Drop for OwnedTrayIcon {
    fn drop(&mut self) {
        if self.added && !self.hwnd.is_invalid() {
            let nid = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ICON_UID,
                ..Default::default()
            };
            // SAFETY: Removes tray icon before destroying the owner window.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
    }
}

struct OwnedTrayWindow {
    hwnd: HWND,
}

impl Drop for OwnedTrayWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            // SAFETY: Destroys the hidden tray message window on the owning thread.
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

struct TrayContext {
    inner: Arc<BridgeInner>,
}

impl BridgeInner {
    fn current_cursor() -> PointPx {
        let mut pt = POINT::default();
        // SAFETY: Read-only Win32 cursor query.
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            PointPx::new(pt.x, pt.y)
        } else {
            PointPx::new(0, 0)
        }
    }

    fn preferred_dock_trigger(&self) -> AnchorTrigger {
        let dock_cfg = self.state.config_snapshot().edge_dock;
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

    fn emit(&self, event: NativeShellEvent) {
        if let Err(TrySendError::Full(dropped)) = self.events_tx.try_send(event) {
            tracing::debug!(
                event = ?dropped,
                capacity = BRIDGE_EVENT_CHANNEL_CAPACITY,
                "Native shell event channel full; dropping burst event to avoid blocking Win32 thread"
            );
        }
    }

    fn emit_warning(&self, message: String) {
        tracing::warn!(warning = %message, "Gliss native bridge warning");
        self.emit(NativeShellEvent::StatusWarning(message));
    }

    fn post_platform_command(&self, cmd: BridgeCommand) {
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
                // SAFETY: Wakes the dedicated Win32 thread message loop.
                let _ =
                    unsafe { PostThreadMessageW(tid, WM_PLATFORM_COMMAND, WPARAM(0), LPARAM(0)) };
            }
        }
    }

    fn trigger_translate_selection_async(self: &Arc<Self>) {
        let inner = Arc::clone(self);
        thread::spawn(move || {
            let trigger = AnchorTrigger::Cursor {
                cursor: Self::current_cursor(),
            };
            match extract_selected_text(true) {
                Ok(text) => inner.emit(NativeShellEvent::OpenTranslate {
                    trigger,
                    text: Some(text),
                    open_empty_notice: false,
                }),
                Err(err) if err.code == ErrorCode::ElevatedWindowRestricted => {
                    inner.emit(NativeShellEvent::OpenElevatedNotice(trigger));
                }
                Err(_) => {
                    inner.emit(NativeShellEvent::OpenTranslate {
                        trigger,
                        text: None,
                        open_empty_notice: true,
                    });
                }
            }
        });
    }

    fn trigger_snap_ocr_async(self: &Arc<Self>) {
        let inner = Arc::clone(self);
        thread::spawn(move || {
            let trigger = AnchorTrigger::Cursor {
                cursor: Self::current_cursor(),
            };
            match trigger_snap_ocr() {
                Ok(text) => inner.emit(NativeShellEvent::OpenTranslate {
                    trigger,
                    text: Some(text),
                    open_empty_notice: false,
                }),
                Err(err) if err.code == ErrorCode::OcrCancelled => {}
                Err(err) => inner.emit_warning(err.message),
            }
        });
    }

    fn save_selection_silently(self: &Arc<Self>, preview_text: Option<String>) {
        let inner = Arc::clone(self);
        thread::spawn(move || {
            let extracted = match preview_text.filter(|t| !t.trim().is_empty()) {
                Some(text) => Ok(text),
                None => extract_selected_text(false),
            };
            let Ok(term) = extracted else {
                return;
            };

            let Some(tokio_handle) = inner.tokio.clone() else {
                inner.emit_warning(
                    "Background async runtime is unavailable; cannot save word silently."
                        .to_owned(),
                );
                return;
            };
            let inner_for_async = Arc::clone(&inner);
            tokio_handle.spawn(async move {
                let cfg = inner_for_async.state.config_snapshot();
                let req = TranslateRequest {
                    req_id: 0,
                    text: term.clone(),
                    direction: cfg.default_direction,
                    tech_safe: cfg.tech_safe,
                    tone: ReplyTone::Casual,
                    direction_locked: false,
                    source_lang: None,
                    target_lang: None,
                };

                let translated = inner_for_async
                    .state
                    .translator()
                    .translate(req, &cfg.ai_provider, false)
                    .await;

                if let Ok(resp) = translated {
                    if inner_for_async
                        .state
                        .wordbook()
                        .save_word(
                            &term,
                            &resp.translated_text,
                            resp.phonetic.as_deref(),
                            resp.part_of_speech.as_deref(),
                        )
                        .is_ok()
                    {
                        inner_for_async.emit(NativeShellEvent::WordSavedSilently);
                    }
                }
            });
        });
    }

    fn handle_tray_menu_selection(self: &Arc<Self>, cmd_id: usize) {
        match cmd_id {
            ID_TRAY_OPEN_GLISS => {
                let trigger = self.preferred_dock_trigger();
                self.emit(NativeShellEvent::OpenTranslate {
                    trigger,
                    text: None,
                    open_empty_notice: false,
                });
            }
            ID_TRAY_WORDBOOK => {
                let trigger = self.preferred_dock_trigger();
                self.emit(NativeShellEvent::OpenWordbook(trigger));
            }
            ID_TRAY_SETTINGS => {
                let trigger = self.preferred_dock_trigger();
                self.emit(NativeShellEvent::OpenSettings(trigger));
            }
            ID_TRAY_DOCK_LEFT => self.set_dock_side(DockSide::Left),
            ID_TRAY_DOCK_RIGHT => self.set_dock_side(DockSide::Right),
            ID_TRAY_QUIT => {
                self.emit(NativeShellEvent::QuitRequested);
            }
            _ => {}
        }
    }

    fn set_dock_side(&self, side: DockSide) {
        let mut next = self.state.config_snapshot().edge_dock;
        next.side = side;
        next.enabled = true;
        match self.state.update_edge_dock(&next) {
            Ok(saved) => {
                self.post_platform_command(BridgeCommand::UpdateEdgeDock(saved.clone()));
                self.emit(NativeShellEvent::EdgeDockUpdated(saved));
            }
            Err(err) => self.emit_warning(format!("Could not update Edge Dock side: {err}")),
        }
    }

    fn start_platform_shell_thread(self: &Arc<Self>) {
        let inner = Arc::clone(self);
        let initial_cfg = self.state.config_snapshot();
        let initial_dock = initial_cfg.edge_dock;
        let initial_shortcuts = initial_cfg.shortcuts;
        let (cmd_tx, cmd_rx) = mpsc::channel::<BridgeCommand>();
        *self
            .platform_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(cmd_tx);

        if let Ok(handle) = thread::Builder::new()
            .name("gliss-native-platform".to_owned())
            .spawn(move || {
                // SAFETY: Queries thread ID so shutdown/config updates can post messages.
                let tid = unsafe { GetCurrentThreadId() };
                *inner
                    .platform_tid
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = tid;

                let mut init_msg = MSG::default();
                // SAFETY: Ensures Win32 thread message queue exists before registering hotkeys.
                let _ = unsafe { PeekMessageW(&mut init_msg, None, 0, 0, PM_REMOVE) };

                // 1. Register global hotkeys from ShortcutConfig with default fallback on conflict/error.
                let mut owned_hotkeys =
                    register_all_hotkeys(&initial_shortcuts, &ShortcutConfig::default(), &inner);

                // 2. Hidden tray owner window + Shell_NotifyIconW.
                let tray_ctx = Box::new(TrayContext {
                    inner: Arc::clone(&inner),
                });
                let tray_ctx_ptr = Box::into_raw(tray_ctx);
                let tray_window = create_tray_message_window(tray_ctx_ptr);
                let tray_icon = tray_window
                    .as_ref()
                    .map(|win| OwnedTrayIcon::create(win.hwnd));

                // 3. Native Win32 Edge Dock + Z-Order Keeper.
                let dock_inner = Arc::clone(&inner);
                let dock = match EdgeDock::create(initial_dock, move |event| match event {
                    EdgeDockEvent::TogglePopup { side, dock_rect } => {
                        *dock_inner
                            .last_dock_rect
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = Some(dock_rect);
                        dock_inner.emit(NativeShellEvent::ToggleRequested(
                            AnchorTrigger::EdgeDock { side, dock_rect },
                        ));
                    }
                    EdgeDockEvent::PositionChanged { side, y_ratio } => {
                        let mut next = dock_inner.state.config_snapshot().edge_dock;
                        next.side = side;
                        next.y_ratio = y_ratio;
                        let _ = dock_inner.state.update_edge_dock(&next);
                        dock_inner
                            .emit(NativeShellEvent::EdgeDockPositionChanged { side, y_ratio });
                    }
                }) {
                    Ok(dock) => {
                        if let Some(rect) = dock.current_rect() {
                            *inner
                                .last_dock_rect
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner) = Some(rect);
                        }
                        Some(dock)
                    }
                    Err(err) => {
                        inner.emit_warning(format!("Could not initialize Edge Dock: {err}"));
                        None
                    }
                };

                let _z_keeper = dock
                    .as_ref()
                    .and_then(|d| match ZOrderKeeper::start(d.hwnd()) {
                        Ok(keeper) => Some(keeper),
                        Err(err) => {
                            inner.emit_warning(format!(
                                "Edge Dock Z-Order Keeper could not start: {err}"
                            ));
                            None
                        }
                    });

                // 4. Pump Win32 messages.
                let mut msg = MSG::default();
                // SAFETY: Standard Win32 thread message loop.
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                    match msg.message {
                        WM_HOTKEY => {
                            let id = msg.wParam.0 as i32;
                            match id {
                                HOTKEY_TRANSLATE_SELECTION => {
                                    inner.trigger_translate_selection_async();
                                }
                                HOTKEY_OPEN_WORDBOOK => {
                                    let trigger = inner.preferred_dock_trigger();
                                    inner.emit(NativeShellEvent::OpenWordbook(trigger));
                                }
                                HOTKEY_SNAP_OCR => {
                                    inner.trigger_snap_ocr_async();
                                }
                                _ => {}
                            }
                        }
                        WM_PLATFORM_COMMAND => {
                            let mut should_exit = false;
                            while let Ok(cmd) = cmd_rx.try_recv() {
                                match cmd {
                                    BridgeCommand::UpdateEdgeDock(cfg) => {
                                        if let Some(ref d) = dock {
                                            d.update_config(&cfg);
                                            if let Some(rect) = d.current_rect() {
                                                *inner
                                                    .last_dock_rect
                                                    .lock()
                                                    .unwrap_or_else(PoisonError::into_inner) =
                                                    Some(rect);
                                            }
                                        }
                                    }
                                    BridgeCommand::UpdateShortcuts(next) => {
                                        let previous = ShortcutConfig {
                                            translate_selection: owned_hotkeys[0].spec.clone(),
                                            open_wordbook: owned_hotkeys[1].spec.clone(),
                                            snap_ocr: owned_hotkeys[2].spec.clone(),
                                        };
                                        // Release previous bindings before re-registering so swapping
                                        // two actions does not self-conflict inside Win32.
                                        owned_hotkeys =
                                            register_all_hotkeys(&next, &previous, &inner);
                                    }
                                    BridgeCommand::Shutdown => should_exit = true,
                                    BridgeCommand::TriggerSnapOcr => {}
                                }
                            }
                            if should_exit {
                                break;
                            }
                        }
                        _ => {
                            // SAFETY: Dispatches messages to EdgeDock and hidden tray window.
                            unsafe {
                                let _ = TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                        }
                    }
                }

                // Explicit RAII teardown order.
                drop(_z_keeper);
                drop(dock);
                drop(tray_icon);
                drop(tray_window);
                // SAFETY: Reclaims TrayContext allocated before `create_tray_message_window`.
                unsafe {
                    drop(Box::from_raw(tray_ctx_ptr));
                }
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
                self.emit_warning(format!("Selection Mini-Capsule could not start: {err}"));
                return;
            }
        };

        let hook = match SelectionHookHandle::start(sel_tx) {
            Ok(handle) => handle,
            Err(err) => {
                self.emit_warning(format!("Selection hook could not start: {err}"));
                return;
            }
        };

        *self
            .selection_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(hook);

        let capsule_for_sel = Arc::clone(&capsule);
        let inner_for_sel = Arc::clone(self);
        if let Ok(sel_thread) = thread::Builder::new()
            .name("gliss-native-sel-router".to_owned())
            .spawn(move || {
                while let Ok(event) = sel_rx.recv() {
                    if inner_for_sel.shutdown_flag.load(Ordering::Acquire) {
                        break;
                    }
                    match event {
                        SelectionHookEvent::SelectionReady {
                            anchor,
                            preview_text,
                        } => {
                            if inner_for_sel.state.config_snapshot().selection_pill_enabled {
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

        let inner_for_cap = Arc::clone(self);
        if let Ok(cap_thread) = thread::Builder::new()
            .name("gliss-native-cap-router".to_owned())
            .spawn(move || {
                while let Ok(action) = cap_rx.recv() {
                    if inner_for_cap.shutdown_flag.load(Ordering::Acquire) {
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
                            let inner_rt = Arc::clone(&inner_for_cap);
                            thread::spawn(move || {
                                let extracted = match preview_text.filter(|t| !t.trim().is_empty())
                                {
                                    Some(text) => Ok(text),
                                    None => extract_selected_text(false),
                                };
                                match extracted {
                                    Ok(text) => inner_rt.emit(NativeShellEvent::OpenTranslate {
                                        trigger,
                                        text: Some(text),
                                        open_empty_notice: false,
                                    }),
                                    Err(err) if err.code == ErrorCode::ElevatedWindowRestricted => {
                                        inner_rt
                                            .emit(NativeShellEvent::OpenElevatedNotice(trigger));
                                    }
                                    Err(_) => inner_rt.emit(NativeShellEvent::OpenTranslate {
                                        trigger,
                                        text: None,
                                        open_empty_notice: true,
                                    }),
                                }
                            });
                        }
                        CapsuleAction::SaveWord { preview_text, .. } => {
                            inner_for_cap.save_selection_silently(preview_text);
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

        if let Ok(owned) = Arc::try_unwrap(capsule) {
            *self
                .mini_capsule
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(owned);
        }
    }

    fn shutdown(&self) {
        if self.shutdown_flag.swap(true, Ordering::AcqRel) {
            return;
        }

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

        self.post_platform_command(BridgeCommand::Shutdown);
        let tid = *self
            .platform_tid
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if tid != 0 {
            // SAFETY: Posts `WM_QUIT` to exit `GetMessageW` on our platform thread.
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

fn ensure_tray_class_registered() -> Result<HINSTANCE, GlissError> {
    static CLASS_REG: OnceLock<Result<(), GlissError>> = OnceLock::new();
    // SAFETY: Queries current module handle.
    let hmod = unsafe { GetModuleHandleW(None) }.map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("GetModuleHandleW failed: {err}"),
        )
    })?;
    let hinstance = HINSTANCE(hmod.0);

    let reg = CLASS_REG.get_or_init(|| {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance,
            lpszClassName: TRAY_WINDOW_CLASS,
            ..Default::default()
        };
        // SAFETY: Valid WNDCLASSEXW struct for hidden tray message window.
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            Err(GlissError::new(
                ErrorCode::Platform,
                "RegisterClassExW failed for tray window",
            ))
        } else {
            Ok(())
        }
    });

    reg.clone().map(|()| hinstance)
}

fn create_tray_message_window(ctx_ptr: *mut TrayContext) -> Option<OwnedTrayWindow> {
    let hinstance = ensure_tray_class_registered().ok()?;
    // SAFETY: Creates a hidden top-level popup window on the platform thread for Shell_NotifyIconW.
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            TRAY_WINDOW_CLASS,
            w!("GlissTrayOwner"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            Some(ctx_ptr.cast::<c_void>()),
        )
    }
    .ok()?;
    if hwnd.is_invalid() {
        return None;
    }
    // SAFETY: Stores raw `TrayContext` pointer in `GWLP_USERDATA` owned by `start_platform_shell_thread`.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
    }
    Some(OwnedTrayWindow { hwnd })
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_TRAY_CALLBACK {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayContext;
        if !ptr.is_null() {
            let ctx = &*ptr;
            let mouse_msg = lparam.0 as u32;
            match mouse_msg {
                WM_LBUTTONUP => {
                    let trigger = ctx.inner.preferred_dock_trigger();
                    ctx.inner.emit(NativeShellEvent::ToggleRequested(trigger));
                }
                WM_RBUTTONUP => {
                    show_tray_context_menu(hwnd, &ctx.inner);
                }
                _ => {}
            }
        }
        return LRESULT(0);
    }
    if msg == WM_DESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn append_menu_item(menu: HMENU, flags: u32, id: usize, label: &str) {
    let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `menu` is a valid HMENU and `wide` is NUL-terminated.
    unsafe {
        let _ = AppendMenuW(
            menu,
            windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS(flags),
            id,
            PCWSTR(wide.as_ptr()),
        );
    }
}

fn show_tray_context_menu(hwnd: HWND, inner: &Arc<BridgeInner>) {
    // SAFETY: Creates a popup menu destroyed before returning.
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };

    let dock_side = inner.state.config_snapshot().edge_dock.side;
    append_menu_item(menu, MF_STRING.0, ID_TRAY_OPEN_GLISS, "Open Gliss");
    append_menu_item(menu, MF_STRING.0, ID_TRAY_WORDBOOK, "Wordbook");
    append_menu_item(menu, MF_STRING.0, ID_TRAY_SETTINGS, "Settings");
    append_menu_item(menu, MF_SEPARATOR.0, 0, "");
    append_menu_item(
        menu,
        MF_STRING.0
            | if dock_side == DockSide::Left {
                MF_CHECKED.0
            } else {
                MF_UNCHECKED.0
            },
        ID_TRAY_DOCK_LEFT,
        "Dock Left",
    );
    append_menu_item(
        menu,
        MF_STRING.0
            | if dock_side == DockSide::Right {
                MF_CHECKED.0
            } else {
                MF_UNCHECKED.0
            },
        ID_TRAY_DOCK_RIGHT,
        "Dock Right",
    );
    append_menu_item(menu, MF_SEPARATOR.0, 0, "");
    append_menu_item(menu, MF_STRING.0, ID_TRAY_QUIT, "Quit");

    let mut pt = POINT::default();
    // SAFETY: Read-only Win32 cursor query + standard TrackPopupMenuEx foreground sequence.
    let cmd_id = unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let selected = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_LEFTALIGN | TPM_BOTTOMALIGN).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        selected.0 as usize
    };

    if cmd_id != 0 {
        inner.handle_tray_menu_selection(cmd_id);
    }
}

fn point_in_monolith_g(px: f32, py: f32) -> bool {
    let mut inside = false;
    let n = MONOLITH_G_VERTICES.len();
    let mut j = n - 1;
    for (i, &(xi, yi)) in MONOLITH_G_VERTICES.iter().enumerate() {
        let (xj, yj) = MONOLITH_G_VERTICES[j];
        let crosses = (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi;
        if crosses {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn create_monolith_tray_icon() -> Option<OwnedIcon> {
    const SIZE: i32 = 32;
    let mut bmi: BITMAPINFO = unsafe { zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: SIZE,
        biHeight: -SIZE,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut bits_ptr: *mut c_void = null_mut();
    // SAFETY: Allocates a 32x32 32-bpp DIB section for the tray HICON.
    let hbm_color: HBITMAP =
        unsafe { CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) }
            .ok()?;
    if bits_ptr.is_null() {
        unsafe {
            let _ = DeleteObject(hbm_color);
        }
        return None;
    }

    // SAFETY: `bits_ptr` covers `SIZE * SIZE` BGRA u32 pixels.
    let pixels =
        unsafe { std::slice::from_raw_parts_mut(bits_ptr as *mut u32, (SIZE * SIZE) as usize) };
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = (x as f32 + 0.5) - 16.0;
            let fy = (y as f32 + 0.5) - 16.0;
            let r = (fx * fx + fy * fy).sqrt();
            let gx = x as f32 - 3.5;
            let gy = y as f32 - 3.5;

            let pixel = if r > 15.0 {
                0x00_00_00_00
            } else if point_in_monolith_g(gx, gy) {
                0xFF_F5_F5_F5
            } else if r > 13.8 {
                0xFF_52_52_52
            } else {
                0xFF_1E_1E_1E
            };
            pixels[(y * SIZE + x) as usize] = pixel;
        }
    }

    // SAFETY: Creates a 1-bpp monochrome mask bitmap and builds an HICON via `CreateIconIndirect`.
    let hbm_mask: HBITMAP = unsafe { CreateBitmap(SIZE, SIZE, 1, 1, None) };
    let icon_info = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = unsafe { CreateIconIndirect(&icon_info) }.ok();
    unsafe {
        let _ = DeleteObject(hbm_color);
        if !hbm_mask.is_invalid() {
            let _ = DeleteObject(hbm_mask);
        }
    }
    hicon.map(OwnedIcon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_win32_hotkey_maps_all_modifier_combinations() {
        let alt_q = parse_shortcut("Alt+Q").expect("Alt+Q");
        assert_eq!(to_win32_hotkey(&alt_q), (MOD_NOREPEAT | MOD_ALT, 0x51));

        let alt_shift_q = parse_shortcut("Alt+Shift+Q").expect("Alt+Shift+Q");
        assert_eq!(
            to_win32_hotkey(&alt_shift_q),
            (MOD_NOREPEAT | MOD_ALT | MOD_SHIFT, 0x51)
        );

        let all_mods = parse_shortcut("Ctrl+Alt+Win+F9").expect("Ctrl+Alt+Win+F9");
        assert_eq!(
            to_win32_hotkey(&all_mods),
            (MOD_NOREPEAT | MOD_CONTROL | MOD_ALT | MOD_WIN, 0x78)
        );
    }

    #[test]
    fn bounded_event_channel_caps_at_256_and_drops_via_try_send() {
        assert_eq!(BRIDGE_EVENT_CHANNEL_CAPACITY, 256);
        let (tx, mut rx) = tokio_mpsc::channel::<NativeShellEvent>(BRIDGE_EVENT_CHANNEL_CAPACITY);
        for _ in 0..BRIDGE_EVENT_CHANNEL_CAPACITY {
            tx.try_send(NativeShellEvent::WordSavedSilently)
                .expect("queue fits within capacity");
        }
        assert!(matches!(
            tx.try_send(NativeShellEvent::WordSavedSilently),
            Err(TrySendError::Full(_))
        ));
        assert!(rx.try_recv().is_ok());
        tx.try_send(NativeShellEvent::WordSavedSilently)
            .expect("slot freed after recv");
    }
}
