//! Windows 11 DWM shell styling, deterministic Pop-up anchoring, anti-double-toggle blur guard,
//! and idle suspend lifecycle coordinator.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{BOOL, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWM_SYSTEMBACKDROP_TYPE,
    DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWCP_DEFAULT, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use crate::config::DockSide;
use crate::ipc::{ErrorCode, GlossaError};

/// Standard Win32 baseline DPI (100% scale).
pub const BASE_DPI: u32 = 96;
/// Gap between the Edge Dock inner edge and the anchored main Pop-up, in DIP.
pub const EDGE_DOCK_GAP_DIP: i32 = 12;
/// Vertical gap between a selection/cursor anchor and the main Pop-up, in DIP.
pub const SELECTION_GAP_DIP: i32 = 10;
/// Cooldown window after a blur-induced hide to stop Edge Dock clicks from double-toggling.
pub const BLUR_HIDE_COOLDOWN_MS: u64 = 150;
/// Duration the main Pop-up must remain hidden before calling `ICoreWebView2_3::TrySuspend`.
pub const IDLE_SUSPEND_DELAY_MS: u64 = 180_000;
/// Win32 `DWMWA_COLOR_NONE` sentinel value (`0xFFFFFFFE`) that suppresses the Windows 11 DWM border.
pub const DWM_BORDER_COLOR_NONE: u32 = 0xFFFF_FFFE;

/// Physical pixel point in virtual screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointPx {
    pub x: i32,
    pub y: i32,
}

impl PointPx {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Physical pixel dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SizePx {
    pub width: i32,
    pub height: i32,
}

impl SizePx {
    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
}

/// Physical pixel rectangle matching Win32 `RECT` semantics (`right` and `bottom` are exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectPx {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn from_origin_size(origin: PointPx, size: SizePx) -> Self {
        Self {
            left: origin.x,
            top: origin.y,
            right: origin.x + size.width,
            bottom: origin.y + size.height,
        }
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn center_x(self) -> i32 {
        self.left + self.width() / 2
    }

    pub fn center_y(self) -> i32 {
        self.top + self.height() / 2
    }
}

impl From<RECT> for RectPx {
    fn from(rect: RECT) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

impl From<RectPx> for RECT {
    fn from(rect: RectPx) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

/// Converts a logical DIP value to physical pixels at `dpi` (clamped to at least 96 DPI).
pub fn scale_dip_px(dip: i32, dpi: u32) -> i32 {
    let effective_dpi = dpi.max(BASE_DPI) as f64;
    ((dip as f64) * effective_dpi / (BASE_DPI as f64)).round() as i32
}

/// Monitor work area (`rcWork`, excluding Taskbar) and effective DPI for a screen point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorMetrics {
    pub work_area: RectPx,
    pub monitor_area: RectPx,
    pub dpi: u32,
}

/// Queries `MonitorFromPoint(MONITOR_DEFAULTTONEAREST)`, `GetMonitorInfoW`, and `GetDpiForMonitor`.
pub fn monitor_metrics_for_point(point: PointPx) -> Result<MonitorMetrics, GlossaError> {
    let win_pt = POINT {
        x: point.x,
        y: point.y,
    };

    // SAFETY: `MonitorFromPoint` accepts any screen coordinate and returns the nearest monitor.
    let hmon = unsafe { MonitorFromPoint(win_pt, MONITOR_DEFAULTTONEAREST) };
    if hmon.is_invalid() {
        return Err(GlossaError::new(
            ErrorCode::Platform,
            "MonitorFromPoint could not locate a monitor.",
        ));
    }

    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    // SAFETY: `info.cbSize` is properly initialized and `hmon` is valid.
    let got_info = unsafe { GetMonitorInfoW(hmon, &mut info).as_bool() };
    if !got_info {
        return Err(GlossaError::new(
            ErrorCode::Platform,
            "GetMonitorInfoW failed for the nearest monitor.",
        ));
    }

    let mut dpi_x: u32 = BASE_DPI;
    let mut dpi_y: u32 = BASE_DPI;
    // SAFETY: Valid HMONITOR and writable output pointers; falls back to 96 DPI on failure.
    let dpi = unsafe {
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() {
            dpi_x.max(BASE_DPI)
        } else {
            BASE_DPI
        }
    };

    Ok(MonitorMetrics {
        work_area: RectPx::from(info.rcWork),
        monitor_area: RectPx::from(info.rcMonitor),
        dpi,
    })
}

/// Windows 11 DWM rounded corner style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DwmCornerStyle {
    Default,
    DoNotRound,
    Round,
    RoundSmall,
}

impl DwmCornerStyle {
    fn into_win32(self) -> DWM_WINDOW_CORNER_PREFERENCE {
        match self {
            Self::Default => DWMWCP_DEFAULT,
            Self::DoNotRound => DWMWCP_DONOTROUND,
            Self::Round => DWMWCP_ROUND,
            Self::RoundSmall => DWMWCP_ROUNDSMALL,
        }
    }
}

/// Windows 11 DWM system backdrop material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DwmBackdropStyle {
    None,
    Mica,
    Acrylic,
}

impl DwmBackdropStyle {
    fn into_win32(self) -> DWM_SYSTEMBACKDROP_TYPE {
        match self {
            Self::None => DWMSBT_NONE,
            Self::Mica => DWMSBT_MAINWINDOW,
            Self::Acrylic => DWMSBT_TRANSIENTWINDOW,
        }
    }
}

/// DWM window shell appearance configuration for the main Glossa pop-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DwmShellStyle {
    pub corners: DwmCornerStyle,
    pub backdrop: DwmBackdropStyle,
    pub dark_mode: bool,
    pub border_color_none: bool,
}

impl Default for DwmShellStyle {
    fn default() -> Self {
        Self {
            corners: DwmCornerStyle::DoNotRound,
            backdrop: DwmBackdropStyle::None,
            dark_mode: true,
            border_color_none: true,
        }
    }
}

/// Applies Windows 11 rounded corners, border suppression, immersive dark mode, and optional
/// system backdrop via DWM.
///
/// Attribute errors on older Windows builds are ignored gracefully so supported DWM attributes
/// still apply cleanly.
pub fn apply_dwm_window_shell(hwnd: HWND, style: DwmShellStyle) -> Result<(), GlossaError> {
    if hwnd.0.is_null() {
        return Err(GlossaError::new(
            ErrorCode::Platform,
            "Cannot apply DWM shell styling to a null window handle.",
        ));
    }

    let corner_pref = style.corners.into_win32();
    // SAFETY: Valid pointer and byte size matching `DWM_WINDOW_CORNER_PREFERENCE`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner_pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast::<c_void>(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
    }
    .map_err(|err| {
        GlossaError::new(
            ErrorCode::Platform,
            format!("DwmSetWindowAttribute(corner preference) failed: {err}"),
        )
    })?;

    if style.border_color_none {
        let border_none: u32 = DWM_BORDER_COLOR_NONE;
        // SAFETY: Valid pointer and byte size matching `COLORREF` (`u32`) for `DWMWA_BORDER_COLOR`.
        // Suppresses the Windows 11 1px DWM border around transparent frameless windows.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&border_none as *const u32).cast::<c_void>(),
                size_of::<u32>() as u32,
            )
        };
    }

    let dark_flag = BOOL::from(style.dark_mode);
    // SAFETY: Valid pointer and byte size matching `BOOL` for `DWMWA_USE_IMMERSIVE_DARK_MODE`.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_flag as *const BOOL).cast::<c_void>(),
            size_of::<BOOL>() as u32,
        )
    };

    let backdrop_type = style.backdrop.into_win32();
    // SAFETY: Valid pointer and byte size matching `DWM_SYSTEMBACKDROP_TYPE`. Older Windows 11
    // builds may reject `DWMWA_SYSTEMBACKDROP_TYPE`; ignore gracefully without aborting startup.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop_type as *const DWM_SYSTEMBACKDROP_TYPE).cast::<c_void>(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    };

    Ok(())
}

/// Source that initiated opening the main Pop-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorTrigger {
    /// Opened by clicking the native Edge Dock handle.
    EdgeDock { side: DockSide, dock_rect: RectPx },
    /// Opened from an active text selection bounding box.
    Selection { selection_rect: RectPx },
    /// Opened near the current mouse cursor when no selection bounding box is available.
    Cursor { cursor: PointPx },
}

/// Full input to the deterministic Pop-up placement solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupAnchorRequest {
    pub pinned: bool,
    pub pinned_origin: Option<PointPx>,
    pub trigger: AnchorTrigger,
    pub popup_size: SizePx,
    pub work_area: RectPx,
    pub dpi: u32,
}

/// Clamps a Pop-up origin `(x, y)` so the entire `popup_size` fits inside `work_area`.
///
/// If the pop-up is larger than `work_area` along an axis, it aligns to `work_area.left` or
/// `work_area.top` so the header controls remain reachable.
pub fn clamp_popup_to_work_area(
    origin: PointPx,
    popup_size: SizePx,
    work_area: RectPx,
) -> PointPx {
    let max_x = work_area.right - popup_size.width;
    let x = if max_x <= work_area.left {
        work_area.left
    } else {
        origin.x.clamp(work_area.left, max_x)
    };

    let max_y = work_area.bottom - popup_size.height;
    let y = if max_y <= work_area.top {
        work_area.top
    } else {
        origin.y.clamp(work_area.top, max_y)
    };

    PointPx::new(x, y)
}

/// Computes the deterministic Pop-up origin with strict priority:
/// `Pinned` > `Edge Dock` (`12` DIP inward) > `Selection / Cursor` (`10` DIP below, flipping above
/// if clipped), always clamped inside `work_area`.
pub fn compute_popup_anchor(req: PopupAnchorRequest) -> PointPx {
    if req.pinned {
        if let Some(pinned_origin) = req.pinned_origin {
            return clamp_popup_to_work_area(pinned_origin, req.popup_size, req.work_area);
        }
    }

    let raw_origin = match req.trigger {
        AnchorTrigger::EdgeDock { side, dock_rect } => {
            let gap = scale_dip_px(EDGE_DOCK_GAP_DIP, req.dpi);
            let x = match side {
                DockSide::Left => dock_rect.right + gap,
                DockSide::Right => dock_rect.left - gap - req.popup_size.width,
            };
            let y = dock_rect.center_y() - req.popup_size.height / 2;
            PointPx::new(x, y)
        }
        AnchorTrigger::Selection { selection_rect } => {
            anchor_around_selection(selection_rect, req.popup_size, req.work_area, req.dpi)
        }
        AnchorTrigger::Cursor { cursor } => {
            let cursor_rect = RectPx::new(cursor.x, cursor.y, cursor.x, cursor.y);
            anchor_around_selection(cursor_rect, req.popup_size, req.work_area, req.dpi)
        }
    };

    clamp_popup_to_work_area(raw_origin, req.popup_size, req.work_area)
}

fn anchor_around_selection(
    selection_rect: RectPx,
    popup_size: SizePx,
    work_area: RectPx,
    dpi: u32,
) -> PointPx {
    let gap = scale_dip_px(SELECTION_GAP_DIP, dpi);
    let x = selection_rect.center_x() - popup_size.width / 2;
    let below_y = selection_rect.bottom + gap;
    let y = if below_y + popup_size.height <= work_area.bottom {
        below_y
    } else {
        selection_rect.top - gap - popup_size.height
    };
    PointPx::new(x, y)
}

/// Result of handling a main Pop-up blur (`WM_ACTIVATE(WA_INACTIVE)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlurAction {
    Hide,
    KeepVisiblePinned,
    AlreadyHidden,
}

/// Result of handling a toggle request from the Edge Dock or global shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleAction {
    Show { needs_resume: bool },
    Hide,
    SuppressRecentBlur,
}

/// Idle WebView2 suspend lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuspendState {
    Active,
    SuspendPending,
    Suspended,
}

/// Pure coordinator tracking main Pop-up visibility, pin mode, `150ms` blur cooldown, and `180s`
/// idle `TrySuspend` eligibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowCoordinator {
    visible: bool,
    pinned: bool,
    pinned_origin: Option<PointPx>,
    last_blur_hide_ms: Option<u64>,
    hidden_since_ms: Option<u64>,
    suspend_state: SuspendState,
}

impl Default for WindowCoordinator {
    fn default() -> Self {
        Self::new(0)
    }
}

impl WindowCoordinator {
    /// Creates a coordinator starting in the hidden state at `initial_ms`.
    pub fn new(initial_ms: u64) -> Self {
        Self {
            visible: false,
            pinned: false,
            pinned_origin: None,
            last_blur_hide_ms: None,
            hidden_since_ms: Some(initial_ms),
            suspend_state: SuspendState::Active,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned
    }

    pub fn pinned_origin(&self) -> Option<PointPx> {
        self.pinned_origin
    }

    pub fn last_blur_hide_ms(&self) -> Option<u64> {
        self.last_blur_hide_ms
    }

    pub fn suspend_state(&self) -> SuspendState {
        self.suspend_state
    }

    /// Updates pinned mode and optionally records the user's current Pop-up origin.
    pub fn set_pinned(&mut self, pinned: bool, current_origin: Option<PointPx>) {
        self.pinned = pinned;
        if pinned {
            if let Some(origin) = current_origin {
                self.pinned_origin = Some(origin);
            }
        }
    }

    /// Updates the stored pinned coordinates after the user drags a pinned Pop-up.
    pub fn record_user_origin(&mut self, origin: PointPx) {
        self.pinned_origin = Some(origin);
    }

    /// Handles `WM_ACTIVATE(WA_INACTIVE)` on the main Pop-up.
    ///
    /// When `pinned == true`, blur never auto-hides the Pop-up.
    pub fn on_blur(&mut self, now_ms: u64) -> BlurAction {
        if !self.visible {
            return BlurAction::AlreadyHidden;
        }
        if self.pinned {
            return BlurAction::KeepVisiblePinned;
        }
        self.visible = false;
        self.last_blur_hide_ms = Some(now_ms);
        self.hidden_since_ms = Some(now_ms);
        BlurAction::Hide
    }

    /// Handles a toggle click from the Edge Dock (or toggle hotkey) with `150ms` anti-double-toggle
    /// cooldown protection against a coinciding blur hide.
    pub fn on_toggle(&mut self, now_ms: u64) -> ToggleAction {
        if self.visible {
            self.visible = false;
            self.last_blur_hide_ms = None;
            self.hidden_since_ms = Some(now_ms);
            return ToggleAction::Hide;
        }

        if let Some(blur_ms) = self.last_blur_hide_ms {
            if now_ms.saturating_sub(blur_ms) < BLUR_HIDE_COOLDOWN_MS {
                return ToggleAction::SuppressRecentBlur;
            }
        }

        let needs_resume = self.wake_state();
        ToggleAction::Show { needs_resume }
    }

    /// Forces the Pop-up open (for example via `Alt+Q` translation trigger) regardless of blur
    /// cooldown, returning whether WebView2 should be resumed.
    pub fn on_explicit_show(&mut self) -> bool {
        self.wake_state()
    }

    /// Forces the Pop-up hidden (for example via `Escape` or Minimize to Edge Dock).
    pub fn on_explicit_hide(&mut self, now_ms: u64) {
        self.visible = false;
        self.last_blur_hide_ms = None;
        self.hidden_since_ms = Some(now_ms);
    }

    /// Returns true once the Pop-up has been hidden continuously for at least `180s` (`180_000ms`)
    /// and is not already pending or suspended.
    pub fn should_try_suspend(&self, now_ms: u64) -> bool {
        if self.visible || self.suspend_state != SuspendState::Active {
            return false;
        }
        match self.hidden_since_ms {
            Some(hidden_since) => now_ms.saturating_sub(hidden_since) >= IDLE_SUSPEND_DELAY_MS,
            None => false,
        }
    }

    /// Marks an asynchronous `ICoreWebView2_3::TrySuspend` call as in-flight.
    pub fn mark_suspend_requested(&mut self) -> bool {
        if self.visible || self.suspend_state != SuspendState::Active {
            return false;
        }
        self.suspend_state = SuspendState::SuspendPending;
        true
    }

    /// Records the completion result of `ICoreWebView2_3::TrySuspend`.
    ///
    /// A `false`/busy outcome or a wake-up race resets state cleanly back to `Active` without
    /// blocking future wake-ups.
    pub fn on_suspend_completed(&mut self, succeeded: bool) {
        if !self.visible && succeeded && self.suspend_state == SuspendState::SuspendPending {
            self.suspend_state = SuspendState::Suspended;
        } else {
            self.suspend_state = SuspendState::Active;
        }
    }

    fn wake_state(&mut self) -> bool {
        let needs_resume = self.suspend_state != SuspendState::Active;
        self.visible = true;
        self.last_blur_hide_ms = None;
        self.hidden_since_ms = None;
        self.suspend_state = SuspendState::Active;
        needs_resume
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK_1080P: RectPx = RectPx::new(0, 0, 1920, 1040);
    const POPUP_SIZE: SizePx = SizePx::new(420, 320);

    #[test]
    fn pinned_anchor_takes_priority_and_clamps_to_work_area() {
        let pos = compute_popup_anchor(PopupAnchorRequest {
            pinned: true,
            pinned_origin: Some(PointPx::new(1800, 900)),
            trigger: AnchorTrigger::EdgeDock {
                side: DockSide::Left,
                dock_rect: RectPx::new(0, 500, 44, 544),
            },
            popup_size: POPUP_SIZE,
            work_area: WORK_1080P,
            dpi: 96,
        });
        assert_eq!(pos, PointPx::new(1500, 720));
    }

    #[test]
    fn edge_dock_left_places_12_dip_inward_at_96_and_150_dpi() {
        let pos_96 = compute_popup_anchor(PopupAnchorRequest {
            pinned: false,
            pinned_origin: Some(PointPx::new(900, 900)),
            trigger: AnchorTrigger::EdgeDock {
                side: DockSide::Left,
                dock_rect: RectPx::new(0, 500, 44, 544),
            },
            popup_size: POPUP_SIZE,
            work_area: WORK_1080P,
            dpi: 96,
        });
        assert_eq!(pos_96, PointPx::new(56, 362));

        let pos_150 = compute_popup_anchor(PopupAnchorRequest {
            pinned: false,
            pinned_origin: None,
            trigger: AnchorTrigger::EdgeDock {
                side: DockSide::Left,
                dock_rect: RectPx::new(0, 500, 66, 566),
            },
            popup_size: POPUP_SIZE,
            work_area: WORK_1080P,
            dpi: 144,
        });
        // 12 DIP * 1.5 = 18px gap -> 66 + 18 = 84
        assert_eq!(pos_150.x, 84);
    }

    #[test]
    fn edge_dock_right_places_12_dip_inward_from_right_edge() {
        let pos = compute_popup_anchor(PopupAnchorRequest {
            pinned: false,
            pinned_origin: None,
            trigger: AnchorTrigger::EdgeDock {
                side: DockSide::Right,
                dock_rect: RectPx::new(1876, 500, 1920, 544),
            },
            popup_size: POPUP_SIZE,
            work_area: WORK_1080P,
            dpi: 96,
        });
        // 1876 - 12 - 420 = 1444
        assert_eq!(pos, PointPx::new(1444, 362));
    }

    #[test]
    fn selection_places_10_dip_below_and_flips_above_when_bottom_clipped() {
        let normal = compute_popup_anchor(PopupAnchorRequest {
            pinned: false,
            pinned_origin: None,
            trigger: AnchorTrigger::Selection {
                selection_rect: RectPx::new(600, 200, 720, 224),
            },
            popup_size: POPUP_SIZE,
            work_area: WORK_1080P,
            dpi: 96,
        });
        assert_eq!(normal, PointPx::new(450, 234));

        let bottom_clipped = compute_popup_anchor(PopupAnchorRequest {
            pinned: false,
            pinned_origin: None,
            trigger: AnchorTrigger::Selection {
                selection_rect: RectPx::new(600, 920, 720, 944),
            },
            popup_size: POPUP_SIZE,
            work_area: WORK_1080P,
            dpi: 96,
        });
        // Flips above: 920 - 10 - 320 = 590
        assert_eq!(bottom_clipped, PointPx::new(450, 590));
    }

    #[test]
    fn secondary_monitor_negative_coordinates_clamp_cleanly() {
        let left_monitor = RectPx::new(-1920, 0, 0, 1040);
        let pos = compute_popup_anchor(PopupAnchorRequest {
            pinned: false,
            pinned_origin: None,
            trigger: AnchorTrigger::Cursor {
                cursor: PointPx::new(-1910, 40),
            },
            popup_size: POPUP_SIZE,
            work_area: left_monitor,
            dpi: 96,
        });
        assert_eq!(pos, PointPx::new(-1920, 50));
    }

    #[test]
    fn blur_cooldown_suppresses_double_toggle_within_150ms() {
        let mut coord = WindowCoordinator::new(0);
        assert_eq!(
            coord.on_toggle(1_000),
            ToggleAction::Show {
                needs_resume: false
            }
        );
        assert!(coord.is_visible());

        assert_eq!(coord.on_blur(2_000), BlurAction::Hide);
        assert!(!coord.is_visible());

        // Edge Dock click arriving 60ms after blur must not bounce the pop-up open.
        assert_eq!(coord.on_toggle(2_060), ToggleAction::SuppressRecentBlur);
        assert!(!coord.is_visible());

        // Exactly at 150ms boundary, a new toggle opens normally.
        assert_eq!(
            coord.on_toggle(2_150),
            ToggleAction::Show {
                needs_resume: false
            }
        );
        assert!(coord.is_visible());
    }

    #[test]
    fn pinned_mode_suppresses_blur_auto_hide() {
        let mut coord = WindowCoordinator::new(0);
        coord.on_toggle(100);
        coord.set_pinned(true, Some(PointPx::new(300, 200)));

        assert_eq!(coord.on_blur(500), BlurAction::KeepVisiblePinned);
        assert!(coord.is_visible());
        assert_eq!(coord.last_blur_hide_ms(), None);

        // Explicit toggle still closes a pinned window.
        assert_eq!(coord.on_toggle(600), ToggleAction::Hide);
        assert!(!coord.is_visible());
    }

    #[test]
    fn suspend_state_transitions_after_180s_and_recovers_on_busy_or_wakeup() {
        let mut coord = WindowCoordinator::new(1_000);
        assert!(!coord.should_try_suspend(180_999));
        assert!(coord.should_try_suspend(181_000));

        assert!(coord.mark_suspend_requested());
        assert_eq!(coord.suspend_state(), SuspendState::SuspendPending);
        assert!(!coord.should_try_suspend(182_000));

        // Busy/false completion resets to Active cleanly.
        coord.on_suspend_completed(false);
        assert_eq!(coord.suspend_state(), SuspendState::Active);

        // Successful suspend transitions to Suspended, and wake-up requests Resume.
        assert!(coord.mark_suspend_requested());
        coord.on_suspend_completed(true);
        assert_eq!(coord.suspend_state(), SuspendState::Suspended);

        assert_eq!(
            coord.on_toggle(200_000),
            ToggleAction::Show { needs_resume: true }
        );
        assert_eq!(coord.suspend_state(), SuspendState::Active);
    }

    #[test]
    fn wakeup_during_in_flight_suspend_never_gets_stuck_suspended() {
        let mut coord = WindowCoordinator::new(0);
        assert!(coord.should_try_suspend(IDLE_SUSPEND_DELAY_MS));
        assert!(coord.mark_suspend_requested());

        // User wakes window before async TrySuspend callback completes.
        assert!(coord.on_explicit_show());
        assert!(coord.is_visible());

        // Late completion callback must not mark a visible window as Suspended.
        coord.on_suspend_completed(true);
        assert_eq!(coord.suspend_state(), SuspendState::Active);
    }

    #[test]
    fn dwm_shell_default_disables_outer_backdrop_rounding_and_border() {
        let style = DwmShellStyle::default();
        assert_eq!(style.corners, DwmCornerStyle::DoNotRound);
        assert_eq!(style.backdrop, DwmBackdropStyle::None);
        assert!(style.dark_mode);
        assert!(style.border_color_none);
        assert_eq!(DWMWA_BORDER_COLOR.0, 34);
        assert_eq!(DWM_BORDER_COLOR_NONE, 0xFFFF_FFFE);
    }

    #[test]
    fn apply_dwm_rejects_null_hwnd() {
        let err = apply_dwm_window_shell(HWND(std::ptr::null_mut()), DwmShellStyle::default())
            .expect_err("null HWND must fail");
        assert_eq!(err.code, ErrorCode::Platform);
    }
}
