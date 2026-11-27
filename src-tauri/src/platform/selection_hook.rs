//! Out-of-context Win32 `SetWinEventHook` selection watcher.
//!
//! Strictly uses ONLY `EVENT_OBJECT_TEXTSELECTIONCHANGED` and `EVENT_SYSTEM_SCROLLINGSTART`
//! with `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS`. Low-level global hooks
//! (`WH_MOUSE_LL`, `WH_KEYBOARD_LL`) are never installed, and foreground process/app names are
//! never queried or stored.

use std::cell::RefCell;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetCursorInfo, GetCursorPos, KillTimer, LoadCursorW, PeekMessageW,
    PostThreadMessageW, SetTimer, TranslateMessage, CURSORINFO, CURSOR_SHOWING,
    EVENT_OBJECT_TEXTSELECTIONCHANGED, EVENT_SYSTEM_SCROLLINGSTART, IDC_IBEAM, MSG, PM_REMOVE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT, WM_TIMER,
};

use crate::ipc::{ErrorCode, GlossaError};
use crate::platform::extractor::{is_noise_or_empty, try_extract_via_uia};

/// Debounce window before emitting a selection event to prevent jitter while dragging.
pub const SELECTION_DEBOUNCE_MS: u64 = 80;

/// Win32 timer identifier used internally on the hook thread to flush debounced selections.
const DEBOUNCE_TIMER_ID: usize = 0x7424;

/// Screen coordinate anchor for a detected text selection (never contains process/app names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionPoint {
    pub x: i32,
    pub y: i32,
}

/// Event emitted by the selection watcher toward the coordinator and Selection Mini-Capsule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionHookEvent {
    /// Debounced text selection ready for the Selection Mini-Capsule.
    /// `preview_text` is populated when `IUIAutomationTextPattern` yields text directly.
    SelectionReady {
        anchor: SelectionPoint,
        preview_text: Option<String>,
    },
    /// Active scroll detected via `EVENT_SYSTEM_SCROLLINGSTART`; dismiss any visible capsule.
    ScrollDismiss,
}

/// Pure debounce state machine for `EVENT_OBJECT_TEXTSELECTIONCHANGED` and scroll cancellation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionDebouncer {
    debounce_ms: u64,
    pending_since_ms: Option<u64>,
    pending_anchor: Option<SelectionPoint>,
}

impl SelectionDebouncer {
    pub fn new(debounce_ms: u64) -> Self {
        Self {
            debounce_ms,
            pending_since_ms: None,
            pending_anchor: None,
        }
    }

    /// Records a new selection change event, resetting the debounce timer.
    pub fn on_selection_changed(&mut self, now_ms: u64, anchor: SelectionPoint) {
        self.pending_since_ms = Some(now_ms);
        self.pending_anchor = Some(anchor);
    }

    /// Cancels any pending debounced selection when scrolling begins.
    pub fn on_scroll_start(&mut self) {
        self.pending_since_ms = None;
        self.pending_anchor = None;
    }

    /// Returns `Some(anchor)` once at least `debounce_ms` has elapsed since the latest event.
    pub fn poll_ready(&mut self, now_ms: u64) -> Option<SelectionPoint> {
        let since = self.pending_since_ms?;
        if now_ms.saturating_sub(since) >= self.debounce_ms {
            self.pending_since_ms = None;
            return self.pending_anchor.take();
        }
        None
    }

    pub fn has_pending(&self) -> bool {
        self.pending_since_ms.is_some()
    }
}

/// Pure check verifying that the active cursor is visible and matches `IDC_IBEAM`.
pub fn is_ibeam_cursor_match(showing: bool, current_cursor: isize, ibeam_cursor: isize) -> bool {
    showing && current_cursor != 0 && current_cursor == ibeam_cursor
}

/// Pure filter deciding whether candidate selection text should surface the Selection Mini-Capsule.
///
/// - `Some(text)` from UIA is accepted only if it is not empty and not pure code/symbol noise.
/// - `None` (target app does not expose UIA text directly) is allowed through so the capsule can
///   appear after I-beam verification and trigger clipboard extraction only if the user clicks it.
pub fn should_surface_selection(uia_text: Option<&str>) -> bool {
    match uia_text {
        Some(text) => !is_noise_or_empty(text),
        None => true,
    }
}

/// Queries Win32 `GetCursorInfo()` and verifies the active cursor is `IDC_IBEAM`.
pub fn is_cursor_ibeam() -> bool {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` is initialized to `size_of::<CURSORINFO>()`.
    if unsafe { GetCursorInfo(&mut info) }.is_err() {
        return false;
    }
    // SAFETY: Loading the standard system I-beam cursor handle.
    let Ok(ibeam) = (unsafe { LoadCursorW(None, IDC_IBEAM) }) else {
        return false;
    };
    let showing = (info.flags.0 & CURSOR_SHOWING.0) != 0;
    is_ibeam_cursor_match(showing, info.hCursor.0 as isize, ibeam.0 as isize)
}

fn current_cursor_point() -> SelectionPoint {
    let mut pt = POINT::default();
    // SAFETY: Read-only Win32 query for screen cursor coordinates.
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        SelectionPoint { x: pt.x, y: pt.y }
    } else {
        SelectionPoint { x: 0, y: 0 }
    }
}

/// RAII wrapper around `HWINEVENTHOOK` that guarantees `UnhookWinEvent` on drop.
struct OwnedWinEventHook(HWINEVENTHOOK);

impl OwnedWinEventHook {
    fn install(
        event_min: u32,
        event_max: u32,
        callback: unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32),
    ) -> Result<Self, GlossaError> {
        // SAFETY: Out-of-context WinEventHook requires no DLL injection and skips Glossa's own PID.
        let hook = unsafe {
            SetWinEventHook(
                event_min,
                event_max,
                None,
                Some(callback),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_invalid() || hook.0.is_null() {
            return Err(GlossaError::new(
                ErrorCode::Platform,
                format!("Failed to install SetWinEventHook for event 0x{event_min:04X}."),
            ));
        }
        Ok(Self(hook))
    }
}

impl Drop for OwnedWinEventHook {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Hook was created by SetWinEventHook on this thread.
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

/// Thread-local state accessed only on the dedicated WinEvent hook message-pump thread.
struct HookThreadState {
    started: Instant,
    debouncer: SelectionDebouncer,
    sender: Sender<SelectionHookEvent>,
    timer_id: usize,
}

impl HookThreadState {
    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn arm_debounce_timer(&mut self) {
        if self.timer_id != 0 {
            // SAFETY: Killing prior thread timer created on this thread.
            let _ = unsafe { KillTimer(None, self.timer_id) };
        }
        // SAFETY: Thread timer with `HWND = None` posts `WM_TIMER` to this thread's message queue.
        self.timer_id = unsafe { SetTimer(None, DEBOUNCE_TIMER_ID, SELECTION_DEBOUNCE_MS as u32, None) };
    }

    fn clear_debounce_timer(&mut self) {
        if self.timer_id != 0 {
            // SAFETY: Killing thread timer created on this thread.
            let _ = unsafe { KillTimer(None, self.timer_id) };
            self.timer_id = 0;
        }
    }
}

impl Drop for HookThreadState {
    fn drop(&mut self) {
        self.clear_debounce_timer();
    }
}

thread_local! {
    static HOOK_STATE: RefCell<Option<HookThreadState>> = const { RefCell::new(None) };
}

unsafe extern "system" fn win_event_callback(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else {
            return;
        };
        match event {
            EVENT_SYSTEM_SCROLLINGSTART => {
                state.debouncer.on_scroll_start();
                state.clear_debounce_timer();
                let _ = state.sender.send(SelectionHookEvent::ScrollDismiss);
            }
            EVENT_OBJECT_TEXTSELECTIONCHANGED => {
                let now_ms = state.now_ms();
                let anchor = current_cursor_point();
                state.debouncer.on_selection_changed(now_ms, anchor);
                state.arm_debounce_timer();
            }
            _ => {}
        }
    });
}

fn flush_debounced_selection() {
    let ready_anchor = HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let state = borrow.as_mut()?;
        let now_ms = state.now_ms();
        let anchor = state.debouncer.poll_ready(now_ms)?;
        state.clear_debounce_timer();
        Some(anchor)
    });

    let Some(anchor) = ready_anchor else {
        return;
    };

    // Gate on I-beam cursor verification before reading UIA selection.
    if !is_cursor_ibeam() {
        return;
    }

    // Attempt lightweight UIA read; skip empty or pure-code-symbol text immediately.
    let uia_text = try_extract_via_uia().ok().flatten();
    if !should_surface_selection(uia_text.as_deref()) {
        return;
    }

    HOOK_STATE.with(|slot| {
        if let Some(state) = slot.borrow().as_ref() {
            let _ = state.sender.send(SelectionHookEvent::SelectionReady {
                anchor,
                preview_text: uia_text,
            });
        }
    });
}

/// Running handle for the out-of-context selection hook thread.
///
/// Dropping this handle posts `WM_QUIT` to the hook thread, unhooks both `HWINEVENTHOOK`s via RAII,
/// and joins the thread cleanly.
pub struct SelectionHookHandle {
    thread_id: u32,
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl SelectionHookHandle {
    /// Starts the selection hook watcher on a dedicated Win32 message-pump thread.
    pub fn start(sender: Sender<SelectionHookEvent>) -> Result<Self, GlossaError> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop_flag);
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, GlossaError>>();

        let join_handle = thread::Builder::new()
            .name("glossa-selection-hook".to_owned())
            .spawn(move || {
                // SAFETY: Reading current Win32 thread identifier for shutdown signaling.
                let tid = unsafe { GetCurrentThreadId() };

                let selection_hook = match OwnedWinEventHook::install(
                    EVENT_OBJECT_TEXTSELECTIONCHANGED,
                    EVENT_OBJECT_TEXTSELECTIONCHANGED,
                    win_event_callback,
                ) {
                    Ok(h) => h,
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                        return;
                    }
                };

                let scroll_hook = match OwnedWinEventHook::install(
                    EVENT_SYSTEM_SCROLLINGSTART,
                    EVENT_SYSTEM_SCROLLINGSTART,
                    win_event_callback,
                ) {
                    Ok(h) => h,
                    Err(err) => {
                        drop(selection_hook);
                        let _ = ready_tx.send(Err(err));
                        return;
                    }
                };

                HOOK_STATE.with(|slot| {
                    *slot.borrow_mut() = Some(HookThreadState {
                        started: Instant::now(),
                        debouncer: SelectionDebouncer::new(SELECTION_DEBOUNCE_MS),
                        sender,
                        timer_id: 0,
                    });
                });

                // Force message queue creation before announcing readiness to the parent thread.
                let mut init_msg = MSG::default();
                // SAFETY: Non-blocking PeekMessage ensures the thread message queue exists.
                let _ = unsafe { PeekMessageW(&mut init_msg, None, 0, 0, PM_REMOVE) };

                let _ = ready_tx.send(Ok(tid));

                let mut msg = MSG::default();
                while !stop_worker.load(Ordering::Acquire) {
                    // SAFETY: Standard blocking Win32 message retrieval for out-of-context hooks.
                    let status = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetMessageW(
                            &mut msg, None, 0, 0,
                        )
                    };
                    if status.0 <= 0 {
                        break;
                    }
                    if msg.message == WM_TIMER {
                        flush_debounced_selection();
                        continue;
                    }
                    // SAFETY: Translating and dispatching standard thread messages.
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Clear thread-local timer and drop both RAII WinEventHooks before thread exit.
                HOOK_STATE.with(|slot| {
                    let _ = slot.borrow_mut().take();
                });
                drop(scroll_hook);
                drop(selection_hook);
            })
            .map_err(|err| {
                GlossaError::new(
                    ErrorCode::Platform,
                    format!("Failed to spawn selection hook thread: {err}"),
                )
            })?;

        let thread_id = ready_rx.recv().map_err(|_| {
            GlossaError::new(
                ErrorCode::Platform,
                "Selection hook thread exited before initialization completed.",
            )
        })??;

        Ok(Self {
            thread_id,
            stop_flag,
            join_handle: Some(join_handle),
        })
    }

    /// Explicitly stops and joins the selection hook thread.
    pub fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if self.thread_id != 0 {
            // SAFETY: Posting WM_QUIT wakes GetMessageW cleanly on the hook thread.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            self.thread_id = 0;
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SelectionHookHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debouncer_coalesces_events_within_80ms_and_emits_after_threshold() {
        let mut debouncer = SelectionDebouncer::new(SELECTION_DEBOUNCE_MS);
        let p1 = SelectionPoint { x: 100, y: 200 };
        let p2 = SelectionPoint { x: 145, y: 200 };

        debouncer.on_selection_changed(1000, p1);
        assert_eq!(debouncer.poll_ready(1050), None);

        // Newer event resets the 80ms clock.
        debouncer.on_selection_changed(1050, p2);
        assert_eq!(debouncer.poll_ready(1129), None);
        assert_eq!(debouncer.poll_ready(1130), Some(p2));
        // Emits only once per settled selection.
        assert_eq!(debouncer.poll_ready(1200), None);
    }

    #[test]
    fn scroll_start_cancels_pending_debounced_selection() {
        let mut debouncer = SelectionDebouncer::new(SELECTION_DEBOUNCE_MS);
        debouncer.on_selection_changed(500, SelectionPoint { x: 40, y: 60 });
        assert!(debouncer.has_pending());

        debouncer.on_scroll_start();
        assert!(!debouncer.has_pending());
        assert_eq!(debouncer.poll_ready(700), None);
    }

    #[test]
    fn ibeam_cursor_check_requires_visible_matching_handle() {
        assert!(is_ibeam_cursor_match(true, 0x1002, 0x1002));
        assert!(!is_ibeam_cursor_match(false, 0x1002, 0x1002));
        assert!(!is_ibeam_cursor_match(true, 0x1001, 0x1002));
        assert!(!is_ibeam_cursor_match(true, 0, 0));
    }

    #[test]
    fn selection_surface_filter_blocks_empty_and_pure_code_symbols() {
        assert!(!should_surface_selection(Some("")));
        assert!(!should_surface_selection(Some("   ")));
        assert!(!should_surface_selection(Some("() => {};")));
        assert!(should_surface_selection(Some("ephemeral")));
        assert!(should_surface_selection(Some("selamat pagi")));
        // None means UIA was unavailable; allow capsule so user click can trigger clipboard fallback.
        assert!(should_surface_selection(None));
    }
}
