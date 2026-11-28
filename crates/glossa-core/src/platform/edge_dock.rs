//! Native Win32 Layered Window Magnetic Edge Dock (`44x44` DIP).
//!
//! Renders only the Smoked Glass (`#2A2A2A` -> `#171717`) surface and the Folded Monolith `G`
//! brand mark with zero text labels, zero extra WebViews, and zero focus stealing
//! (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`).

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    HDC, HGDIOBJ,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_HOVER, TME_LEAVE,
    TRACKMOUSEEVENT, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, KillTimer,
    LoadCursorW, RegisterClassExW, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCLIENT, HWND_TOPMOST,
    IDC_HAND, IDC_SIZEALL, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WM_CAPTURECHANGED, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST,
    WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{clamp_dock_y_ratio, DockSide, EdgeDockConfig, DOCK_Y_RATIO_DEFAULT};
use crate::ipc::{ErrorCode, GlossaError};
use crate::platform::window_shell::{
    monitor_metrics_for_point, scale_dip_px, PointPx, RectPx, SizePx, BASE_DPI,
};

/// Logical Edge Dock width and height in DIP (`44x44`).
pub const DOCK_SIZE_DIP: i32 = 44;
/// Pointer movement threshold in DIP separating a toggle click (`<4px`) from a drag (`>=4px`).
pub const DRAG_THRESHOLD_DIP: i32 = 4;
/// Duration of the magnetic edge snap animation in milliseconds (`cubic-bezier(0.22, 1, 0.36, 1)`).
pub const SNAP_DURATION_MS: u64 = 460;
/// Idle duration in milliseconds before Idle Edge Peek shifts the handle toward the screen edge.
pub const IDLE_PEEK_DELAY_MS: u64 = 3_000;
/// Horizontal shift in DIP applied when Idle Edge Peek is active.
pub const IDLE_PEEK_OFFSET_DIP: i32 = 6;

const SNAP_ANIM_TIMER_ID: usize = 1;
const IDLE_PEEK_TIMER_ID: usize = 2;
const DRAG_POLL_TIMER_ID: usize = 3;
const SNAP_FRAME_INTERVAL_MS: u32 = 16;
const DRAG_POLL_INTERVAL_MS: u32 = 16;

// Win32 mouse-tracking message IDs (defined in WinUser.h, gated under `Win32_UI_Controls` in `windows`).
const WM_MOUSEHOVER: u32 = 0x02A1;
const WM_MOUSELEAVE: u32 = 0x02A3;

const DOCK_WINDOW_CLASS: PCWSTR = w!("GlossaMagneticEdgeDockClass");

// Exact Folded Monolith `G` polygon vertices from `design-refs/glossa-logo.svg` in a 24x24 box.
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

/// Visual silhouette of the Edge Dock handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockVisualShape {
    /// Flush against `rcWork.left` (`border-radius: 0 9999px 9999px 0`).
    DockedLeft,
    /// Flush against `rcWork.right` (`border-radius: 9999px 0 0 9999px`).
    DockedRight,
    /// Circular puck while dragging (`border-radius: 9999px`).
    DraggingPuck,
}

impl DockVisualShape {
    pub const fn for_side(side: DockSide) -> Self {
        match side {
            DockSide::Left => Self::DockedLeft,
            DockSide::Right => Self::DockedRight,
        }
    }
}

/// Per-corner pixel radii corresponding to CSS `border-radius` ordering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

/// Computes the exact pixel radii for a `DockVisualShape` at `size_px`.
pub fn corner_radii_for_shape(shape: DockVisualShape, size_px: i32) -> CornerRadii {
    let half = (size_px.max(2) as f32) * 0.5;
    match shape {
        DockVisualShape::DockedLeft => CornerRadii {
            top_left: 0.0,
            top_right: half,
            bottom_right: half,
            bottom_left: 0.0,
        },
        DockVisualShape::DockedRight => CornerRadii {
            top_left: half,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: half,
        },
        DockVisualShape::DraggingPuck => CornerRadii {
            top_left: half,
            top_right: half,
            bottom_right: half,
            bottom_left: half,
        },
    }
}

/// Computes the physical pixel size of the `44x44` DIP Edge Dock at `dpi`.
pub fn dock_size_px(dpi: u32) -> i32 {
    scale_dip_px(DOCK_SIZE_DIP, dpi)
}

/// Decides which horizontal edge (`Left` or `Right`) is closer to the dock center inside `work_area`.
pub fn snap_side_for_x(dock_left_x: i32, dock_width: i32, work_area: RectPx) -> DockSide {
    let dock_center_x = (dock_left_x as f64) + (dock_width as f64) * 0.5;
    let work_mid_x = (work_area.left as f64) + (work_area.width() as f64) * 0.5;
    if dock_center_x < work_mid_x {
        DockSide::Left
    } else {
        DockSide::Right
    }
}

/// Returns the flush horizontal X coordinate (`rcWork.left` or `rcWork.right - width`) for `side`.
pub fn docked_x_for_side(side: DockSide, dock_width: i32, work_area: RectPx) -> i32 {
    match side {
        DockSide::Left => work_area.left,
        DockSide::Right => (work_area.right - dock_width).max(work_area.left),
    }
}

/// Clamps the Edge Dock top Y coordinate strictly within `work_area`.
pub fn clamp_dock_y(y: i32, dock_height: i32, work_area: RectPx) -> i32 {
    let max_y = (work_area.bottom - dock_height).max(work_area.top);
    y.clamp(work_area.top, max_y)
}

/// Converts a normalized `y_ratio` into a clamped physical Y coordinate inside `work_area`.
pub fn y_from_ratio(y_ratio: f64, dock_height: i32, work_area: RectPx) -> i32 {
    let clamped_ratio = clamp_dock_y_ratio(y_ratio);
    let span = (work_area.height() - dock_height).max(0);
    let offset = ((span as f64) * clamped_ratio).round() as i32;
    clamp_dock_y(work_area.top + offset, dock_height, work_area)
}

/// Converts a physical Y coordinate inside `work_area` into a sanitized normalized `y_ratio`.
pub fn ratio_from_y(dock_top_y: i32, dock_height: i32, work_area: RectPx) -> f64 {
    let span = (work_area.height() - dock_height).max(0);
    if span == 0 {
        return DOCK_Y_RATIO_DEFAULT;
    }
    let clamped_y = clamp_dock_y(dock_top_y, dock_height, work_area);
    let raw = ((clamped_y - work_area.top) as f64) / (span as f64);
    clamp_dock_y_ratio(raw)
}

/// Returns the horizontal pixel shift for Idle Edge Peek (`-6` DIP on Left, `+6` DIP on Right when
/// idle and enabled; `0` whenever hovered, dragging, or disabled).
pub fn edge_peek_offset(
    side: DockSide,
    idle_peek_enabled: bool,
    is_idle: bool,
    is_hovered_or_dragging: bool,
    dpi: u32,
) -> i32 {
    if !idle_peek_enabled || !is_idle || is_hovered_or_dragging {
        return 0;
    }
    let shift = scale_dip_px(IDLE_PEEK_OFFSET_DIP, dpi);
    match side {
        DockSide::Left => -shift,
        DockSide::Right => shift,
    }
}

/// Evaluates `cubic-bezier(0.22, 1.0, 0.36, 1.0)` for normalized time `t` in `[0.0, 1.0]`.
pub fn cubic_bezier_snap_ease(t: f64) -> f64 {
    const X1: f64 = 0.22;
    const Y1: f64 = 1.0;
    const X2: f64 = 0.36;
    const Y2: f64 = 1.0;

    if !t.is_finite() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }

    let sample_x = |u: f64| -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * X1 + 3.0 * inv * u * u * X2 + u * u * u
    };
    let sample_dx = |u: f64| -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * X1 + 6.0 * inv * u * (X2 - X1) + 3.0 * u * u * (1.0 - X2)
    };
    let sample_y = |u: f64| -> f64 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * Y1 + 3.0 * inv * u * u * Y2 + u * u * u
    };

    // Newton-Raphson with safe bracket fallback guarantees convergence across [0, 1].
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = t;
    for _ in 0..8 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-7 {
            break;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let deriv = sample_dx(u);
        if deriv.abs() > 1e-6 {
            let next = u - err / deriv;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }

    sample_y(u).clamp(0.0, 1.0)
}

/// Active magnetic snap animation interpolating from release point to flush monitor edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapAnimation {
    pub start: PointPx,
    pub target: PointPx,
    pub target_side: DockSide,
    pub start_ms: u64,
    pub duration_ms: u64,
}

impl SnapAnimation {
    pub fn new(start: PointPx, target: PointPx, target_side: DockSide, start_ms: u64) -> Self {
        Self {
            start,
            target,
            target_side,
            start_ms,
            duration_ms: SNAP_DURATION_MS,
        }
    }

    /// Samples the animated origin at `now_ms`, returning `(origin, finished)`.
    pub fn sample(self, now_ms: u64) -> (PointPx, bool) {
        if self.duration_ms == 0 {
            return (self.target, true);
        }
        let elapsed = now_ms.saturating_sub(self.start_ms);
        if elapsed >= self.duration_ms {
            return (self.target, true);
        }
        let progress = (elapsed as f64) / (self.duration_ms as f64);
        let eased = cubic_bezier_snap_ease(progress);
        let x = self.start.x + (((self.target.x - self.start.x) as f64) * eased).round() as i32;
        let y = self.start.y + (((self.target.y - self.start.y) as f64) * eased).round() as i32;
        (PointPx::new(x, y), false)
    }
}

/// Result of moving the pointer while the left mouse button is held on the Edge Dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerMoveOutcome {
    /// No active button press.
    Idle,
    /// Pointer moved less than the `4` DIP drag threshold; dock remains stationary.
    PressedBelowThreshold,
    /// Pointer crossed the drag threshold; dock morphed to a circle and tracks the cursor.
    Dragging { origin: PointPx },
}

/// Result of releasing the left mouse button on the Edge Dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerReleaseOutcome {
    /// No active button press was in flight.
    None,
    /// Pointer stayed under the `4` DIP threshold; emit Pop-up toggle without moving dock.
    ClickedToggle,
    /// Pointer dragged; snap magnetically toward `side` and persist `y_ratio`.
    Snapped {
        side: DockSide,
        y_ratio: f64,
        animation: SnapAnimation,
    },
}

/// Pure pointer interaction state machine separating `<4px` toggle clicks from `>=4px` drags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerDragState {
    pressed: bool,
    dragging: bool,
    press_cursor: PointPx,
    press_origin: PointPx,
    current_origin: PointPx,
}

impl PointerDragState {
    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub fn begin_press(&mut self, cursor: PointPx, dock_origin: PointPx) {
        self.pressed = true;
        self.dragging = false;
        self.press_cursor = cursor;
        self.press_origin = dock_origin;
        self.current_origin = dock_origin;
    }

    pub fn update_move(
        &mut self,
        cursor: PointPx,
        dpi: u32,
        work_area: RectPx,
        dock_size: i32,
    ) -> PointerMoveOutcome {
        if !self.pressed {
            return PointerMoveOutcome::Idle;
        }

        let dx = cursor.x - self.press_cursor.x;
        let dy = cursor.y - self.press_cursor.y;
        if !self.dragging {
            let threshold = scale_dip_px(DRAG_THRESHOLD_DIP, dpi).max(1);
            let dist_sq = i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy);
            let thresh_sq = i64::from(threshold) * i64::from(threshold);
            if dist_sq < thresh_sq {
                return PointerMoveOutcome::PressedBelowThreshold;
            }
            self.dragging = true;
        }

        let next_x = self.press_origin.x + dx;
        let next_y = clamp_dock_y(self.press_origin.y + dy, dock_size, work_area);
        self.current_origin = PointPx::new(next_x, next_y);
        PointerMoveOutcome::Dragging {
            origin: self.current_origin,
        }
    }

    pub fn end_release(
        &mut self,
        now_ms: u64,
        work_area: RectPx,
        dock_size: i32,
    ) -> PointerReleaseOutcome {
        if !self.pressed {
            return PointerReleaseOutcome::None;
        }
        let was_dragging = self.dragging;
        let release_origin = self.current_origin;
        self.pressed = false;
        self.dragging = false;

        if !was_dragging {
            return PointerReleaseOutcome::ClickedToggle;
        }

        let target_side = snap_side_for_x(release_origin.x, dock_size, work_area);
        let target_x = docked_x_for_side(target_side, dock_size, work_area);
        let target_y = clamp_dock_y(release_origin.y, dock_size, work_area);
        let y_ratio = ratio_from_y(target_y, dock_size, work_area);
        let animation = SnapAnimation::new(
            release_origin,
            PointPx::new(target_x, target_y),
            target_side,
            now_ms,
        );

        PointerReleaseOutcome::Snapped {
            side: target_side,
            y_ratio,
            animation,
        }
    }

    pub fn cancel(&mut self) {
        self.pressed = false;
        self.dragging = false;
    }

    /// Handles Win32 `WM_CAPTURECHANGED`, preserving an in-flight drag while the primary mouse
    /// button remains down so `DRAG_POLL_TIMER_ID` continues tracking across `WS_EX_NOACTIVATE`.
    /// Returns `true` when the active press was cancelled.
    pub fn handle_capture_changed(&mut self, lbutton_down: bool) -> bool {
        if !self.pressed || lbutton_down {
            return false;
        }
        self.cancel();
        true
    }
}

/// Re-clamps saved `(side, y_ratio)` inside `work_area` after `WM_DISPLAYCHANGE`, monitor
/// disconnect, or DPI change so the Edge Dock can never drift off-screen.
pub fn reclamp_for_display_change(
    config: &EdgeDockConfig,
    work_area: RectPx,
    dock_size: i32,
    dpi: u32,
    is_idle: bool,
    is_hovered_or_dragging: bool,
) -> (PointPx, f64) {
    let base_x = docked_x_for_side(config.side, dock_size, work_area);
    let peek = edge_peek_offset(
        config.side,
        config.idle_edge_peek,
        is_idle,
        is_hovered_or_dragging,
        dpi,
    );
    let clamped_y = y_from_ratio(config.y_ratio, dock_size, work_area);
    let sanitized_ratio = ratio_from_y(clamped_y, dock_size, work_area);
    (PointPx::new(base_x + peek, clamped_y), sanitized_ratio)
}

/// High-level events emitted by the native Edge Dock window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeDockEvent {
    /// Emitted when the user clicks (`<4px` movement) the Edge Dock to toggle the main Pop-up.
    TogglePopup { side: DockSide, dock_rect: RectPx },
    /// Emitted after a drag release finishes snapping to a monitor edge.
    PositionChanged { side: DockSide, y_ratio: f64 },
}

type EventCallback = Arc<dyn Fn(EdgeDockEvent) + Send + Sync + 'static>;

// -------------------------------------------------------------------------------------------------
// Premultiplied BGRA Supersampled Layered Window Renderer (Zero Extra WebViews / < 50 KB)
// -------------------------------------------------------------------------------------------------

/// Signed distance to the Edge Dock silhouette (negative inside, positive outside).
fn dock_shape_sdf(px: f32, py: f32, w: f32, h: f32, shape: DockVisualShape) -> f32 {
    let r = h * 0.5;
    let cy = h * 0.5;
    match shape {
        DockVisualShape::DraggingPuck => {
            let dx = px - w * 0.5;
            let dy = py - cy;
            dx.hypot(dy) - (w * 0.5)
        }
        DockVisualShape::DockedLeft => {
            let split_x = (w - r).max(0.0);
            if px >= split_x {
                (px - split_x).hypot(py - cy) - r
            } else {
                (-px).max((py - cy).abs() - r)
            }
        }
        DockVisualShape::DockedRight => {
            let split_x = r.min(w);
            if px <= split_x {
                (px - split_x).hypot(py - cy) - r
            } else {
                (px - w).max((py - cy).abs() - r)
            }
        }
    }
}

/// Ray-casting point-in-polygon test against the Folded Monolith `G` mark in 24x24 coordinates.
fn point_in_monolith_g(px: f32, py: f32, w: f32, h: f32, shape: DockVisualShape, scale: f32) -> bool {
    let mark_box = 20.0 * scale;
    let optical_nudge_x = match shape {
        DockVisualShape::DockedLeft => -scale,
        DockVisualShape::DockedRight => scale,
        DockVisualShape::DraggingPuck => 0.0,
    };
    let origin_x = (w - mark_box) * 0.5 + optical_nudge_x;
    let origin_y = (h - mark_box) * 0.5;
    let inv_unit = 24.0 / mark_box;

    let gx = (px - origin_x) * inv_unit;
    let gy = (py - origin_y) * inv_unit;
    if !(2.5..=20.0).contains(&gx) || !(2.5..=21.5).contains(&gy) {
        return false;
    }

    let mut inside = false;
    let mut prev = MONOLITH_G_VERTICES[MONOLITH_G_VERTICES.len() - 1];
    for &(xi, yi) in &MONOLITH_G_VERTICES {
        let (xj, yj) = prev;
        let crosses =
            ((yi > gy) != (yj > gy)) && (gx < (xj - xi) * (gy - yi) / (yj - yi) + xi);
        if crosses {
            inside = !inside;
        }
        prev = (xi, yi);
    }
    inside
}

/// Rasterizes the Smoked Glass (`#2A2A2A` -> `#171717`, neutral `R == G == B`) Edge Dock handle
/// and Folded Monolith `G` mark into premultiplied 32-bit BGRA (`0xAARRGGBB`) pixels using 4x4
/// supersampling for crisp anti-aliased edges on any DPI.
pub fn rasterize_dock_bgra(
    size_px: i32,
    dpi: u32,
    shape: DockVisualShape,
    highlighted: bool,
) -> Vec<u32> {
    let dim = size_px.max(2) as usize;
    let w = dim as f32;
    let h = dim as f32;
    let scale = (dpi.max(BASE_DPI) as f32) / (BASE_DPI as f32);
    let stroke_width = (1.0 * scale).max(1.0);
    let stroke_alpha = if highlighted { 0.28_f32 } else { 0.16_f32 };

    let mut pixels = vec![0_u32; dim * dim];
    const SUB: usize = 4;
    const INV_SAMPLES: f32 = 1.0 / ((SUB * SUB) as f32);

    for iy in 0..dim {
        for ix in 0..dim {
            let mut acc_luma = 0.0_f32;
            let mut acc_alpha = 0.0_f32;

            for sy in 0..SUB {
                let py = (iy as f32) + ((sy as f32) + 0.5) / (SUB as f32);
                let grad_t = (py / h).clamp(0.0, 1.0);
                // Pure neutral carbon Smoked Glass gradient (#2A2A2A -> #171717).
                let bg_luma = 42.0 * (1.0 - grad_t) + 23.0 * grad_t;
                let bg_alpha = 0.94 + 0.02 * grad_t;

                for sx in 0..SUB {
                    let px = (ix as f32) + ((sx as f32) + 0.5) / (SUB as f32);
                    let dist = dock_shape_sdf(px, py, w, h, shape);
                    if dist > 0.0 {
                        continue;
                    }

                    // Premultiplied neutral grayscale pixel (R == G == B).
                    let mut pm_luma = bg_luma * bg_alpha;
                    let mut pm_alpha = bg_alpha;

                    // Crisp 1 DIP inner hairline rim on rounded edges and top/bottom edges.
                    if dist >= -stroke_width {
                        let inv_s = 1.0 - stroke_alpha;
                        pm_luma = 255.0 * stroke_alpha + pm_luma * inv_s;
                        pm_alpha = stroke_alpha + pm_alpha * inv_s;
                    }

                    // Folded Monolith G mark (#F5F5F5, 100% opaque).
                    if point_in_monolith_g(px, py, w, h, shape, scale) {
                        pm_luma = 245.0;
                        pm_alpha = 1.0;
                    }

                    acc_luma += pm_luma;
                    acc_alpha += pm_alpha;
                }
            }

            let alpha_u8 = (acc_alpha * INV_SAMPLES * 255.0).round().clamp(0.0, 255.0) as u32;
            // Clamp premultiplied channel <= alpha so UpdateLayeredWindow never overflows.
            let chan_u8 = (acc_luma * INV_SAMPLES)
                .round()
                .clamp(0.0, alpha_u8 as f32) as u32;
            pixels[iy * dim + ix] =
                (alpha_u8 << 24) | (chan_u8 << 16) | (chan_u8 << 8) | chan_u8;
        }
    }

    pixels
}

// -------------------------------------------------------------------------------------------------
// RAII Win32 Resource Guards (HWND, HDC, HBITMAP)
// -------------------------------------------------------------------------------------------------

struct HwndGuard(HWND);

impl Drop for HwndGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: Destroys the owned Win32 window once; `WM_NCDESTROY` reclaims window state.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

struct MemoryDcGuard(HDC);

impl Drop for MemoryDcGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: Frees memory DC created by `CreateCompatibleDC`.
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct DibSurfaceGuard {
    dc: MemoryDcGuard,
    bitmap: HBITMAP,
    prev_obj: HGDIOBJ,
    bits: *mut u32,
    size: SizePx,
}

impl DibSurfaceGuard {
    fn create(size: SizePx) -> Result<Self, GlossaError> {
        let width = size.width.max(2);
        let height = size.height.max(2);

        // SAFETY: Passing `None` creates a memory DC compatible with the primary display.
        let dc_raw = unsafe { CreateCompatibleDC(None) };
        if dc_raw.is_invalid() {
            return Err(GlossaError::new(
                ErrorCode::Platform,
                "CreateCompatibleDC failed for Edge Dock layered surface.",
            ));
        }
        let dc = MemoryDcGuard(dc_raw);

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative height creates a top-down 32-bit BGRA DIB matching our rasterizer.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: Valid `BITMAPINFO` header and writable `bits` out pointer.
        let bitmap = unsafe {
            CreateDIBSection(dc.0, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|err| {
                GlossaError::new(
                    ErrorCode::Platform,
                    format!("CreateDIBSection failed for Edge Dock: {err}"),
                )
            })?
        };
        if bits.is_null() {
            // SAFETY: Bitmap was allocated by `CreateDIBSection` and is not selected yet.
            unsafe {
                let _ = DeleteObject(bitmap);
            }
            return Err(GlossaError::new(
                ErrorCode::Platform,
                "CreateDIBSection returned a null pixel buffer.",
            ));
        }

        // SAFETY: Selects our newly allocated DIB into our private memory DC.
        let prev_obj = unsafe { SelectObject(dc.0, bitmap) };
        Ok(Self {
            dc,
            bitmap,
            prev_obj,
            bits: bits.cast::<u32>(),
            size: SizePx::new(width, height),
        })
    }

    fn write_pixels(&mut self, pixels: &[u32]) {
        let count = (self.size.width as usize) * (self.size.height as usize);
        let to_copy = count.min(pixels.len());
        // SAFETY: `self.bits` owns `count` 32-bit pixels for the lifetime of `self.bitmap`.
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, to_copy);
        }
    }

    fn hdc(&self) -> HDC {
        self.dc.0
    }

    fn size(&self) -> SizePx {
        self.size
    }
}

impl Drop for DibSurfaceGuard {
    fn drop(&mut self) {
        // SAFETY: Restore previous GDI object before deleting our DIB section and DC.
        unsafe {
            if !self.prev_obj.is_invalid() {
                let _ = SelectObject(self.dc.0, self.prev_obj);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
        }
    }
}

fn present_layered_dock(
    hwnd: HWND,
    origin: PointPx,
    size_px: i32,
    dpi: u32,
    shape: DockVisualShape,
    highlighted: bool,
) -> Result<(), GlossaError> {
    let mut surface = DibSurfaceGuard::create(SizePx::new(size_px, size_px))?;
    let pixels = rasterize_dock_bgra(size_px, dpi, shape, highlighted);
    surface.write_pixels(&pixels);

    let pt_dst = POINT {
        x: origin.x,
        y: origin.y,
    };
    let win_size = SIZE {
        cx: surface.size().width,
        cy: surface.size().height,
    };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };

    // SAFETY: Valid layered HWND, compatible memory DC, and premultiplied alpha blend config.
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            HDC::default(),
            Some(&pt_dst),
            Some(&win_size),
            surface.hdc(),
            Some(&pt_src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
    .map_err(|err| {
        GlossaError::new(
            ErrorCode::Platform,
            format!("UpdateLayeredWindow failed for Edge Dock: {err}"),
        )
    })
}

// -------------------------------------------------------------------------------------------------
// Win32 Window Procedure State & Public EdgeDock Controller
// -------------------------------------------------------------------------------------------------

struct EdgeDockWindowState {
    config: EdgeDockConfig,
    work_area: RectPx,
    dpi: u32,
    size_px: i32,
    origin: PointPx,
    shape: DockVisualShape,
    hovered: bool,
    tracking_mouse: bool,
    is_idle: bool,
    drag: PointerDragState,
    snap: Option<SnapAnimation>,
    clock_start: Instant,
    on_event: EventCallback,
}

impl EdgeDockWindowState {
    fn now_ms(&self) -> u64 {
        self.clock_start.elapsed().as_millis() as u64
    }

    fn current_dock_rect(&self) -> RectPx {
        RectPx::from_origin_size(self.origin, SizePx::new(self.size_px, self.size_px))
    }

    fn repaint(&self, hwnd: HWND) {
        let highlighted = self.hovered || self.drag.is_dragging();
        let _ = present_layered_dock(
            hwnd,
            self.origin,
            self.size_px,
            self.dpi,
            self.shape,
            highlighted,
        );
    }

    fn arm_idle_timer(&mut self, hwnd: HWND) {
        if self.config.idle_edge_peek && !self.hovered && !self.drag.is_dragging() {
            // SAFETY: Standard Win32 timer tied to our valid dock HWND.
            unsafe {
                let _ = SetTimer(hwnd, IDLE_PEEK_TIMER_ID, IDLE_PEEK_DELAY_MS as u32, None);
            }
        }
    }

    fn cancel_idle_peek(&mut self, hwnd: HWND) {
        // SAFETY: Cancelling an optional timer on our valid dock HWND is safe even if inactive.
        unsafe {
            let _ = KillTimer(hwnd, IDLE_PEEK_TIMER_ID);
        }
        if self.is_idle {
            self.is_idle = false;
            if self.snap.is_none() && !self.drag.is_dragging() {
                self.origin.x = docked_x_for_side(self.config.side, self.size_px, self.work_area);
                self.repaint(hwnd);
            }
        }
    }

    fn sync_from_monitor(&mut self, hwnd: HWND, anchor_point: PointPx) {
        if let Ok(metrics) = monitor_metrics_for_point(anchor_point) {
            self.work_area = metrics.work_area;
            self.dpi = metrics.dpi;
            self.size_px = dock_size_px(self.dpi);
        }
        let (clamped_origin, sanitized_ratio) = reclamp_for_display_change(
            &self.config,
            self.work_area,
            self.size_px,
            self.dpi,
            self.is_idle,
            self.hovered || self.drag.is_dragging(),
        );
        self.config.y_ratio = sanitized_ratio;
        self.origin = clamped_origin;
        self.shape = DockVisualShape::for_side(self.config.side);
        self.repaint(hwnd);
    }

    fn track_drag_cursor(&mut self, hwnd: HWND, cursor: PointPx) {
        if let Ok(metrics) = monitor_metrics_for_point(cursor) {
            self.work_area = metrics.work_area;
            if metrics.dpi != self.dpi {
                self.dpi = metrics.dpi;
                self.size_px = dock_size_px(self.dpi);
            }
        }
        if let PointerMoveOutcome::Dragging { origin } =
            self.drag
                .update_move(cursor, self.dpi, self.work_area, self.size_px)
        {
            // SAFETY: Windows does not always re-send `WM_SETCURSOR` mid-drag while captured.
            unsafe {
                if let Ok(cur) = LoadCursorW(None, IDC_SIZEALL) {
                    let _ = SetCursor(cur);
                }
            }
            let changed = self.origin != origin || self.shape != DockVisualShape::DraggingPuck;
            self.origin = origin;
            self.shape = DockVisualShape::DraggingPuck;
            if changed {
                self.repaint(hwnd);
            }
        }
    }

    fn complete_pointer_release(&mut self, hwnd: HWND) {
        // SAFETY: Cancelling an optional timer on our valid dock HWND is safe even if inactive.
        unsafe {
            let _ = KillTimer(hwnd, DRAG_POLL_TIMER_ID);
        }

        if let Some(cursor) = current_cursor_point() {
            if let Ok(metrics) = monitor_metrics_for_point(cursor) {
                self.work_area = metrics.work_area;
                self.dpi = metrics.dpi;
                self.size_px = dock_size_px(self.dpi);
            }
            if let PointerMoveOutcome::Dragging { origin } =
                self.drag
                    .update_move(cursor, self.dpi, self.work_area, self.size_px)
            {
                self.origin = origin;
                self.shape = DockVisualShape::DraggingPuck;
            }
        }

        let now = self.now_ms();
        // Complete `end_release` BEFORE `ReleaseCapture()` because `ReleaseCapture()` dispatches
        // `WM_CAPTURECHANGED` synchronously and would otherwise clear `pressed`.
        let outcome = self.drag.end_release(now, self.work_area, self.size_px);

        // SAFETY: Releases mouse capture if held by this thread after drag state is finalized,
        // and actively restores the resting hand cursor.
        unsafe {
            let _ = ReleaseCapture();
            if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                let _ = SetCursor(cur);
            }
        }

        match outcome {
            PointerReleaseOutcome::ClickedToggle => {
                let event = EdgeDockEvent::TogglePopup {
                    side: self.config.side,
                    dock_rect: self.current_dock_rect(),
                };
                (self.on_event)(event);
            }
            PointerReleaseOutcome::Snapped {
                side,
                y_ratio,
                animation,
            } => {
                self.config.side = side;
                self.config.y_ratio = y_ratio;
                self.snap = Some(animation);
                // SAFETY: Starts the 16ms magnetic snap animation timer on our valid dock HWND.
                unsafe {
                    let _ = SetTimer(hwnd, SNAP_ANIM_TIMER_ID, SNAP_FRAME_INTERVAL_MS, None);
                }
            }
            PointerReleaseOutcome::None => {}
        }
    }
}

fn ensure_window_class_registered() -> Result<(), GlossaError> {
    static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
    let result = REGISTERED.get_or_init(|| {
        // SAFETY: Registers a single process-wide window class with our `dock_wnd_proc`.
        unsafe {
            let cursor = LoadCursorW(None, IDC_HAND).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(dock_wnd_proc),
                hInstance: HINSTANCE::default(),
                hCursor: cursor,
                lpszClassName: DOCK_WINDOW_CLASS,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err("RegisterClassExW failed for GlossaMagneticEdgeDockClass".to_owned());
            }
            Ok(())
        }
    });

    match result {
        Ok(()) => Ok(()),
        Err(msg) => Err(GlossaError::new(ErrorCode::Platform, msg.clone())),
    }
}

/// Native Win32 Magnetic Edge Dock handle (`44x44` DIP Layered Window).
///
/// Dropping `EdgeDock` destroys the Win32 layered window and frees all GDI/window resources.
pub struct EdgeDock {
    hwnd: HwndGuard,
}

impl EdgeDock {
    /// Creates and optionally displays the native Magnetic Edge Dock layered window.
    pub fn create(
        config: EdgeDockConfig,
        on_event: impl Fn(EdgeDockEvent) + Send + Sync + 'static,
    ) -> Result<Self, GlossaError> {
        ensure_window_class_registered()?;

        let sanitized = config.sanitized();
        let initial_metrics = monitor_metrics_for_point(PointPx::new(0, 0))?;
        let size_px = dock_size_px(initial_metrics.dpi);
        let (origin, sanitized_ratio) = reclamp_for_display_change(
            &sanitized,
            initial_metrics.work_area,
            size_px,
            initial_metrics.dpi,
            false,
            false,
        );
        let mut initial_cfg = sanitized;
        initial_cfg.y_ratio = sanitized_ratio;

        let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

        // SAFETY: Class is registered above; window starts hidden and non-activating.
        let raw_hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                DOCK_WINDOW_CLASS,
                w!("Glossa Edge Dock"),
                WS_POPUP,
                origin.x,
                origin.y,
                size_px,
                size_px,
                None,
                None,
                HINSTANCE::default(),
                None,
            )
        }
        .map_err(|err| {
            GlossaError::new(
                ErrorCode::Platform,
                format!("CreateWindowExW failed for Edge Dock: {err}"),
            )
        })?;

        let hwnd_guard = HwndGuard(raw_hwnd);

        // Prefer per-window DPI if Windows already assigned a monitor DPI on creation.
        // SAFETY: Valid HWND just returned by `CreateWindowExW`.
        let window_dpi = unsafe { GetDpiForWindow(raw_hwnd) };
        let effective_dpi = if window_dpi >= BASE_DPI {
            window_dpi
        } else {
            initial_metrics.dpi
        };
        let effective_size = dock_size_px(effective_dpi);

        let state = Box::new(EdgeDockWindowState {
            config: initial_cfg.clone(),
            work_area: initial_metrics.work_area,
            dpi: effective_dpi,
            size_px: effective_size,
            origin,
            shape: DockVisualShape::for_side(initial_cfg.side),
            hovered: false,
            tracking_mouse: false,
            is_idle: false,
            drag: PointerDragState::default(),
            snap: None,
            clock_start: Instant::now(),
            on_event: Arc::new(on_event),
        });

        let state_ptr = Box::into_raw(state);
        // SAFETY: Stores owned state pointer on the window; reclaimed in `WM_NCDESTROY`.
        unsafe {
            SetWindowLongPtrW(raw_hwnd, GWLP_USERDATA, state_ptr as isize);
            (*state_ptr).repaint(raw_hwnd);
            if initial_cfg.enabled {
                let _ = ShowWindow(raw_hwnd, SW_SHOWNOACTIVATE);
                (*state_ptr).arm_idle_timer(raw_hwnd);
            }
        }

        Ok(Self { hwnd: hwnd_guard })
    }

    /// Returns the native Win32 `HWND` (suitable for passing to `ZOrderKeeper::start`).
    pub fn hwnd(&self) -> HWND {
        self.hwnd.0
    }

    /// Shows or hides the Edge Dock without stealing focus.
    pub fn set_visible(&self, visible: bool) {
        let cmd = if visible {
            SW_SHOWNOACTIVATE
        } else {
            SW_HIDE
        };
        // SAFETY: Owned valid HWND.
        unsafe {
            let _ = ShowWindow(self.hwnd.0, cmd);
        }
    }

    /// Applies updated `EdgeDockConfig` settings (side, `y_ratio`, `idle_edge_peek`, `enabled`).
    pub fn update_config(&self, config: &EdgeDockConfig) {
        let sanitized = config.sanitized();
        // SAFETY: `GWLP_USERDATA` points to our `EdgeDockWindowState` while `self.hwnd` is alive.
        unsafe {
            if let Some(state) = state_from_hwnd(self.hwnd.0) {
                state.config = sanitized.clone();
                state.is_idle = false;
                state.cancel_idle_peek(self.hwnd.0);
                let center = PointPx::new(
                    state.origin.x + state.size_px / 2,
                    state.origin.y + state.size_px / 2,
                );
                state.sync_from_monitor(self.hwnd.0, center);
                self.set_visible(sanitized.enabled);
                if sanitized.enabled {
                    state.arm_idle_timer(self.hwnd.0);
                }
            }
        }
    }

    /// Returns the current screen rectangle of the Edge Dock.
    pub fn current_rect(&self) -> Option<RectPx> {
        // SAFETY: `GWLP_USERDATA` points to our `EdgeDockWindowState` while `self.hwnd` is alive.
        unsafe { state_from_hwnd(self.hwnd.0).map(|state| state.current_dock_rect()) }
    }
}

unsafe fn state_from_hwnd<'a>(hwnd: HWND) -> Option<&'a mut EdgeDockWindowState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EdgeDockWindowState;
    ptr.as_mut()
}

fn current_cursor_point() -> Option<PointPx> {
    let mut pt = POINT::default();
    // SAFETY: Valid writable `POINT`.
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            Some(PointPx::new(pt.x, pt.y))
        } else {
            None
        }
    }
}

fn is_vk_lbutton_down() -> bool {
    // SAFETY: Read-only Win32 key-state check for primary mouse button.
    unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),

        WM_SETCURSOR => {
            if let Some(state) = state_from_hwnd(hwnd) {
                let cursor_id = if state.drag.is_dragging() {
                    IDC_SIZEALL
                } else {
                    IDC_HAND
                };
                if let Ok(cursor) = LoadCursorW(None, cursor_id) {
                    let _ = SetCursor(cursor);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),

        WM_LBUTTONDOWN => {
            if let Some(state) = state_from_hwnd(hwnd) {
                if let Some(cursor) = current_cursor_point() {
                    let _ = KillTimer(hwnd, SNAP_ANIM_TIMER_ID);
                    state.snap = None;
                    state.cancel_idle_peek(hwnd);
                    state.drag.begin_press(cursor, state.origin);
                    let _ = SetCapture(hwnd);
                    let _ = SetTimer(hwnd, DRAG_POLL_TIMER_ID, DRAG_POLL_INTERVAL_MS, None);
                }
            }
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            if let Some(state) = state_from_hwnd(hwnd) {
                if !state.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_HOVER,
                        hwndTrack: hwnd,
                        dwHoverTime: 20,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        state.tracking_mouse = true;
                    }
                }
                let hover_changed = !state.hovered;
                state.hovered = true;
                state.cancel_idle_peek(hwnd);

                if state.drag.is_pressed() {
                    if let Some(cursor) = current_cursor_point() {
                        state.track_drag_cursor(hwnd, cursor);
                    }
                } else if hover_changed {
                    state.repaint(hwnd);
                }
            }
            LRESULT(0)
        }

        WM_MOUSEHOVER => {
            if let Some(state) = state_from_hwnd(hwnd) {
                state.hovered = true;
                state.cancel_idle_peek(hwnd);
                state.repaint(hwnd);
            }
            LRESULT(0)
        }

        WM_MOUSELEAVE => {
            if let Some(state) = state_from_hwnd(hwnd) {
                state.tracking_mouse = false;
                state.hovered = false;
                state.repaint(hwnd);
                state.arm_idle_timer(hwnd);
            }
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            if let Some(state) = state_from_hwnd(hwnd) {
                state.complete_pointer_release(hwnd);
            } else {
                let _ = KillTimer(hwnd, DRAG_POLL_TIMER_ID);
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }

        WM_CAPTURECHANGED => {
            if let Some(state) = state_from_hwnd(hwnd) {
                if state.drag.is_pressed() {
                    if state.drag.handle_capture_changed(is_vk_lbutton_down()) {
                        let _ = KillTimer(hwnd, DRAG_POLL_TIMER_ID);
                        let center = PointPx::new(
                            state.origin.x + state.size_px / 2,
                            state.origin.y + state.size_px / 2,
                        );
                        state.sync_from_monitor(hwnd, center);
                    } else {
                        let _ = SetTimer(hwnd, DRAG_POLL_TIMER_ID, DRAG_POLL_INTERVAL_MS, None);
                    }
                }
            }
            LRESULT(0)
        }

        WM_TIMER => {
            if let Some(state) = state_from_hwnd(hwnd) {
                match wparam.0 {
                    DRAG_POLL_TIMER_ID => {
                        if !state.drag.is_pressed() {
                            let _ = KillTimer(hwnd, DRAG_POLL_TIMER_ID);
                        } else if is_vk_lbutton_down() {
                            if let Some(cursor) = current_cursor_point() {
                                state.track_drag_cursor(hwnd, cursor);
                            }
                        } else {
                            state.complete_pointer_release(hwnd);
                        }
                    }
                    SNAP_ANIM_TIMER_ID => {
                        if let Some(anim) = state.snap {
                            let now = state.now_ms();
                            let (next_origin, finished) = anim.sample(now);
                            state.origin = next_origin;
                            if finished {
                                let _ = KillTimer(hwnd, SNAP_ANIM_TIMER_ID);
                                state.snap = None;
                                state.shape = DockVisualShape::for_side(anim.target_side);
                                state.repaint(hwnd);
                                state.arm_idle_timer(hwnd);
                                (state.on_event)(EdgeDockEvent::PositionChanged {
                                    side: state.config.side,
                                    y_ratio: state.config.y_ratio,
                                });
                            } else {
                                state.repaint(hwnd);
                            }
                        } else {
                            let _ = KillTimer(hwnd, SNAP_ANIM_TIMER_ID);
                        }
                    }
                    IDLE_PEEK_TIMER_ID => {
                        let _ = KillTimer(hwnd, IDLE_PEEK_TIMER_ID);
                        if state.config.idle_edge_peek
                            && !state.hovered
                            && !state.drag.is_dragging()
                            && state.snap.is_none()
                        {
                            state.is_idle = true;
                            let base_x =
                                docked_x_for_side(state.config.side, state.size_px, state.work_area);
                            let peek = edge_peek_offset(
                                state.config.side,
                                true,
                                true,
                                false,
                                state.dpi,
                            );
                            state.origin.x = base_x + peek;
                            let _ = SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                state.origin.x,
                                state.origin.y,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                            );
                            state.repaint(hwnd);
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }

        WM_DISPLAYCHANGE => {
            if let Some(state) = state_from_hwnd(hwnd) {
                let _ = KillTimer(hwnd, SNAP_ANIM_TIMER_ID);
                state.snap = None;
                let anchor = PointPx::new(
                    state.origin.x + state.size_px / 2,
                    state.origin.y + state.size_px / 2,
                );
                state.sync_from_monitor(hwnd, anchor);
            }
            LRESULT(0)
        }

        WM_DPICHANGED => {
            if let Some(state) = state_from_hwnd(hwnd) {
                let new_dpi = ((wparam.0 & 0xffff) as u32).max(BASE_DPI);
                state.dpi = new_dpi;
                state.size_px = dock_size_px(new_dpi);
                let anchor = PointPx::new(
                    state.origin.x + state.size_px / 2,
                    state.origin.y + state.size_px / 2,
                );
                state.sync_from_monitor(hwnd, anchor);
            }
            LRESULT(0)
        }

        WM_NCDESTROY => {
            let _ = KillTimer(hwnd, SNAP_ANIM_TIMER_ID);
            let _ = KillTimer(hwnd, IDLE_PEEK_TIMER_ID);
            let _ = KillTimer(hwnd, DRAG_POLL_TIMER_ID);
            let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EdgeDockWindowState;
            if !raw.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(raw));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DOCK_Y_RATIO_MAX, DOCK_Y_RATIO_MIN};

    const WORK_1080P: RectPx = RectPx::new(0, 0, 1920, 1040);

    #[test]
    fn dock_size_scales_cleanly_across_dpi_levels() {
        assert_eq!(dock_size_px(96), 44);
        assert_eq!(dock_size_px(120), 55);
        assert_eq!(dock_size_px(144), 66);
        assert_eq!(dock_size_px(192), 88);
    }

    #[test]
    fn corner_radii_match_left_right_and_dragging_puck_silhouettes() {
        let left = corner_radii_for_shape(DockVisualShape::DockedLeft, 44);
        assert_eq!(
            left,
            CornerRadii {
                top_left: 0.0,
                top_right: 22.0,
                bottom_right: 22.0,
                bottom_left: 0.0,
            }
        );

        let right = corner_radii_for_shape(DockVisualShape::DockedRight, 44);
        assert_eq!(
            right,
            CornerRadii {
                top_left: 22.0,
                top_right: 0.0,
                bottom_right: 0.0,
                bottom_left: 22.0,
            }
        );

        let puck = corner_radii_for_shape(DockVisualShape::DraggingPuck, 66);
        assert_eq!(
            puck,
            CornerRadii {
                top_left: 33.0,
                top_right: 33.0,
                bottom_right: 33.0,
                bottom_left: 33.0,
            }
        );
    }

    #[test]
    fn snap_side_picks_shortest_horizontal_half_across_multi_monitor_coords() {
        // Primary monitor midpoint is 960.
        assert_eq!(snap_side_for_x(400, 44, WORK_1080P), DockSide::Left);
        assert_eq!(snap_side_for_x(937, 44, WORK_1080P), DockSide::Left);
        assert_eq!(snap_side_for_x(938, 44, WORK_1080P), DockSide::Right);
        assert_eq!(snap_side_for_x(1876, 44, WORK_1080P), DockSide::Right);

        // Secondary left monitor [-1920, 0), midpoint = -960.
        let left_monitor = RectPx::new(-1920, 0, 0, 1040);
        assert_eq!(snap_side_for_x(-1500, 44, left_monitor), DockSide::Left);
        assert_eq!(snap_side_for_x(-200, 44, left_monitor), DockSide::Right);
    }

    #[test]
    fn docked_x_flushes_to_work_area_edges() {
        assert_eq!(docked_x_for_side(DockSide::Left, 44, WORK_1080P), 0);
        assert_eq!(docked_x_for_side(DockSide::Right, 44, WORK_1080P), 1876);

        // Taskbar docked on the left shifts rcWork.left to 64.
        let left_taskbar = RectPx::new(64, 0, 1920, 1080);
        assert_eq!(docked_x_for_side(DockSide::Left, 66, left_taskbar), 64);
        assert_eq!(docked_x_for_side(DockSide::Right, 66, left_taskbar), 1854);
    }

    #[test]
    fn cubic_bezier_snap_ease_matches_fast_out_curve_and_is_monotonic() {
        assert_eq!(cubic_bezier_snap_ease(-0.5), 0.0);
        assert_eq!(cubic_bezier_snap_ease(0.0), 0.0);
        assert_eq!(cubic_bezier_snap_ease(1.0), 1.0);
        assert_eq!(cubic_bezier_snap_ease(2.0), 1.0);

        // cubic-bezier(0.22, 1, 0.36, 1) rises steeply early (> 0.85 by t = 0.5).
        let mid = cubic_bezier_snap_ease(0.5);
        assert!(mid > 0.85 && mid < 0.99, "unexpected midpoint value: {mid}");

        let mut prev = 0.0;
        for step in 1..=100 {
            let val = cubic_bezier_snap_ease((step as f64) / 100.0);
            assert!(val >= prev, "ease curve must be monotonic");
            prev = val;
        }
    }

    #[test]
    fn snap_animation_reaches_target_at_460ms() {
        let anim =
            SnapAnimation::new(PointPx::new(800, 400), PointPx::new(0, 400), DockSide::Left, 1000);
        let (p0, done0) = anim.sample(1000);
        assert_eq!(p0, PointPx::new(800, 400));
        assert!(!done0);

        let (p_mid, done_mid) = anim.sample(1230);
        assert!(!done_mid);
        assert!(
            p_mid.x < 200 && p_mid.x > 0,
            "expected fast ease-out, got {}",
            p_mid.x
        );

        let (p_end, done_end) = anim.sample(1460);
        assert_eq!(p_end, PointPx::new(0, 400));
        assert!(done_end);
    }

    #[test]
    fn pointer_below_4px_threshold_clicks_without_moving_dock() {
        let mut drag = PointerDragState::default();
        drag.begin_press(PointPx::new(1900, 520), PointPx::new(1876, 500));

        // 3px diagonal movement stays below 4px threshold at 96 DPI (3^2 + 2^2 = 13 < 16).
        let mv = drag.update_move(PointPx::new(1897, 522), 96, WORK_1080P, 44);
        assert_eq!(mv, PointerMoveOutcome::PressedBelowThreshold);
        assert!(!drag.is_dragging());

        let rel = drag.end_release(5_000, WORK_1080P, 44);
        assert_eq!(rel, PointerReleaseOutcome::ClickedToggle);
    }

    #[test]
    fn pointer_at_or_above_4px_drags_and_snaps_magnetically_on_release() {
        let mut drag = PointerDragState::default();
        drag.begin_press(PointPx::new(1900, 520), PointPx::new(1876, 500));

        // Drag left across screen midline into left half.
        let mv = drag.update_move(PointPx::new(400, 320), 96, WORK_1080P, 44);
        assert_eq!(
            mv,
            PointerMoveOutcome::Dragging {
                origin: PointPx::new(376, 300)
            }
        );
        assert!(drag.is_dragging());

        match drag.end_release(10_000, WORK_1080P, 44) {
            PointerReleaseOutcome::Snapped {
                side,
                y_ratio,
                animation,
            } => {
                assert_eq!(side, DockSide::Left);
                assert_eq!(animation.target, PointPx::new(0, 300));
                assert_eq!(animation.duration_ms, SNAP_DURATION_MS);
                assert!((y_ratio - (300.0 / 996.0)).abs() < 1e-4);
            }
            other => panic!("expected Snapped outcome, got {other:?}"),
        }
    }

    #[test]
    fn end_release_before_capture_change_preserves_click_and_full_right_to_left_drag_snap() {
        // 1. Click (<4px): finalizing `end_release` before `ReleaseCapture()` emits `ClickedToggle`
        //    and ensures a subsequent synchronous `WM_CAPTURECHANGED` is a no-op.
        let mut click_drag = PointerDragState::default();
        click_drag.begin_press(PointPx::new(1900, 520), PointPx::new(1876, 500));
        let click_outcome = click_drag.end_release(1_000, WORK_1080P, 44);
        assert_eq!(click_outcome, PointerReleaseOutcome::ClickedToggle);
        assert!(!click_drag.is_pressed());
        assert!(!click_drag.handle_capture_changed(false));

        // 2. Full right-to-left drag across the desktop: even if Win32 drops capture mid-drag on a
        //    `WS_EX_NOACTIVATE` layered window while VK_LBUTTON is still down, drag continues and
        //    snaps cleanly to `DockSide::Left`.
        let mut across = PointerDragState::default();
        across.begin_press(PointPx::new(1898, 520), PointPx::new(1876, 500));
        let mid_move = across.update_move(PointPx::new(1100, 480), 96, WORK_1080P, 44);
        assert_eq!(
            mid_move,
            PointerMoveOutcome::Dragging {
                origin: PointPx::new(1078, 460)
            }
        );

        // Capture slips while left button is still held -> must NOT cancel.
        assert!(!across.handle_capture_changed(true));
        assert!(across.is_pressed());
        assert!(across.is_dragging());

        // Drag poll timer tracks pointer all the way to the left edge.
        let left_move = across.update_move(PointPx::new(34, 420), 96, WORK_1080P, 44);
        assert_eq!(
            left_move,
            PointerMoveOutcome::Dragging {
                origin: PointPx::new(12, 400)
            }
        );

        match across.end_release(2_000, WORK_1080P, 44) {
            PointerReleaseOutcome::Snapped {
                side,
                animation,
                ..
            } => {
                assert_eq!(side, DockSide::Left);
                assert_eq!(animation.target, PointPx::new(0, 400));
                assert_eq!(animation.target_side, DockSide::Left);
            }
            other => panic!("expected left-edge snap, got {other:?}"),
        }

        // Subsequent capture change after release is a no-op; releasing while button is up cancels.
        assert!(!across.handle_capture_changed(false));
        across.begin_press(PointPx::new(20, 420), PointPx::new(0, 400));
        assert!(across.handle_capture_changed(false));
        assert!(!across.is_pressed());
    }

    #[test]
    fn idle_edge_peek_shifts_6_dip_toward_edge_and_restores_on_hover() {
        assert_eq!(edge_peek_offset(DockSide::Left, true, true, false, 96), -6);
        assert_eq!(edge_peek_offset(DockSide::Right, true, true, false, 96), 6);
        // 150% DPI -> 6 * 1.5 = 9px
        assert_eq!(edge_peek_offset(DockSide::Left, true, true, false, 144), -9);
        assert_eq!(edge_peek_offset(DockSide::Right, true, true, false, 144), 9);

        // Hover or drag immediately restores to 0px.
        assert_eq!(edge_peek_offset(DockSide::Left, true, true, true, 96), 0);
        // Disabled or not idle stays at 0px.
        assert_eq!(edge_peek_offset(DockSide::Right, false, true, false, 96), 0);
        assert_eq!(edge_peek_offset(DockSide::Right, true, false, false, 96), 0);
    }

    #[test]
    fn display_change_reclamps_saved_position_inside_smaller_work_area() {
        let cfg = EdgeDockConfig {
            enabled: true,
            side: DockSide::Right,
            y_ratio: 1.4,
            idle_edge_peek: false,
        };
        let laptop_720p = RectPx::new(0, 0, 1280, 680);
        let (origin, ratio) = reclamp_for_display_change(&cfg, laptop_720p, 44, 96, false, false);

        assert_eq!(origin.x, 1280 - 44);
        assert!(origin.y >= laptop_720p.top && origin.y + 44 <= laptop_720p.bottom);
        assert!((ratio - DOCK_Y_RATIO_MAX).abs() < 0.01);

        let low_cfg = EdgeDockConfig {
            enabled: true,
            side: DockSide::Left,
            y_ratio: -0.5,
            idle_edge_peek: false,
        };
        let (low_origin, low_ratio) =
            reclamp_for_display_change(&low_cfg, laptop_720p, 44, 96, false, false);
        assert_eq!(low_origin.x, 0);
        assert!((low_ratio - DOCK_Y_RATIO_MIN).abs() < 0.01);
    }

    #[test]
    fn rasterizer_enforces_neutral_smoked_glass_silhouettes_and_monolith_g() {
        let right = rasterize_dock_bgra(44, 96, DockVisualShape::DockedRight, false);
        assert_eq!(right.len(), 44 * 44);
        // Top-left corner is rounded away -> fully transparent.
        assert_eq!(right[0] >> 24, 0);
        // Right flush edge middle pixel is opaque Smoked Glass.
        assert!((right[22 * 44 + 43] >> 24) > 200);

        let left = rasterize_dock_bgra(44, 96, DockVisualShape::DockedLeft, false);
        // Top-right corner is rounded away -> fully transparent.
        assert_eq!(left[43] >> 24, 0);
        // Left flush edge middle pixel is opaque Smoked Glass.
        assert!((left[22 * 44] >> 24) > 200);

        let puck = rasterize_dock_bgra(44, 96, DockVisualShape::DraggingPuck, true);
        // All four outer corners are transparent on the circular puck.
        assert_eq!(puck[0] >> 24, 0);
        assert_eq!(puck[43] >> 24, 0);
        assert_eq!(puck[43 * 44] >> 24, 0);
        assert_eq!(puck[43 * 44 + 43] >> 24, 0);

        // Every rendered pixel across the puck must preserve strict monochrome neutrality (R==G==B)
        // and include bright #F5F5F5 pixels from the Folded Monolith G mark.
        let mut bright_g_pixels = 0_usize;
        for &px in &puck {
            let a = (px >> 24) & 0xff;
            let r = (px >> 16) & 0xff;
            let g = (px >> 8) & 0xff;
            let b = px & 0xff;
            assert_eq!(r, g);
            assert_eq!(g, b);
            assert!(r <= a, "premultiplied channel must never exceed alpha");
            if a == 255 && r >= 240 {
                bright_g_pixels += 1;
            }
        }
        assert!(
            bright_g_pixels > 40,
            "expected Folded Monolith G mark pixels, found {bright_g_pixels}"
        );
    }
}
