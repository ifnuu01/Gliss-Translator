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
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetCursorInfo, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
    KillTimer, LoadCursorW, PeekMessageW, PostThreadMessageW, SetTimer, TranslateMessage,
    CURSORINFO, CURSOR_SHOWING, EVENT_OBJECT_TEXTSELECTIONCHANGED, EVENT_SYSTEM_SCROLLINGSTART,
    IDC_IBEAM, MSG, PM_REMOVE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT, WM_TIMER,
};

use crate::ipc::{ErrorCode, GlissError};
use crate::platform::extractor::{is_noise_or_empty, try_extract_via_uia_with_rect_points};
use crate::platform::mini_capsule::{scale_dip, ScreenRect};
use crate::platform::window_shell::{monitor_metrics_for_point, PointPx, BASE_DPI};

/// Debounce window before emitting a selection event to prevent jitter while dragging.
pub const SELECTION_DEBOUNCE_MS: u64 = 80;

/// Polling cadence in milliseconds for pointer drag/double-click selection gesture detection.
pub const GESTURE_POLL_INTERVAL_MS: u32 = 20;

/// Minimum pointer drag travel in physical pixels required to trigger a drag-selection candidate.
pub const GESTURE_DRAG_MIN_PX: i32 = 6;

/// Maximum elapsed time in milliseconds between two clicks to count as a double-click selection.
pub const GESTURE_DOUBLE_CLICK_MS: u64 = 450;

/// Maximum distance in physical pixels between two clicks to count as a double-click selection.
pub const GESTURE_DOUBLE_CLICK_MAX_DIST_PX: i32 = 6;

/// Vertical half-padding in DIPs (`+/-16` DIP) applied when UIA bounding rect is unavailable so
/// the Selection Mini-Capsule clears the highlighted text line cleanly.
pub const CURSOR_ANCHOR_HALF_HEIGHT_DIP: i32 = 16;

/// Vertical padding in DIPs (`+/-18` DIP) applied around drag selection bounds when UIA
/// `GetBoundingRectangles` is unavailable so multi-line drags never get overlapped by the capsule.
pub const DRAG_ANCHOR_PAD_DIP: i32 = 18;

/// Win32 timer identifier used internally on the hook thread to flush debounced selections.
const DEBOUNCE_TIMER_ID: usize = 0x7424;

/// Win32 timer identifier used internally on the hook thread to poll pointer selection gestures.
const GESTURE_POLL_TIMER_ID: usize = 0x7426;

/// Screen coordinate point for a detected text selection (never contains process/app names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelectionPoint {
    pub x: i32,
    pub y: i32,
}

/// Event emitted by the selection watcher toward the coordinator and Selection Mini-Capsule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionHookEvent {
    /// Debounced text selection ready for the Selection Mini-Capsule.
    /// `anchor` is either the UIA text bounding box or a vertically padded cursor rect (`+/-16` DIP).
    /// `preview_text` is populated when `IUIAutomationTextPattern` yields text directly.
    SelectionReady {
        anchor: ScreenRect,
        preview_text: Option<String>,
    },
    /// Active scroll detected via `EVENT_SYSTEM_SCROLLINGSTART`; dismiss any visible capsule.
    ScrollDismiss,
}

/// Pure debounce state machine for selection events and scroll cancellation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionDebouncer {
    debounce_ms: u64,
    pending_since_ms: Option<u64>,
    pending_start: Option<SelectionPoint>,
    pending_anchor: Option<SelectionPoint>,
    pending_saw_ibeam: bool,
    pending_from_win_event: bool,
}

impl SelectionDebouncer {
    pub fn new(debounce_ms: u64) -> Self {
        Self {
            debounce_ms,
            pending_since_ms: None,
            pending_start: None,
            pending_anchor: None,
            pending_saw_ibeam: false,
            pending_from_win_event: false,
        }
    }

    /// Records a new selection change event, resetting the debounce timer.
    pub fn on_selection_changed(&mut self, now_ms: u64, anchor: SelectionPoint) {
        self.on_selection_changed_with_source(now_ms, None, anchor, false, false);
    }

    /// Records a new selection change event along with whether an I-beam cursor was observed.
    pub fn on_selection_changed_with_ibeam(
        &mut self,
        now_ms: u64,
        anchor: SelectionPoint,
        saw_ibeam: bool,
    ) {
        self.on_selection_changed_with_source(now_ms, None, anchor, saw_ibeam, false);
    }

    /// Records a selection change event with optional drag start coordinates and I-beam flag.
    pub fn on_selection_changed_with_drag(
        &mut self,
        now_ms: u64,
        start_pt: Option<SelectionPoint>,
        anchor: SelectionPoint,
        saw_ibeam: bool,
    ) {
        self.on_selection_changed_with_source(now_ms, start_pt, anchor, saw_ibeam, false);
    }

    /// Records a selection change event with optional drag start coordinates, I-beam flag,
    /// and whether a native `EVENT_OBJECT_TEXTSELECTIONCHANGED` notification was observed.
    pub fn on_selection_changed_with_source(
        &mut self,
        now_ms: u64,
        start_pt: Option<SelectionPoint>,
        anchor: SelectionPoint,
        saw_ibeam: bool,
        from_win_event: bool,
    ) {
        self.pending_since_ms = Some(now_ms);
        if start_pt.is_some() {
            self.pending_start = start_pt;
        }
        self.pending_anchor = Some(anchor);
        self.pending_saw_ibeam = self.pending_saw_ibeam || saw_ibeam;
        self.pending_from_win_event = self.pending_from_win_event || from_win_event;
    }

    /// Cancels any pending debounced selection when scrolling begins.
    pub fn on_scroll_start(&mut self) {
        self.pending_since_ms = None;
        self.pending_start = None;
        self.pending_anchor = None;
        self.pending_saw_ibeam = false;
        self.pending_from_win_event = false;
    }

    /// Returns `Some(anchor)` once at least `debounce_ms` has elapsed since the latest event.
    pub fn poll_ready(&mut self, now_ms: u64) -> Option<SelectionPoint> {
        self.poll_ready_with_source(now_ms).map(|(_, pt, _, _)| pt)
    }

    /// Returns `Some((anchor, saw_ibeam))` once at least `debounce_ms` has elapsed.
    #[allow(dead_code)]
    pub fn poll_ready_with_ibeam(&mut self, now_ms: u64) -> Option<(SelectionPoint, bool)> {
        self.poll_ready_with_source(now_ms)
            .map(|(_, pt, saw_ibeam, _)| (pt, saw_ibeam))
    }

    /// Returns `Some((drag_start, anchor, saw_ibeam))` once at least `debounce_ms` has elapsed.
    pub fn poll_ready_with_drag(
        &mut self,
        now_ms: u64,
    ) -> Option<(Option<SelectionPoint>, SelectionPoint, bool)> {
        self.poll_ready_with_source(now_ms)
            .map(|(start_pt, pt, saw_ibeam, _)| (start_pt, pt, saw_ibeam))
    }

    /// Returns `Some((drag_start, anchor, saw_ibeam, from_win_event))` once `debounce_ms` elapsed.
    pub fn poll_ready_with_source(
        &mut self,
        now_ms: u64,
    ) -> Option<(Option<SelectionPoint>, SelectionPoint, bool, bool)> {
        let since = self.pending_since_ms?;
        if now_ms.saturating_sub(since) >= self.debounce_ms {
            self.pending_since_ms = None;
            let start_pt = self.pending_start.take();
            let saw_ibeam = self.pending_saw_ibeam;
            self.pending_saw_ibeam = false;
            let from_win_event = self.pending_from_win_event;
            self.pending_from_win_event = false;
            return self
                .pending_anchor
                .take()
                .map(|pt| (start_pt, pt, saw_ibeam, from_win_event));
        }
        None
    }

    pub fn has_pending(&self) -> bool {
        self.pending_since_ms.is_some()
    }
}

/// Candidate emitted by `PointerSelectionGesture` after a drag (`>= 6px`) or double-click release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureCandidate {
    pub start_pt: Option<SelectionPoint>,
    pub anchor: SelectionPoint,
    pub saw_ibeam: bool,
}

/// Pure pointer gesture detector polled on a 40ms timer (zero `WH_MOUSE_LL` / `WH_KEYBOARD_LL`).
///
/// Detects drag selections (`>= 6px`) and double-click word selections (`<= 450ms`, `<= 6px`),
/// ignores tiny single clicks (`< 6px`), and skips gestures whenever Gliss owns the foreground.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerSelectionGesture {
    was_down: bool,
    down_pt: SelectionPoint,
    down_in_own_process: bool,
    saw_ibeam: bool,
    last_click_ms: Option<u64>,
    last_click_pt: Option<SelectionPoint>,
}

impl PointerSelectionGesture {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets in-flight gesture tracking (for example when scrolling starts).
    pub fn reset(&mut self) {
        self.was_down = false;
        self.down_in_own_process = false;
        self.saw_ibeam = false;
        self.last_click_ms = None;
        self.last_click_pt = None;
    }

    /// Advances the pointer gesture state machine from one 40ms poll snapshot.
    pub fn poll(
        &mut self,
        now_ms: u64,
        lbutton_down: bool,
        cursor: SelectionPoint,
        cursor_is_ibeam: bool,
        foreground_is_own_process: bool,
    ) -> Option<GestureCandidate> {
        if lbutton_down {
            if !self.was_down {
                self.was_down = true;
                self.down_pt = cursor;
                self.down_in_own_process = foreground_is_own_process;
                self.saw_ibeam = cursor_is_ibeam;
            } else {
                if cursor_is_ibeam {
                    self.saw_ibeam = true;
                }
                if foreground_is_own_process {
                    self.down_in_own_process = true;
                }
            }
            return None;
        }

        if !self.was_down {
            return None;
        }

        self.was_down = false;
        let saw_ibeam = self.saw_ibeam || cursor_is_ibeam;
        let skip_own = self.down_in_own_process || foreground_is_own_process;
        self.saw_ibeam = false;
        self.down_in_own_process = false;

        if skip_own {
            self.last_click_ms = None;
            self.last_click_pt = None;
            return None;
        }

        let dx = i64::from(cursor.x) - i64::from(self.down_pt.x);
        let dy = i64::from(cursor.y) - i64::from(self.down_pt.y);
        let drag_dist_sq = dx * dx + dy * dy;
        let drag_thresh_sq = i64::from(GESTURE_DRAG_MIN_PX) * i64::from(GESTURE_DRAG_MIN_PX);

        if drag_dist_sq >= drag_thresh_sq {
            self.last_click_ms = None;
            self.last_click_pt = None;
            return Some(GestureCandidate {
                start_pt: Some(self.down_pt),
                anchor: cursor,
                saw_ibeam,
            });
        }

        // Short click (< 6px): check whether it completes a double-click word selection.
        let is_double_click = match (self.last_click_ms, self.last_click_pt) {
            (Some(prev_ms), Some(prev_pt)) => {
                let dt = now_ms.saturating_sub(prev_ms);
                let cdx = i64::from(cursor.x) - i64::from(prev_pt.x);
                let cdy = i64::from(cursor.y) - i64::from(prev_pt.y);
                let dist_sq = cdx * cdx + cdy * cdy;
                let max_sq = i64::from(GESTURE_DOUBLE_CLICK_MAX_DIST_PX)
                    * i64::from(GESTURE_DOUBLE_CLICK_MAX_DIST_PX);
                dt <= GESTURE_DOUBLE_CLICK_MS && dist_sq <= max_sq
            }
            _ => false,
        };

        if is_double_click {
            self.last_click_ms = None;
            self.last_click_pt = None;
            return Some(GestureCandidate {
                start_pt: None,
                anchor: cursor,
                saw_ibeam,
            });
        }

        self.last_click_ms = Some(now_ms);
        self.last_click_pt = Some(cursor);
        None
    }
}

/// Expands a cursor coordinate vertically by `+/-16` DIP (scaled by monitor `dpi`) so the
/// Selection Mini-Capsule still clears the highlighted text line when UIA bounding rect is absent.
#[allow(dead_code)]
pub fn padded_cursor_anchor(pt: SelectionPoint, dpi: u32) -> ScreenRect {
    let pad = scale_dip(CURSOR_ANCHOR_HALF_HEIGHT_DIP, dpi).max(1);
    ScreenRect {
        left: pt.x,
        top: pt.y.saturating_sub(pad),
        right: pt.x,
        bottom: pt.y.saturating_add(pad),
    }
}

/// Builds a padded bounding rectangle spanning an optional drag start point and the release point
/// (`+/-18` DIP vertically) so multi-line drags in Electron/VS Code webviews without UIA
/// `GetBoundingRectangles` are never overlapped by the Selection Mini-Capsule.
pub fn drag_padded_anchor(
    start: Option<SelectionPoint>,
    end: SelectionPoint,
    dpi: u32,
) -> ScreenRect {
    let pad = scale_dip(DRAG_ANCHOR_PAD_DIP, dpi).max(1);
    let (left, right, min_y, max_y) = match start {
        Some(s) => (
            s.x.min(end.x),
            s.x.max(end.x),
            s.y.min(end.y),
            s.y.max(end.y),
        ),
        None => (end.x, end.x, end.y, end.y),
    };
    ScreenRect {
        left,
        top: min_y.saturating_sub(pad),
        right,
        bottom: max_y.saturating_add(pad),
    }
}

/// Pure check verifying that the active cursor is visible and matches `IDC_IBEAM`.
pub fn is_ibeam_cursor_match(showing: bool, current_cursor: isize, ibeam_cursor: isize) -> bool {
    showing && current_cursor != 0 && current_cursor == ibeam_cursor
}

/// Pure filter deciding whether candidate selection text should surface the Selection Mini-Capsule.
///
/// - `Some(text)` from UIA is accepted whenever `!is_noise_or_empty(text)`, even when
///   `cursor_was_ibeam` is `false` (Chrome, Electron, and VS Code often render custom cursors).
/// - `None` (target app did not expose UIA text directly) requires `cursor_was_ibeam || from_win_event`.
pub fn should_surface_candidate_with_source(
    uia_text: Option<&str>,
    cursor_was_ibeam: bool,
    from_win_event: bool,
) -> bool {
    match uia_text {
        Some(text) => !is_noise_or_empty(text),
        None => cursor_was_ibeam || from_win_event,
    }
}

/// Pure filter deciding whether candidate selection text should surface the Selection Mini-Capsule.
pub fn should_surface_candidate(uia_text: Option<&str>, cursor_was_ibeam: bool) -> bool {
    should_surface_candidate_with_source(uia_text, cursor_was_ibeam, false)
}

/// Convenience wrapper preserving single-argument surface checks assuming an I-beam cursor.
pub fn should_surface_selection(uia_text: Option<&str>) -> bool {
    should_surface_candidate(uia_text, true)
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
    ) -> Result<Self, GlissError> {
        // SAFETY: Out-of-context WinEventHook requires no DLL injection and skips Gliss's own PID.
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
            return Err(GlissError::new(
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

fn is_lbutton_down() -> bool {
    // SAFETY: Read-only Win32 asynchronous key state query (no hooks installed).
    (unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } as u16 & 0x8000) != 0
}

fn is_foreground_own_process() -> bool {
    // SAFETY: Read-only Win32 foreground HWND query; only compares numeric PIDs, never app names.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return false;
    }
    let mut fg_pid = 0u32;
    // SAFETY: Writes owning process ID into `fg_pid` without reading any process or window title.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
    }
    if fg_pid == 0 {
        return false;
    }
    // SAFETY: Read-only query for current process ID.
    let own_pid = unsafe { GetCurrentProcessId() };
    fg_pid == own_pid
}

/// Thread-local state accessed only on the dedicated WinEvent hook message-pump thread.
struct HookThreadState {
    started: Instant,
    debouncer: SelectionDebouncer,
    gesture: PointerSelectionGesture,
    sender: Sender<SelectionHookEvent>,
    timer_id: usize,
    gesture_timer_id: usize,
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

    fn start_gesture_timer(&mut self) {
        if self.gesture_timer_id == 0 {
            // SAFETY: Thread timer with `HWND = None` polls pointer gestures at 40ms cadence.
            self.gesture_timer_id =
                unsafe { SetTimer(None, GESTURE_POLL_TIMER_ID, GESTURE_POLL_INTERVAL_MS, None) };
        }
    }

    fn clear_gesture_timer(&mut self) {
        if self.gesture_timer_id != 0 {
            // SAFETY: Killing thread timer created on this thread.
            let _ = unsafe { KillTimer(None, self.gesture_timer_id) };
            self.gesture_timer_id = 0;
        }
    }
}

impl Drop for HookThreadState {
    fn drop(&mut self) {
        self.clear_debounce_timer();
        self.clear_gesture_timer();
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
                state.gesture.reset();
                state.clear_debounce_timer();
                let _ = state.sender.send(SelectionHookEvent::ScrollDismiss);
            }
            EVENT_OBJECT_TEXTSELECTIONCHANGED => {
                let now_ms = state.now_ms();
                let anchor = current_cursor_point();
                let saw_ibeam = is_cursor_ibeam();
                state.debouncer.on_selection_changed_with_source(
                    now_ms,
                    None,
                    anchor,
                    saw_ibeam,
                    true,
                );
                state.arm_debounce_timer();
            }
            _ => {}
        }
    });
}

fn poll_pointer_gesture() {
    let lbutton_down = is_lbutton_down();
    let cursor = current_cursor_point();
    let ibeam = is_cursor_ibeam();
    let own_fg = is_foreground_own_process();

    HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else {
            return;
        };
        let now_ms = state.now_ms();
        if let Some(candidate) = state
            .gesture
            .poll(now_ms, lbutton_down, cursor, ibeam, own_fg)
        {
            state.debouncer.on_selection_changed_with_source(
                now_ms,
                candidate.start_pt,
                candidate.anchor,
                candidate.saw_ibeam,
                false,
            );
            state.arm_debounce_timer();
        }
    });
}

fn flush_debounced_selection() {
    // Check mouse button state BEFORE consuming SelectionDebouncer so drags held >80ms never drop events.
    if is_lbutton_down() {
        return;
    }

    if is_foreground_own_process() {
        HOOK_STATE.with(|slot| {
            if let Some(state) = slot.borrow_mut().as_mut() {
                state.debouncer.on_scroll_start();
                state.clear_debounce_timer();
            }
        });
        return;
    }

    let ready = HOOK_STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let state = borrow.as_mut()?;
        let now_ms = state.now_ms();
        let ready = state.debouncer.poll_ready_with_source(now_ms)?;
        state.clear_debounce_timer();
        Some(ready)
    });

    let Some((drag_start, pt, saw_ibeam, from_win_event)) = ready else {
        return;
    };

    // Attempt lightweight UIA read (text + bounding rect); accept valid UIA text even if the app
    // uses a custom cursor shape, and accept I-beam or native WinEvent selections when UIA is unavailable.
    let mut probe_pts = vec![(pt.x, pt.y)];
    if let Some(start) = drag_start {
        probe_pts.push((start.x, start.y));
    }
    let uia_snap = try_extract_via_uia_with_rect_points(&probe_pts)
        .ok()
        .flatten();
    let uia_text = uia_snap.as_ref().map(|snap| snap.text.as_str());
    let cursor_was_ibeam = saw_ibeam || is_cursor_ibeam();
    if !should_surface_candidate_with_source(uia_text, cursor_was_ibeam, from_win_event) {
        return;
    }

    let anchor = uia_snap
        .as_ref()
        .and_then(|snap| snap.bounding_rect)
        .unwrap_or_else(|| {
            let dpi = monitor_metrics_for_point(PointPx::new(pt.x, pt.y))
                .map(|m| m.dpi)
                .unwrap_or(BASE_DPI);
            drag_padded_anchor(drag_start, pt, dpi)
        });
    let preview_text = uia_snap.map(|snap| snap.text);

    HOOK_STATE.with(|slot| {
        if let Some(state) = slot.borrow().as_ref() {
            let _ = state.sender.send(SelectionHookEvent::SelectionReady {
                anchor,
                preview_text,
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
    pub fn start(sender: Sender<SelectionHookEvent>) -> Result<Self, GlissError> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop_flag);
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, GlissError>>();

        let join_handle = thread::Builder::new()
            .name("gliss-selection-hook".to_owned())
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
                    let mut state = HookThreadState {
                        started: Instant::now(),
                        debouncer: SelectionDebouncer::new(SELECTION_DEBOUNCE_MS),
                        gesture: PointerSelectionGesture::new(),
                        sender,
                        timer_id: 0,
                        gesture_timer_id: 0,
                    };
                    state.start_gesture_timer();
                    *slot.borrow_mut() = Some(state);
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
                        let is_gesture_tick = HOOK_STATE.with(|slot| {
                            slot.borrow()
                                .as_ref()
                                .is_some_and(|s| s.gesture_timer_id != 0 && msg.wParam.0 == s.gesture_timer_id)
                        });
                        if is_gesture_tick {
                            poll_pointer_gesture();
                        } else {
                            flush_debounced_selection();
                        }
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
                GlissError::new(
                    ErrorCode::Platform,
                    format!("Failed to spawn selection hook thread: {err}"),
                )
            })?;

        let thread_id = ready_rx.recv().map_err(|_| {
            GlissError::new(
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

    #[test]
    fn valid_uia_text_surfaces_even_when_cursor_is_not_ibeam() {
        assert!(should_surface_candidate(Some("idempotent"), false));
        assert!(should_surface_candidate(Some("selamat pagi"), false));
        assert!(!should_surface_candidate(Some("   "), false));
        assert!(!should_surface_candidate(Some("{} => ();"), false));
    }

    #[test]
    fn missing_uia_text_requires_ibeam_cursor() {
        assert!(!should_surface_candidate(None, false));
        assert!(should_surface_candidate(None, true));
    }

    #[test]
    fn padded_cursor_anchor_clears_text_by_at_least_16_dip_above_and_below() {
        let pt = SelectionPoint { x: 500, y: 400 };
        let rect_96 = padded_cursor_anchor(pt, 96);
        assert_eq!(rect_96.left, 500);
        assert_eq!(rect_96.right, 500);
        assert!(pt.y - rect_96.top >= 16);
        assert!(rect_96.bottom - pt.y >= 16);

        let rect_144 = padded_cursor_anchor(pt, 144);
        assert!(pt.y - rect_144.top >= 24);
        assert!(rect_144.bottom - pt.y >= 24);
    }

    #[test]
    fn pointer_gesture_triggers_on_drag_and_double_click_and_ignores_tiny_or_own_pid() {
        let mut g = PointerSelectionGesture::new();

        // 1. Drag >= 6px triggers candidate with accumulated saw_ibeam.
        assert_eq!(
            g.poll(100, true, SelectionPoint { x: 200, y: 300 }, true, false),
            None
        );
        assert_eq!(
            g.poll(140, true, SelectionPoint { x: 260, y: 300 }, false, false),
            None
        );
        assert_eq!(
            g.poll(180, false, SelectionPoint { x: 280, y: 300 }, false, false),
            Some(GestureCandidate {
                start_pt: Some(SelectionPoint { x: 200, y: 300 }),
                anchor: SelectionPoint { x: 280, y: 300 },
                saw_ibeam: true,
            })
        );

        // 2. Single tiny click (< 6px) is ignored.
        assert_eq!(
            g.poll(300, true, SelectionPoint { x: 400, y: 300 }, true, false),
            None
        );
        assert_eq!(
            g.poll(340, false, SelectionPoint { x: 402, y: 301 }, true, false),
            None
        );

        // 3. Second click within 450ms and <= 6px completes double-click selection.
        assert_eq!(
            g.poll(500, true, SelectionPoint { x: 403, y: 300 }, false, false),
            None
        );
        assert_eq!(
            g.poll(540, false, SelectionPoint { x: 403, y: 300 }, false, false),
            Some(GestureCandidate {
                start_pt: None,
                anchor: SelectionPoint { x: 403, y: 300 },
                saw_ibeam: false,
            })
        );

        // 4. Gestures inside Gliss's own foreground PID are always skipped.
        assert_eq!(
            g.poll(700, true, SelectionPoint { x: 100, y: 100 }, true, true),
            None
        );
        assert_eq!(
            g.poll(740, false, SelectionPoint { x: 220, y: 100 }, true, true),
            None
        );
    }

    #[test]
    fn drag_padded_anchor_spans_multiline_forward_and_reverse_drags_with_18_dip_padding() {
        let start = SelectionPoint { x: 320, y: 200 };
        let end = SelectionPoint { x: 180, y: 260 };

        // Forward/reverse drag produces min/max bounds with +/-18 DIP padding at 96 DPI.
        let rect_96 = drag_padded_anchor(Some(start), end, 96);
        assert_eq!(rect_96.left, 180);
        assert_eq!(rect_96.right, 320);
        assert_eq!(rect_96.top, 200 - 18);
        assert_eq!(rect_96.bottom, 260 + 18);

        // At 144 DPI (150%), vertical padding scales to 27px.
        let rect_144 = drag_padded_anchor(Some(end), start, 144);
        assert_eq!(rect_144.left, 180);
        assert_eq!(rect_144.right, 320);
        assert_eq!(rect_144.top, 200 - 27);
        assert_eq!(rect_144.bottom, 260 + 27);

        // Single-point fallback (double-click) pads end point symmetrically.
        let single = drag_padded_anchor(None, end, 96);
        assert_eq!(single.left, end.x);
        assert_eq!(single.right, end.x);
        assert_eq!(single.top, end.y - 18);
        assert_eq!(single.bottom, end.y + 18);
    }

    #[test]
    fn debouncer_preserves_drag_start_across_follow_up_win_events() {
        let mut debouncer = SelectionDebouncer::new(SELECTION_DEBOUNCE_MS);
        let start = SelectionPoint { x: 100, y: 120 };
        let end = SelectionPoint { x: 350, y: 180 };

        debouncer.on_selection_changed_with_drag(1000, Some(start), end, true);
        // Subsequent WinEvent without drag start preserves the recorded drag_start.
        debouncer.on_selection_changed_with_ibeam(1020, end, false);

        assert_eq!(
            debouncer.poll_ready_with_drag(1100),
            Some((Some(start), end, true))
        );
    }

    #[test]
    fn should_surface_candidate_with_source_accepts_win_event_without_ibeam() {
        assert!(should_surface_candidate_with_source(None, false, true));
        assert!(!should_surface_candidate_with_source(None, false, false));
        assert!(should_surface_candidate_with_source(None, true, false));
        assert!(!should_surface_candidate_with_source(Some("   "), false, true));
        assert!(should_surface_candidate_with_source(
            Some("Heading text"),
            false,
            false
        ));
    }

    #[test]
    fn debouncer_preserves_from_win_event_across_subsequent_drag_gesture() {
        let mut debouncer = SelectionDebouncer::new(SELECTION_DEBOUNCE_MS);
        let start = SelectionPoint { x: 120, y: 200 };
        let end = SelectionPoint { x: 420, y: 240 };

        debouncer.on_selection_changed_with_source(1000, None, start, false, true);
        debouncer.on_selection_changed_with_source(1040, Some(start), end, false, false);

        assert_eq!(
            debouncer.poll_ready_with_source(1120),
            Some((Some(start), end, false, true))
        );
        assert_eq!(debouncer.poll_ready_with_source(1200), None);
    }
}
