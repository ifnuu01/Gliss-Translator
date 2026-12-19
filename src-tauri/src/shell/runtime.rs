//! Shared `ShellRuntime` coordinating the main WebView2 popup, animations, pin state,
//! idle suspend watcher, and graceful shutdown.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Position};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostThreadMessageW, WM_QUIT};

use gliss_core::ipc::AppState;
use gliss_core::platform::mini_capsule::{DismissReason, MiniCapsuleHandle};
use gliss_core::platform::selection_hook::SelectionHookHandle;
use gliss_core::platform::window_shell::{
    compute_popup_anchor, monitor_metrics_for_point, AnchorTrigger, BlurAction, PointPx,
    PopupAnchorRequest, RectPx, SizePx, ToggleAction, WindowCoordinator,
};

use crate::platform::window_shell::{resume_webview, try_suspend_webview};

use super::bridge::{bump_hide_seq, should_commit_delayed_hide};
use super::hotkeys::{should_reposition_on_view_switch, spawn_platform_shell_thread};
use super::selection_pipeline::start_selection_and_capsule_pipeline;
use super::{
    OpenTranslatePayload, PlatformCommand, StatusWarningPayload, EVENT_CHECK_UPDATES,
    EVENT_CONFIG_UPDATED, EVENT_ELEVATED_RESTRICTED, EVENT_OPEN_SETTINGS, EVENT_OPEN_TRANSLATE,
    EVENT_OPEN_WORDBOOK, EVENT_STATUS_WARNING, EVENT_WINDOW_ANIMATE_IN, EVENT_WINDOW_ANIMATE_OUT,
    HIDE_ANIMATION_DELAY_MS, IDLE_SUSPEND_POLL_SECS, MAIN_WINDOW_LABEL, WM_PLATFORM_COMMAND,
};

/// Shared runtime controller coordinating the main WebView2 popup, Edge Dock, Selection Hook,
/// Mini-Capsule, Z-Order Keeper, global hotkeys, and 180s idle WebView2 suspend timer.
pub(crate) struct ShellRuntime {
    app: AppHandle,
    clock_start: Instant,
    coordinator: Arc<Mutex<WindowCoordinator>>,
    last_dock_rect: Mutex<Option<RectPx>>,
    platform_tid: Mutex<u32>,
    platform_tx: Mutex<Option<Sender<PlatformCommand>>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    selection_hook: Mutex<Option<SelectionHookHandle>>,
    mini_capsule: Mutex<Option<Arc<MiniCapsuleHandle>>>,
    hide_seq: Arc<AtomicU64>,
    shutdown_flag: AtomicBool,
    shutdown_pair: (Mutex<bool>, Condvar),
}

impl ShellRuntime {
    pub(crate) fn new(app: AppHandle) -> Arc<Self> {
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

    pub(crate) fn app(&self) -> &AppHandle {
        &self.app
    }

    pub(crate) fn coordinator(&self) -> &Arc<Mutex<WindowCoordinator>> {
        &self.coordinator
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shutdown_flag.load(Ordering::Acquire)
    }

    pub(crate) fn set_pinned_state(&self, pinned: bool, current_origin: Option<PointPx>) {
        let mut guard = self
            .coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.set_pinned(pinned, current_origin);
    }

    pub(crate) fn set_last_dock_rect(&self, rect: RectPx) {
        *self
            .last_dock_rect
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(rect);
    }

    pub(crate) fn set_platform_tid(&self, tid: u32) {
        *self
            .platform_tid
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = tid;
    }

    pub(crate) fn set_platform_tx(&self, tx: Sender<PlatformCommand>) {
        *self
            .platform_tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(tx);
    }

    pub(crate) fn set_selection_hook(&self, hook: SelectionHookHandle) {
        *self
            .selection_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(hook);
    }

    pub(crate) fn set_mini_capsule(&self, capsule: Arc<MiniCapsuleHandle>) {
        *self
            .mini_capsule
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(capsule);
    }

    pub(crate) fn push_thread(&self, handle: JoinHandle<()>) {
        self.threads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
    }

    fn now_ms(&self) -> u64 {
        self.clock_start.elapsed().as_millis() as u64
    }

    pub(crate) fn current_cursor() -> PointPx {
        let mut pt = POINT::default();
        // SAFETY: Standard read-only Win32 cursor query.
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            PointPx::new(pt.x, pt.y)
        } else {
            PointPx::new(0, 0)
        }
    }

    pub(crate) fn preferred_dock_trigger(&self) -> AnchorTrigger {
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

    pub(crate) fn run_on_main_window<F>(&self, task: F)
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
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(HIDE_ANIMATION_DELAY_MS)).await;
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

    pub(crate) fn is_main_window_visible(&self) -> bool {
        self.coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_visible()
    }

    pub(crate) fn show_explicit(&self, trigger: AnchorTrigger) {
        let needs_resume = self
            .coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_explicit_show();
        self.position_and_show_main(trigger, needs_resume);
    }

    pub(crate) fn hide_explicit(&self) {
        self.coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_explicit_hide(self.now_ms());
        self.begin_smooth_hide();
    }

    pub(crate) fn handle_toggle(&self, trigger: AnchorTrigger) {
        let action = self
            .coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_toggle(self.now_ms());
        match action {
            ToggleAction::Show { needs_resume } => {
                self.position_and_show_main(trigger, needs_resume);
            }
            ToggleAction::Hide => self.begin_smooth_hide(),
            ToggleAction::SuppressRecentBlur => {}
        }
    }

    pub(crate) fn handle_blur(&self) {
        let action = self
            .coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .on_blur(self.now_ms());
        if action == BlurAction::Hide {
            self.begin_smooth_hide();
        }
    }

    pub(crate) fn handle_window_moved(&self, pos: PhysicalPosition<i32>) {
        let mut guard = self
            .coordinator
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.is_pinned() {
            guard.record_user_origin(PointPx::new(pos.x, pos.y));
        }
    }

    fn focus_or_show_for_event(&self, trigger: AnchorTrigger) {
        if should_reposition_on_view_switch(self.is_main_window_visible()) {
            self.show_explicit(trigger);
        } else {
            let _ = bump_hide_seq(&self.hide_seq);
            self.run_on_main_window(|window| {
                let _ = window.set_focus();
            });
        }
    }

    pub(crate) fn open_translate_view(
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

    pub(crate) fn open_wordbook_view(&self, trigger: AnchorTrigger) {
        self.focus_or_show_for_event(trigger);
        let _ = self.app.emit(EVENT_OPEN_WORDBOOK, ());
    }

    pub(crate) fn open_settings_view(&self, trigger: AnchorTrigger) {
        self.focus_or_show_for_event(trigger);
        let _ = self.app.emit(EVENT_OPEN_SETTINGS, ());
    }

    pub(crate) fn open_check_updates_view(&self, trigger: AnchorTrigger) {
        self.focus_or_show_for_event(trigger);
        let _ = self.app.emit(EVENT_CHECK_UPDATES, ());
    }

    pub(crate) fn open_elevated_notice(&self, trigger: AnchorTrigger) {
        self.show_explicit(trigger);
        let _ = self.app.emit(EVENT_ELEVATED_RESTRICTED, ());
    }

    pub(crate) fn emit_status_warning(&self, message: String) {
        tracing::warn!("{message}");
        let _ = self
            .app
            .emit(EVENT_STATUS_WARNING, StatusWarningPayload { message });
    }

    pub(crate) fn send_platform_command(&self, cmd: PlatformCommand) {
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

    pub(crate) fn toggle_edge_dock_enabled(&self) {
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

    pub(crate) fn start_background_services(self: &Arc<Self>) {
        spawn_platform_shell_thread(self);
        start_selection_and_capsule_pipeline(self);
        self.start_idle_suspend_watcher();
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
                        coord.should_try_suspend(now) && coord.mark_suspend_requested()
                    };

                    if should_suspend {
                        if let Some(window) = runtime.app.get_webview_window(MAIN_WINDOW_LABEL) {
                            let rt_cb = Arc::clone(&runtime);
                            if try_suspend_webview(&window, move |succeeded| {
                                rt_cb
                                    .coordinator
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .on_suspend_completed(succeeded);
                            })
                            .is_err()
                            {
                                runtime
                                    .coordinator
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .on_suspend_completed(false);
                            }
                        }
                    }
                }
            })
        {
            self.push_thread(handle);
        }
    }

    pub(crate) fn shutdown(&self) {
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

        // Stop selection hook and mini-capsule threads explicitly via RAII Drop.
        let _ = self
            .selection_hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(capsule) = self
            .mini_capsule
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            capsule.dismiss(DismissReason::Explicit);
            drop(capsule);
        }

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
