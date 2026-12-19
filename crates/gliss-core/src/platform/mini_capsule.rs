//! Native Win32 Selection Mini-Capsule (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`).
//!
//! Renders the 34px Raycast Monochrome Smoked Glass pill:
//! `[ G Translate Alt+Q | Save Word ]`
//! into a 32-bit premultiplied BGRA DIB presented with `UpdateLayeredWindow`, using an analytical
//! SDF rasterizer for crisp anti-aliased pill geometry, hairline borders, Folded Monolith G mark,
//! and bookmark icon, paired with anti-aliased alpha-composited Segoe UI text labels.
//!
//! Non-negotiable invariants:
//! - Never steals keyboard focus (`WS_EX_NOACTIVATE`, `SW_SHOWNOACTIVATE`, `MA_NOACTIVATE`).
//! - Positioned 6px below selection/cursor and strictly clamped inside `MonitorFromPoint` `rcWork`,
//!   flipping 6px above when near the bottom edge or taskbar.
//! - Clicking `"Save Word"` flips the right label to `"Saved"` for 900ms without opening the main
//!   pop-up or stealing focus.
//! - Dismisses on outside click, scroll (`EVENT_SYSTEM_SCROLLINGSTART`), typing, or 6s idle.
//! - Zero `WH_MOUSE_LL`, zero `WH_KEYBOARD_LL`, and zero foreground app-name tracking.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    GetMonitorInfoW, MonitorFromPoint, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA,
    AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_LEFT,
    DT_NOCLIP, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_MEDIUM, FW_SEMIBOLD, HBITMAP, HDC, HFONT,
    HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_TT_PRECIS, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_DELETE, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON, VK_RETURN, VK_SPACE,
    VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetCursor, SetTimer, SetWindowLongPtrW, ShowWindow, TranslateMessage, UpdateLayeredWindow,
    GWLP_USERDATA, HTCLIENT, IDC_ARROW, IDC_HAND, MA_NOACTIVATE, MSG, SW_HIDE, SW_SHOWNOACTIVATE,
    ULW_ALPHA, WM_CLOSE, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_NCHITTEST, WM_SETCURSOR, WM_TIMER, WM_USER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::ipc::{ErrorCode, GlissError};

/// Standard DIP height of the Selection Mini-Capsule pill.
pub const CAPSULE_HEIGHT_DIP: i32 = 34;

/// Standard DIP width of the Selection Mini-Capsule pill (`[ G Translate Alt+Q | Save Word ]`).
pub const CAPSULE_WIDTH_DIP: i32 = 276;

/// Divider X position in DIPs separating the Translate zone (left) and Save Word zone (right).
pub const CAPSULE_DIVIDER_X_DIP: i32 = 152;

/// Vertical gap in DIPs between the selection/cursor anchor and the capsule.
pub const CAPSULE_ANCHOR_GAP_DIP: i32 = 22;

/// Duration in milliseconds that `"Save Word"` displays `"Saved"` after click.
pub const SAVED_FEEDBACK_MS: u64 = 900;

/// Idle auto-dismiss duration in milliseconds.
pub const IDLE_DISMISS_MS: u64 = 6_000;

/// Active polling timer interval in milliseconds while the capsule is visible.
const ACTIVE_POLL_TIMER_MS: u32 = 25;

/// Timer identifier for hover/dismiss/saved-feedback checks (active only while visible).
const CAPSULE_TIMER_ID: usize = 0x7425;

/// Custom window message notifying the capsule thread to drain its command channel.
const WM_CAPSULE_COMMAND: u32 = WM_USER + 42;

/// Screen-space rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ScreenRect {
    pub fn from_point(x: i32, y: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x,
            bottom: y,
        }
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Computed placement for the Selection Mini-Capsule inside a monitor work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapsulePlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub flipped_above: bool,
}

impl CapsulePlacement {
    pub fn rect(self) -> ScreenRect {
        ScreenRect {
            left: self.x,
            top: self.y,
            right: self.x + self.width,
            bottom: self.y + self.height,
        }
    }
}

/// Pixel geometry of the capsule used for hit-testing and rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapsuleLayout {
    pub width: i32,
    pub height: i32,
    pub divider_x: i32,
}

impl CapsuleLayout {
    pub fn for_dpi(dpi: u32) -> Self {
        let scale = dpi.max(96) as f32 / 96.0;
        Self {
            width: (CAPSULE_WIDTH_DIP as f32 * scale).round() as i32,
            height: (CAPSULE_HEIGHT_DIP as f32 * scale).round() as i32,
            divider_x: (CAPSULE_DIVIDER_X_DIP as f32 * scale).round() as i32,
        }
    }
}

/// Hit-test target inside the Selection Mini-Capsule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapsuleHitZone {
    Outside,
    Translate,
    SaveWord,
}

/// Reason why the Selection Mini-Capsule was dismissed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DismissReason {
    OutsideClick,
    Scroll,
    Typing,
    IdleTimeout,
    Explicit,
}

/// Visual state of the right-hand Save Word button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveButtonState {
    Idle,
    SavedUntil(u64),
}

impl SaveButtonState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Save Word",
            Self::SavedUntil(_) => "Saved",
        }
    }

    pub fn is_saved(self) -> bool {
        matches!(self, Self::SavedUntil(_))
    }
}

/// High-level action emitted from the Selection Mini-Capsule to the application coordinator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapsuleAction {
    Translate {
        anchor: ScreenRect,
        preview_text: Option<String>,
    },
    SaveWord {
        anchor: ScreenRect,
        preview_text: Option<String>,
    },
    Dismissed(DismissReason),
}

/// Scales a DIP measurement to physical pixels for a given monitor DPI.
pub fn scale_dip(dip: i32, dpi: u32) -> i32 {
    let scale = dpi.max(96) as f32 / 96.0;
    (dip as f32 * scale).round() as i32
}

/// Computes the deterministic screen coordinates of the Selection Mini-Capsule.
///
/// Places the capsule `gap_px` below `anchor` by default, horizontally centered on `anchor`,
/// and strictly clamps coordinates inside `work_area` (`MONITORINFO.rcWork`). If placing below
/// would overflow `work_area.bottom`, flips `gap_px` above `anchor.top`.
pub fn compute_capsule_placement(
    anchor: ScreenRect,
    work_area: ScreenRect,
    capsule_width: i32,
    capsule_height: i32,
    gap_px: i32,
) -> CapsulePlacement {
    let anchor_center_x = anchor.left + (anchor.width() / 2);
    let desired_x = anchor_center_x - (capsule_width / 2);
    let max_x = (work_area.right - capsule_width).max(work_area.left);
    let x = desired_x.clamp(work_area.left, max_x);

    let max_y = (work_area.bottom - capsule_height).max(work_area.top);
    let below_y = anchor.bottom.saturating_add(gap_px);
    let above_y = anchor
        .top
        .saturating_sub(gap_px)
        .saturating_sub(capsule_height);

    let (y, flipped_above) = if below_y.saturating_add(capsule_height) <= work_area.bottom {
        (below_y.clamp(work_area.top, max_y), false)
    } else if above_y >= work_area.top {
        (above_y.clamp(work_area.top, max_y), true)
    } else {
        // Anchor spans almost the entire vertical work area; dock cleanly near the bottom margin
        // inside rcWork so the primary selection top/cursor line stays unobstructed.
        let bottom_margin = gap_px.min(12);
        let fallback_y = work_area
            .bottom
            .saturating_sub(capsule_height)
            .saturating_sub(bottom_margin)
            .clamp(work_area.top, max_y);
        (fallback_y, false)
    };

    CapsulePlacement {
        x,
        y,
        width: capsule_width,
        height: capsule_height,
        flipped_above,
    }
}

/// Hit-tests local capsule pixel coordinates against the rounded 34px pill geometry.
pub fn hit_test_capsule(local_x: i32, local_y: i32, layout: CapsuleLayout) -> CapsuleHitZone {
    if local_x < 0 || local_y < 0 || local_x >= layout.width || local_y >= layout.height {
        return CapsuleHitZone::Outside;
    }

    let radius = layout.height as f32 / 2.0;
    let px = local_x as f32 + 0.5;
    let py = local_y as f32 + 0.5;
    let cy = radius;

    if px < radius {
        let dx = px - radius;
        let dy = py - cy;
        if dx * dx + dy * dy > radius * radius {
            return CapsuleHitZone::Outside;
        }
    } else if px > (layout.width as f32 - radius) {
        let cx = layout.width as f32 - radius;
        let dx = px - cx;
        let dy = py - cy;
        if dx * dx + dy * dy > radius * radius {
            return CapsuleHitZone::Outside;
        }
    }

    if local_x < layout.divider_x {
        CapsuleHitZone::Translate
    } else {
        CapsuleHitZone::SaveWord
    }
}

/// Result of advancing the capsule state machine on a timer tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapsuleTickOutcome {
    pub needs_repaint: bool,
    pub dismissed: Option<DismissReason>,
}

/// Pure UI state machine controlling visibility, hover, `"Saved"` 900ms feedback, and 6s idle timeout.
#[derive(Debug, Clone)]
pub struct CapsuleStateMachine {
    visible: bool,
    anchor: ScreenRect,
    preview_text: Option<String>,
    last_activity_ms: u64,
    save_state: SaveButtonState,
    hover: CapsuleHitZone,
}

impl Default for CapsuleStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl CapsuleStateMachine {
    pub fn new() -> Self {
        Self {
            visible: false,
            anchor: ScreenRect::from_point(0, 0),
            preview_text: None,
            last_activity_ms: 0,
            save_state: SaveButtonState::Idle,
            hover: CapsuleHitZone::Outside,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn save_state(&self) -> SaveButtonState {
        self.save_state
    }

    pub fn hover(&self) -> CapsuleHitZone {
        self.hover
    }

    pub fn show(&mut self, anchor: ScreenRect, preview_text: Option<String>, now_ms: u64) {
        self.visible = true;
        self.anchor = anchor;
        self.preview_text = preview_text;
        self.last_activity_ms = now_ms;
        self.save_state = SaveButtonState::Idle;
        self.hover = CapsuleHitZone::Outside;
    }

    pub fn set_hover(&mut self, zone: CapsuleHitZone, now_ms: u64) -> bool {
        if zone != CapsuleHitZone::Outside {
            self.last_activity_ms = now_ms;
        }
        if self.hover != zone {
            self.hover = zone;
            return true;
        }
        false
    }

    pub fn on_click(&mut self, zone: CapsuleHitZone, now_ms: u64) -> Option<CapsuleAction> {
        if !self.visible {
            return None;
        }
        match zone {
            CapsuleHitZone::Translate => {
                self.visible = false;
                self.hover = CapsuleHitZone::Outside;
                Some(CapsuleAction::Translate {
                    anchor: self.anchor,
                    preview_text: self.preview_text.clone(),
                })
            }
            CapsuleHitZone::SaveWord => {
                // Keep capsule visible, do not steal focus or open main pop-up; show "Saved" for 900ms.
                self.save_state =
                    SaveButtonState::SavedUntil(now_ms.saturating_add(SAVED_FEEDBACK_MS));
                self.last_activity_ms = now_ms;
                Some(CapsuleAction::SaveWord {
                    anchor: self.anchor,
                    preview_text: self.preview_text.clone(),
                })
            }
            CapsuleHitZone::Outside => self.dismiss(DismissReason::OutsideClick),
        }
    }

    pub fn dismiss(&mut self, reason: DismissReason) -> Option<CapsuleAction> {
        if !self.visible {
            return None;
        }
        self.visible = false;
        self.hover = CapsuleHitZone::Outside;
        self.save_state = SaveButtonState::Idle;
        Some(CapsuleAction::Dismissed(reason))
    }

    pub fn tick(&mut self, now_ms: u64) -> CapsuleTickOutcome {
        if !self.visible {
            return CapsuleTickOutcome {
                needs_repaint: false,
                dismissed: None,
            };
        }

        let mut needs_repaint = false;
        if let SaveButtonState::SavedUntil(deadline) = self.save_state {
            if now_ms >= deadline {
                self.save_state = SaveButtonState::Idle;
                needs_repaint = true;
            }
        }

        if now_ms.saturating_sub(self.last_activity_ms) >= IDLE_DISMISS_MS {
            self.visible = false;
            self.hover = CapsuleHitZone::Outside;
            self.save_state = SaveButtonState::Idle;
            return CapsuleTickOutcome {
                needs_repaint: false,
                dismissed: Some(DismissReason::IdleTimeout),
            };
        }

        CapsuleTickOutcome {
            needs_repaint,
            dismissed: None,
        }
    }
}

/// Signed distance to a rounded rectangle centered at `(cx, cy)` with half-extents `(hx, hy)` and corner radius `r`.
fn sdf_rounded_rect(
    px: f32,
    py: f32,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    radius: f32,
) -> f32 {
    let cx = (left + right) * 0.5;
    let cy = (top + bottom) * 0.5;
    let hx = ((right - left) * 0.5).max(0.0);
    let hy = ((bottom - top) * 0.5).max(0.0);
    let r = radius.min(hx).min(hy);
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let outside = (qx.max(0.0).hypot(qy.max(0.0))) - r;
    let inside = qx.max(qy).min(0.0);
    outside + inside
}

/// Distance from point `(px, py)` to line segment `(ax, ay)-(bx, by)`.
fn dist_point_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let denom = vx * vx + vy * vy;
    let t = if denom > 0.0 {
        ((wx * vx + wy * vy) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let proj_x = ax + t * vx;
    let proj_y = ay + t * vy;
    (px - proj_x).hypot(py - proj_y)
}

/// Standard Porter-Duff source-over composite in premultiplied BGRA byte order.
fn blend_premultiplied(dst: &mut [u8], sr: f32, sg: f32, sb: f32, sa: f32) {
    let a = sa.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv_a = 1.0 - a;
    let db = f32::from(dst[0]);
    let dg = f32::from(dst[1]);
    let dr = f32::from(dst[2]);
    let da = f32::from(dst[3]);

    dst[0] = (sb * a + db * inv_a).clamp(0.0, 255.0).round() as u8;
    dst[1] = (sg * a + dg * inv_a).clamp(0.0, 255.0).round() as u8;
    dst[2] = (sr * a + dr * inv_a).clamp(0.0, 255.0).round() as u8;
    dst[3] = (255.0 * a + da * inv_a).clamp(0.0, 255.0).round() as u8;
}

/// Point-in-polygon test for the 5-vertex bookmark icon when filled (`Saved` state).
fn point_in_bookmark(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    if px < x || px > x + w || py < y || py > y + h {
        return false;
    }
    let notch_y = y + h * 0.72;
    if py <= notch_y {
        return true;
    }
    // Below the notch apex, point is inside only on the left or right tail triangle.
    let mid_x = x + w * 0.5;
    let frac = (py - notch_y) / (h - h * 0.72).max(0.001);
    let half_cut = (w * 0.5) * frac;
    (px - mid_x).abs() >= half_cut
}

/// Rasterizes the vector chrome of the 34px Raycast Monochrome Smoked Glass capsule into a
/// premultiplied BGRA pixel buffer (`width * height * 4` bytes). Pure Rust and headlessly testable.
pub fn rasterize_capsule_chrome(
    pixels: &mut [u8],
    layout: CapsuleLayout,
    dpi: u32,
    hover: CapsuleHitZone,
    save_state: SaveButtonState,
) {
    let w = layout.width;
    let h = layout.height;
    let expected_len = (w.max(0) as usize) * (h.max(0) as usize) * 4;
    if pixels.len() < expected_len || w <= 0 || h <= 0 {
        return;
    }
    pixels[..expected_len].fill(0);

    let scale = dpi.max(96) as f32 / 96.0;
    let wf = w as f32;
    let hf = h as f32;
    let divider_x = layout.divider_x as f32;
    let pill_r = (hf - 1.0) * 0.5;

    // Folded Monolith G mark polyline segments normalized inside (11..25, 10..24) DIPs.
    let gx = 11.0 * scale;
    let gy = 10.0 * scale;
    let gs = 14.0 * scale;
    let g_pts = [
        (gx + 0.84 * gs, gy + 0.24 * gs),
        (gx + 0.32 * gs, gy + 0.14 * gs),
        (gx + 0.16 * gs, gy + 0.32 * gs),
        (gx + 0.16 * gs, gy + 0.68 * gs),
        (gx + 0.32 * gs, gy + 0.86 * gs),
        (gx + 0.76 * gs, gy + 0.86 * gs),
        (gx + 0.86 * gs, gy + 0.72 * gs),
        (gx + 0.86 * gs, gy + 0.52 * gs),
        (gx + 0.52 * gs, gy + 0.52 * gs),
    ];
    let g_half_stroke = 0.9 * scale;

    // Bookmark icon geometry inside the right zone.
    let bx = divider_x + 11.0 * scale;
    let by = 10.5 * scale;
    let bw = 9.0 * scale;
    let bh = 13.0 * scale;
    let bm_pts = [
        (bx, by),
        (bx + bw, by),
        (bx + bw, by + bh),
        (bx + bw * 0.5, by + bh * 0.72),
        (bx, by + bh),
    ];
    let bm_half_stroke = 0.7 * scale;

    // Keycap pill bounds for "Alt+Q".
    let kc_left = 96.0 * scale;
    let kc_top = 8.0 * scale;
    let kc_right = 138.0 * scale;
    let kc_bottom = hf - 8.0 * scale;
    let kc_r = 5.0 * scale;

    for y in 0..h {
        let py = y as f32 + 0.5;
        // Smoked Glass vertical linear gradient: #252525 (37) -> #141414 (20), pure neutral R == G == B.
        let t = (py / hf).clamp(0.0, 1.0);
        let bg_luma = 37.0 + (20.0 - 37.0) * t;

        for x in 0..w {
            let px = x as f32 + 0.5;
            let idx = ((y * w + x) * 4) as usize;
            let px_slice = &mut pixels[idx..idx + 4];

            // 1. Pill shell background + 1px anti-aliased hairline border.
            let d_pill = sdf_rounded_rect(px, py, 0.5, 0.5, wf - 0.5, hf - 0.5, pill_r);
            let fill_cov = (0.5 - d_pill).clamp(0.0, 1.0);
            if fill_cov > 0.0 {
                blend_premultiplied(px_slice, bg_luma, bg_luma, bg_luma, 0.96 * fill_cov);
            }

            // 2. Subtle hover highlight inside the active zone.
            match hover {
                CapsuleHitZone::Translate => {
                    let d_hover = sdf_rounded_rect(
                        px,
                        py,
                        3.0 * scale,
                        3.0 * scale,
                        divider_x - 3.0 * scale,
                        hf - 3.0 * scale,
                        (hf - 6.0 * scale) * 0.5,
                    );
                    let cov = (0.5 - d_hover).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        blend_premultiplied(px_slice, 255.0, 255.0, 255.0, 0.08 * cov);
                    }
                }
                CapsuleHitZone::SaveWord => {
                    let d_hover = sdf_rounded_rect(
                        px,
                        py,
                        divider_x + 3.0 * scale,
                        3.0 * scale,
                        wf - 3.0 * scale,
                        hf - 3.0 * scale,
                        (hf - 6.0 * scale) * 0.5,
                    );
                    let cov = (0.5 - d_hover).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        blend_premultiplied(px_slice, 255.0, 255.0, 255.0, 0.08 * cov);
                    }
                }
                CapsuleHitZone::Outside => {}
            }

            // Outer hairline border (`#FFFFFF` at 14% alpha).
            let border_cov = (1.0 - d_pill.abs()).clamp(0.0, 1.0);
            if border_cov > 0.0 {
                blend_premultiplied(px_slice, 255.0, 255.0, 255.0, 0.14 * border_cov);
            }

            if fill_cov <= 0.0 {
                continue;
            }

            // 3. 1px vertical divider (`#FFFFFF` at 12% alpha).
            if py >= 7.0 * scale && py <= hf - 7.0 * scale {
                let dx_div = (px - (divider_x + 0.5)).abs();
                if dx_div < 1.0 {
                    blend_premultiplied(px_slice, 255.0, 255.0, 255.0, 0.12 * (1.0 - dx_div));
                }
            }

            // 4. Keycap pill for "Alt+Q" (`#2E2E2E` fill + hairline border).
            let d_kc = sdf_rounded_rect(px, py, kc_left, kc_top, kc_right, kc_bottom, kc_r);
            let kc_fill = (0.5 - d_kc).clamp(0.0, 1.0);
            if kc_fill > 0.0 {
                blend_premultiplied(px_slice, 46.0, 46.0, 46.0, 0.95 * kc_fill);
            }
            let kc_border = (0.8 - d_kc.abs()).clamp(0.0, 1.0);
            if kc_border > 0.0 {
                blend_premultiplied(px_slice, 255.0, 255.0, 255.0, 0.11 * kc_border);
            }

            // 5. Folded Monolith G mark (anti-aliased round-cap strokes in `#F5F5F5`).
            if px >= gx - 2.0 * scale
                && px <= gx + gs + 2.0 * scale
                && py >= gy - 2.0 * scale
                && py <= gy + gs + 2.0 * scale
            {
                let mut min_d = f32::MAX;
                for seg in g_pts.windows(2) {
                    let d = dist_point_segment(px, py, seg[0].0, seg[0].1, seg[1].0, seg[1].1);
                    if d < min_d {
                        min_d = d;
                    }
                }
                let cov = (g_half_stroke + 0.5 - min_d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    blend_premultiplied(px_slice, 245.0, 245.0, 245.0, 0.96 * cov);
                }
            }

            // 6. Bookmark icon (outline when Idle, filled when Saved).
            if px >= bx - 2.0 * scale
                && px <= bx + bw + 2.0 * scale
                && py >= by - 2.0 * scale
                && py <= by + bh + 2.0 * scale
            {
                let mut min_d = f32::MAX;
                for i in 0..bm_pts.len() {
                    let a = bm_pts[i];
                    let b = bm_pts[(i + 1) % bm_pts.len()];
                    let d = dist_point_segment(px, py, a.0, a.1, b.0, b.1);
                    if d < min_d {
                        min_d = d;
                    }
                }
                let stroke_cov = (bm_half_stroke + 0.5 - min_d).clamp(0.0, 1.0);
                let cov = if save_state.is_saved() && point_in_bookmark(px, py, bx, by, bw, bh) {
                    1.0
                } else {
                    stroke_cov
                };
                if cov > 0.0 {
                    blend_premultiplied(px_slice, 245.0, 245.0, 245.0, 0.96 * cov);
                }
            }
        }
    }
}

/// RAII wrapper for a Win32 `HWND` owned by the Selection Mini-Capsule thread.
struct OwnedHwnd(HWND);

impl OwnedHwnd {
    fn raw(&self) -> HWND {
        self.0
    }
}

impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: HWND was created by CreateWindowExW on this thread.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
}

/// RAII wrapper for a memory `HDC` created via `CreateCompatibleDC`.
struct OwnedMemDc(HDC);

impl OwnedMemDc {
    fn create() -> Result<Self, GlissError> {
        // SAFETY: Passing None creates a memory DC compatible with the primary screen.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() || dc.0.is_null() {
            return Err(GlissError::new(
                ErrorCode::Platform,
                "CreateCompatibleDC failed for Selection Mini-Capsule.",
            ));
        }
        Ok(Self(dc))
    }

    fn raw(&self) -> HDC {
        self.0
    }
}

impl Drop for OwnedMemDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Memory DC was created via CreateCompatibleDC.
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

/// RAII wrapper for a 32-bit top-down DIB section (`HBITMAP`) + direct pixel buffer pointer.
struct OwnedDib {
    bitmap: HBITMAP,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl OwnedDib {
    fn create(hdc: HDC, width: i32, height: i32) -> Result<Self, GlissError> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // Top-down DIB so y=0 is the top scanline.
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [Default::default(); 1],
        };
        let mut bits: *mut c_void = null_mut();
        // SAFETY: `bmi` is properly initialized and `bits` receives the allocated DIB buffer.
        let bitmap = unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(|err| {
                GlissError::new(
                    ErrorCode::Platform,
                    format!("CreateDIBSection failed for Selection Mini-Capsule: {err}"),
                )
            })?;
        if bits.is_null() {
            // SAFETY: Free bitmap if Windows failed to return a valid pixel pointer.
            let _ = unsafe { DeleteObject(bitmap) };
            return Err(GlissError::new(
                ErrorCode::Platform,
                "CreateDIBSection returned a null pixel pointer.",
            ));
        }
        Ok(Self {
            bitmap,
            bits: bits.cast::<u8>(),
            width,
            height,
        })
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        // SAFETY: `bits` is valid for `width * height * 4` BGRA bytes while `bitmap` lives.
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }
}

impl Drop for OwnedDib {
    fn drop(&mut self) {
        if !self.bitmap.is_invalid() && !self.bitmap.0.is_null() {
            // SAFETY: Bitmap was created via CreateDIBSection and deselected before drop.
            let _ = unsafe { DeleteObject(self.bitmap) };
        }
    }
}

/// RAII guard restoring the previous GDI object selected into an `HDC`.
struct SelectedGdiObject {
    hdc: HDC,
    prev: HGDIOBJ,
}

impl SelectedGdiObject {
    fn select(hdc: HDC, obj: HGDIOBJ) -> Self {
        // SAFETY: Selecting a valid GDI object into a memory DC.
        let prev = unsafe { SelectObject(hdc, obj) };
        Self { hdc, prev }
    }
}

impl Drop for SelectedGdiObject {
    fn drop(&mut self) {
        if !self.prev.is_invalid() && !self.prev.0.is_null() {
            // SAFETY: Restoring original GDI object so the owned object can be safely deleted.
            let _ = unsafe { SelectObject(self.hdc, self.prev) };
        }
    }
}

/// RAII wrapper for a GDI `HFONT`.
struct OwnedFont(HFONT);

impl OwnedFont {
    fn create(height_px: i32, weight: i32) -> Result<Self, GlissError> {
        // SAFETY: Creating a standard Segoe UI GDI font for anti-aliased alpha-mask text rendering.
        let font = unsafe {
            CreateFontW(
                -height_px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                OUT_TT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32,
                ANTIALIASED_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
                w!("Segoe UI"),
            )
        };
        if font.is_invalid() || font.0.is_null() {
            return Err(GlissError::new(
                ErrorCode::Platform,
                "CreateFontW failed for Selection Mini-Capsule.",
            ));
        }
        Ok(Self(font))
    }

    fn as_gdi(&self) -> HGDIOBJ {
        HGDIOBJ(self.0 .0)
    }
}

impl Drop for OwnedFont {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Font was created by CreateFontW and is no longer selected into any DC.
            let _ = unsafe { DeleteObject(self.0) };
        }
    }
}

/// Renders anti-aliased text onto a scratch black DIB and alpha-blends it with premultiplied BGRA
/// into `dst_bgra`, avoiding GDI's alpha-zeroing artifact on `UpdateLayeredWindow` surfaces.
#[allow(
    clippy::too_many_arguments,
    reason = "internal Win32 GDI text rasterization helper taking distinct target buffer and font geometry arguments"
)]
fn draw_premultiplied_text(
    dst_bgra: &mut [u8],
    dst_w: i32,
    dst_h: i32,
    text: &str,
    rect: RECT,
    font: &OwnedFont,
    color_rgb: (u8, u8, u8),
    centered: bool,
) -> Result<(), GlissError> {
    let box_w = (rect.right - rect.left).max(1);
    let box_h = (rect.bottom - rect.top).max(1);

    let scratch_dc = OwnedMemDc::create()?;
    let mut scratch_dib = OwnedDib::create(scratch_dc.raw(), box_w, box_h)?;
    scratch_dib.pixels_mut().fill(0);

    let _sel_bmp = SelectedGdiObject::select(scratch_dc.raw(), HGDIOBJ(scratch_dib.bitmap.0));
    let _sel_font = SelectedGdiObject::select(scratch_dc.raw(), font.as_gdi());

    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut local_rect = RECT {
        left: 0,
        top: 0,
        right: box_w,
        bottom: box_h,
    };
    let flags = if centered {
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP
    } else {
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP
    };

    // SAFETY: Scratch DC has our owned DIB and font selected; white on black produces a coverage mask.
    unsafe {
        SetBkMode(scratch_dc.raw(), TRANSPARENT);
        SetTextColor(scratch_dc.raw(), COLORREF(0x00FF_FFFF));
        let _ = DrawTextW(scratch_dc.raw(), &mut wide, &mut local_rect, flags);
    }

    let mask = scratch_dib.pixels_mut();
    let (cr, cg, cb) = (
        f32::from(color_rgb.0),
        f32::from(color_rgb.1),
        f32::from(color_rgb.2),
    );

    for ly in 0..box_h {
        let dy = rect.top + ly;
        if dy < 0 || dy >= dst_h {
            continue;
        }
        for lx in 0..box_w {
            let dx = rect.left + lx;
            if dx < 0 || dx >= dst_w {
                continue;
            }
            let src_idx = ((ly * box_w + lx) * 4) as usize;
            let cov = mask[src_idx];
            if cov == 0 {
                continue;
            }
            let dst_idx = ((dy * dst_w + dx) * 4) as usize;
            blend_premultiplied(
                &mut dst_bgra[dst_idx..dst_idx + 4],
                cr,
                cg,
                cb,
                f32::from(cov) / 255.0,
            );
        }
    }

    Ok(())
}

/// Renders the complete 34px Raycast Monochrome Smoked Glass Selection Mini-Capsule into `hwnd`.
fn render_capsule_layered(
    hwnd: HWND,
    placement: CapsulePlacement,
    layout: CapsuleLayout,
    dpi: u32,
    hover: CapsuleHitZone,
    save_state: SaveButtonState,
) -> Result<(), GlissError> {
    let mem_dc = OwnedMemDc::create()?;
    let mut dib = OwnedDib::create(mem_dc.raw(), layout.width, layout.height)?;
    let _sel_bmp = SelectedGdiObject::select(mem_dc.raw(), HGDIOBJ(dib.bitmap.0));

    let scale = dpi.max(96) as f32 / 96.0;
    let pixels = dib.pixels_mut();
    rasterize_capsule_chrome(pixels, layout, dpi, hover, save_state);

    let label_font = OwnedFont::create((13.0 * scale).round() as i32, FW_SEMIBOLD.0 as i32)?;
    let keycap_font = OwnedFont::create((10.5 * scale).round() as i32, FW_MEDIUM.0 as i32)?;

    draw_premultiplied_text(
        pixels,
        layout.width,
        layout.height,
        "Translate",
        RECT {
            left: (31.0 * scale).round() as i32,
            top: 0,
            right: (94.0 * scale).round() as i32,
            bottom: layout.height,
        },
        &label_font,
        (0xF5, 0xF5, 0xF5),
        false,
    )?;

    draw_premultiplied_text(
        pixels,
        layout.width,
        layout.height,
        "Alt+Q",
        RECT {
            left: (96.0 * scale).round() as i32,
            top: 0,
            right: (138.0 * scale).round() as i32,
            bottom: layout.height,
        },
        &keycap_font,
        (0x9E, 0x9E, 0x9E),
        true,
    )?;

    draw_premultiplied_text(
        pixels,
        layout.width,
        layout.height,
        save_state.label(),
        RECT {
            left: layout.divider_x + (26.0 * scale).round() as i32,
            top: 0,
            right: layout.width - (12.0 * scale).round() as i32,
            bottom: layout.height,
        },
        &label_font,
        (0xF5, 0xF5, 0xF5),
        false,
    )?;

    let dst_pt = POINT {
        x: placement.x,
        y: placement.y,
    };
    let size = SIZE {
        cx: layout.width,
        cy: layout.height,
    };
    let src_pt = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };

    // SAFETY: Updating layered window with premultiplied 32-bit DIB without stealing focus.
    unsafe {
        UpdateLayeredWindow(
            hwnd,
            None,
            Some(&dst_pt),
            Some(&size),
            mem_dc.raw(),
            Some(&src_pt),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
    .map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("UpdateLayeredWindow failed for Selection Mini-Capsule: {err}"),
        )
    })?;

    Ok(())
}

/// Queries monitor work area (`MONITORINFO.rcWork`) and effective DPI for a screen point.
fn query_monitor_work_area_and_dpi(pt: POINT) -> (ScreenRect, u32) {
    // SAFETY: `MONITOR_DEFAULTTONEAREST` always returns a valid HMONITOR.
    let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let work_area = if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        ScreenRect {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        }
    } else {
        ScreenRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    };

    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    // SAFETY: Querying per-monitor effective DPI with safe fallback to 96.
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_err() {
        dpi_x = 96;
    }
    (work_area, dpi_x.max(96))
}

fn is_vk_down(vk: u16) -> bool {
    // SAFETY: Read-only query of asynchronous key state (no keyboard hook).
    (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0
}

fn any_typing_key_down() -> bool {
    let nav_keys = [
        VK_ESCAPE.0,
        VK_RETURN.0,
        VK_BACK.0,
        VK_DELETE.0,
        VK_TAB.0,
        VK_SPACE.0,
    ];
    if nav_keys.into_iter().any(is_vk_down) {
        return true;
    }
    // Alphanumeric keys '0'..'9' (0x30..=0x39) and 'A'..'Z' (0x41..=0x5A).
    (0x30u16..=0x39u16).any(is_vk_down) || (0x41u16..=0x5Au16).any(is_vk_down)
}

/// Commands sent from coordinator threads to the dedicated Selection Mini-Capsule UI thread.
enum CapsuleCommand {
    Show {
        anchor: ScreenRect,
        preview_text: Option<String>,
    },
    Dismiss(DismissReason),
    Shutdown,
}

/// Internal state stored on the capsule window via `GWLP_USERDATA`.
struct CapsuleWindowState {
    hwnd: HWND,
    started: Instant,
    machine: CapsuleStateMachine,
    placement: CapsulePlacement,
    layout: CapsuleLayout,
    dpi: u32,
    action_tx: Sender<CapsuleAction>,
    cmd_rx: mpsc::Receiver<CapsuleCommand>,
    prev_mouse_down: bool,
    prev_typing_down: bool,
    suppress_next_lbuttonup: bool,
}

impl CapsuleWindowState {
    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn repaint(&self) {
        if !self.machine.is_visible() {
            return;
        }
        let _ = render_capsule_layered(
            self.hwnd,
            self.placement,
            self.layout,
            self.dpi,
            self.machine.hover(),
            self.machine.save_state(),
        );
    }

    fn hide_window(&self) {
        // SAFETY: Stopping active poll timer and hiding layered window.
        unsafe {
            let _ = KillTimer(self.hwnd, CAPSULE_TIMER_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn handle_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                CapsuleCommand::Show {
                    anchor,
                    preview_text,
                } => {
                    let probe_pt = POINT {
                        x: anchor.left + (anchor.width() / 2),
                        y: anchor.bottom,
                    };
                    let (work_area, dpi) = query_monitor_work_area_and_dpi(probe_pt);
                    let layout = CapsuleLayout::for_dpi(dpi);
                    let gap_px = scale_dip(CAPSULE_ANCHOR_GAP_DIP, dpi);
                    let placement = compute_capsule_placement(
                        anchor,
                        work_area,
                        layout.width,
                        layout.height,
                        gap_px,
                    );

                    self.dpi = dpi;
                    self.layout = layout;
                    self.placement = placement;
                    self.prev_mouse_down = is_vk_down(VK_LBUTTON.0) || is_vk_down(VK_RBUTTON.0);
                    self.prev_typing_down = any_typing_key_down();
                    self.suppress_next_lbuttonup = false;
                    self.machine.show(anchor, preview_text, self.now_ms());
                    self.repaint();

                    // SAFETY: Show without activating so foreground selection keeps focus.
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                        let _ = SetTimer(self.hwnd, CAPSULE_TIMER_ID, ACTIVE_POLL_TIMER_MS, None);
                    }
                }
                CapsuleCommand::Dismiss(reason) => {
                    if let Some(action) = self.machine.dismiss(reason) {
                        self.hide_window();
                        let _ = self.action_tx.send(action);
                    }
                }
                CapsuleCommand::Shutdown => {
                    self.hide_window();
                    // SAFETY: Posting WM_CLOSE triggers clean DestroyWindow + PostQuitMessage.
                    let _ = unsafe { PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
        }
    }

    fn handle_timer(&mut self) {
        if !self.machine.is_visible() {
            return;
        }
        let now_ms = self.now_ms();

        // 1. Check outside click via mouse-button press edge (zero WH_MOUSE_LL).
        let mouse_down = is_vk_down(VK_LBUTTON.0) || is_vk_down(VK_RBUTTON.0);
        let mut cursor = POINT::default();
        // SAFETY: Read-only cursor coordinate query.
        let has_cursor = unsafe { GetCursorPos(&mut cursor) }.is_ok();
        if mouse_down && !self.prev_mouse_down && has_cursor {
            let rect = self.placement.rect();
            if !rect.contains(cursor.x, cursor.y) {
                if let Some(action) = self.machine.dismiss(DismissReason::OutsideClick) {
                    self.hide_window();
                    let _ = self.action_tx.send(action);
                    self.prev_mouse_down = mouse_down;
                    return;
                }
            }
        }
        self.prev_mouse_down = mouse_down;

        // 2. Check typing dismissal on key-down edge (zero WH_KEYBOARD_LL).
        let typing_down = any_typing_key_down();
        if typing_down && !self.prev_typing_down {
            if let Some(action) = self.machine.dismiss(DismissReason::Typing) {
                self.hide_window();
                let _ = self.action_tx.send(action);
                self.prev_typing_down = typing_down;
                return;
            }
        }
        self.prev_typing_down = typing_down;

        // 3. Refresh hover zone while cursor moves in/out of the capsule.
        let mut needs_repaint = false;
        if has_cursor {
            let local_x = cursor.x - self.placement.x;
            let local_y = cursor.y - self.placement.y;
            let zone = hit_test_capsule(local_x, local_y, self.layout);
            if self.machine.set_hover(zone, now_ms) {
                needs_repaint = true;
            }
        }

        // 4. Advance 900ms Saved label timer and 6s idle timeout.
        let tick = self.machine.tick(now_ms);
        if let Some(reason) = tick.dismissed {
            self.hide_window();
            let _ = self.action_tx.send(CapsuleAction::Dismissed(reason));
            return;
        }
        if needs_repaint || tick.needs_repaint {
            self.repaint();
        }
    }

    fn handle_click(&mut self, local_x: i32, local_y: i32) -> bool {
        let zone = hit_test_capsule(local_x, local_y, self.layout);
        if let Some(action) = self.machine.on_click(zone, self.now_ms()) {
            match action {
                CapsuleAction::SaveWord { .. } => {
                    // Stay visible with "Saved" label for 900ms; do not open main pop-up.
                    self.repaint();
                }
                CapsuleAction::Translate { .. } | CapsuleAction::Dismissed(_) => {
                    self.hide_window();
                }
            }
            let _ = self.action_tx.send(action);
            return true;
        }
        false
    }
}

fn unpack_lparam_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn capsule_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading state pointer attached via SetWindowLongPtrW on the capsule thread.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut CapsuleWindowState;

    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_SETCURSOR => {
            if !ptr.is_null() {
                // SAFETY: Valid pointer owned by capsule thread until WM_DESTROY.
                let state = unsafe { &*ptr };
                let cursor_id = if state.machine.hover() == CapsuleHitZone::Outside {
                    IDC_ARROW
                } else {
                    IDC_HAND
                };
                // SAFETY: Setting standard system cursor.
                if let Ok(cur) = unsafe { LoadCursorW(None, cursor_id) } {
                    unsafe {
                        let _ = SetCursor(cur);
                    }
                }
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                // SAFETY: Valid pointer owned by capsule thread.
                let state = unsafe { &mut *ptr };
                let (x, y) = unpack_lparam_point(lparam);
                let zone = hit_test_capsule(x, y, state.layout);
                if state.machine.set_hover(zone, state.now_ms()) {
                    state.repaint();
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                // SAFETY: Valid pointer owned by capsule thread.
                let state = unsafe { &mut *ptr };
                let (x, y) = unpack_lparam_point(lparam);
                if state.handle_click(x, y) {
                    state.suppress_next_lbuttonup = true;
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                // SAFETY: Valid pointer owned by capsule thread.
                let state = unsafe { &mut *ptr };
                if state.suppress_next_lbuttonup {
                    state.suppress_next_lbuttonup = false;
                } else {
                    let (x, y) = unpack_lparam_point(lparam);
                    let _ = state.handle_click(x, y);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if !ptr.is_null() && wparam.0 == CAPSULE_TIMER_ID {
                // SAFETY: Valid pointer owned by capsule thread.
                let state = unsafe { &mut *ptr };
                state.handle_timer();
            }
            LRESULT(0)
        }
        WM_CAPSULE_COMMAND => {
            if !ptr.is_null() {
                // SAFETY: Valid pointer owned by capsule thread.
                let state = unsafe { &mut *ptr };
                state.handle_commands();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: Destroying the owned capsule HWND triggers WM_DESTROY.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: Ending the capsule UI thread message loop cleanly.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Thread-safe handle controlling the native Win32 Selection Mini-Capsule window.
///
/// Dropping this handle closes the layered window cleanly and joins its UI thread.
pub struct MiniCapsuleHandle {
    hwnd_raw: isize,
    cmd_tx: Sender<CapsuleCommand>,
    join_handle: Option<JoinHandle<()>>,
}

impl MiniCapsuleHandle {
    /// Spawns the Selection Mini-Capsule layered window on its own dedicated UI thread.
    pub fn spawn(action_tx: Sender<CapsuleAction>) -> Result<Self, GlissError> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<CapsuleCommand>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<isize, GlissError>>();

        let join_handle = thread::Builder::new()
            .name("gliss-mini-capsule".to_owned())
            .spawn(move || {
                let class_name = w!("GlissSelectionMiniCapsuleClass");
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(capsule_wnd_proc),
                    hInstance: HINSTANCE(null_mut()),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                // SAFETY: Registering the window class (returns 0 if already registered in this process).
                let _ = unsafe { RegisterClassExW(&wc) };

                let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                // SAFETY: Creating hidden non-activating topmost layered window.
                let hwnd = match unsafe {
                    CreateWindowExW(
                        ex_style,
                        class_name,
                        w!("Gliss Selection Capsule"),
                        WS_POPUP,
                        0,
                        0,
                        CAPSULE_WIDTH_DIP,
                        CAPSULE_HEIGHT_DIP,
                        None,
                        None,
                        None,
                        Some(null()),
                    )
                } {
                    Ok(h) => h,
                    Err(err) => {
                        let _ = ready_tx.send(Err(GlissError::new(
                            ErrorCode::Platform,
                            format!("CreateWindowExW failed for Selection Mini-Capsule: {err}"),
                        )));
                        return;
                    }
                };
                let owned_hwnd = OwnedHwnd(hwnd);

                let mut state = Box::new(CapsuleWindowState {
                    hwnd: owned_hwnd.raw(),
                    started: Instant::now(),
                    machine: CapsuleStateMachine::new(),
                    placement: CapsulePlacement {
                        x: 0,
                        y: 0,
                        width: CAPSULE_WIDTH_DIP,
                        height: CAPSULE_HEIGHT_DIP,
                        flipped_above: false,
                    },
                    layout: CapsuleLayout::for_dpi(96),
                    dpi: 96,
                    action_tx,
                    cmd_rx,
                    prev_mouse_down: false,
                    prev_typing_down: false,
                    suppress_next_lbuttonup: false,
                });

                // SAFETY: `state` lives on this stack frame until after the message loop exits.
                unsafe {
                    SetWindowLongPtrW(
                        owned_hwnd.raw(),
                        GWLP_USERDATA,
                        (&mut *state as *mut CapsuleWindowState) as isize,
                    );
                }

                let _ = ready_tx.send(Ok(owned_hwnd.raw().0 as isize));

                let mut msg = MSG::default();
                // SAFETY: Standard Win32 UI message loop for the layered capsule window.
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Clear GWLP_USERDATA before dropping `state` and `owned_hwnd`.
                // SAFETY: Clearing user-data pointer before memory release.
                unsafe {
                    SetWindowLongPtrW(owned_hwnd.raw(), GWLP_USERDATA, 0);
                }
                drop(state);
                drop(owned_hwnd);
            })
            .map_err(|err| {
                GlissError::new(
                    ErrorCode::Platform,
                    format!("Failed to spawn Selection Mini-Capsule thread: {err}"),
                )
            })?;

        let hwnd_raw = ready_rx.recv().map_err(|_| {
            GlissError::new(
                ErrorCode::Platform,
                "Selection Mini-Capsule thread exited before window creation.",
            )
        })??;

        Ok(Self {
            hwnd_raw,
            cmd_tx,
            join_handle: Some(join_handle),
        })
    }

    fn notify_thread(&self) {
        if self.hwnd_raw != 0 {
            let hwnd = HWND(self.hwnd_raw as *mut c_void);
            // SAFETY: Posting custom wake-up message to the capsule window thread.
            let _ = unsafe { PostMessageW(hwnd, WM_CAPSULE_COMMAND, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Shows the Selection Mini-Capsule anchored 6px below `anchor` (flipping above if clipped).
    pub fn show(&self, anchor: ScreenRect, preview_text: Option<String>) {
        if self
            .cmd_tx
            .send(CapsuleCommand::Show {
                anchor,
                preview_text,
            })
            .is_ok()
        {
            self.notify_thread();
        }
    }

    /// Dismisses the Selection Mini-Capsule if currently visible.
    pub fn dismiss(&self, reason: DismissReason) {
        if self.cmd_tx.send(CapsuleCommand::Dismiss(reason)).is_ok() {
            self.notify_thread();
        }
    }

    /// Explicitly shuts down the capsule window and joins its thread.
    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(CapsuleCommand::Shutdown);
        self.notify_thread();
        self.hwnd_raw = 0;
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MiniCapsuleHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard_work_area() -> ScreenRect {
        ScreenRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }

    #[test]
    fn placement_positions_6px_below_anchor_and_centers_horizontally() {
        let work = standard_work_area();
        let anchor = ScreenRect {
            left: 500,
            top: 300,
            right: 600,
            bottom: 320,
        };
        let p = compute_capsule_placement(
            anchor,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        assert!(!p.flipped_above);
        assert_eq!(p.x, 550 - CAPSULE_WIDTH_DIP / 2);
        assert_eq!(p.y, 320 + CAPSULE_ANCHOR_GAP_DIP);
        assert!(p.x >= work.left && p.x + p.width <= work.right);
        assert!(p.y >= work.top && p.y + p.height <= work.bottom);
    }

    #[test]
    fn capsule_rect_never_vertically_overlaps_anchor_below_or_flipped_above() {
        let work = standard_work_area();

        // Standard mid-screen selection: capsule sits strictly below with >= 10 DIP separation.
        let mid_anchor = ScreenRect {
            left: 420,
            top: 300,
            right: 580,
            bottom: 322,
        };
        let below = compute_capsule_placement(
            mid_anchor,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        let below_rect = below.rect();
        assert!(!below.flipped_above);
        assert!(below_rect.top >= mid_anchor.bottom + CAPSULE_ANCHOR_GAP_DIP);
        assert!(below_rect.top >= mid_anchor.bottom);

        // Near-taskbar selection: capsule flips strictly above with >= 10 DIP separation.
        let low_anchor = ScreenRect {
            left: 420,
            top: 995,
            right: 580,
            bottom: 1018,
        };
        let above = compute_capsule_placement(
            low_anchor,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        let above_rect = above.rect();
        assert!(above.flipped_above);
        assert!(above_rect.bottom <= low_anchor.top - CAPSULE_ANCHOR_GAP_DIP);
        assert!(above_rect.bottom <= low_anchor.top);
    }

    #[test]
    fn placement_flips_6px_above_when_near_bottom_edge_or_taskbar() {
        let work = standard_work_area();
        let anchor = ScreenRect {
            left: 800,
            top: 1000,
            right: 880,
            bottom: 1020,
        };
        let p = compute_capsule_placement(
            anchor,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        assert!(p.flipped_above);
        assert_eq!(p.y, 1000 - CAPSULE_ANCHOR_GAP_DIP - CAPSULE_HEIGHT_DIP);
        assert!(p.y + p.height <= work.bottom);
    }

    #[test]
    fn placement_clamps_left_and_right_edges_strictly_inside_rc_work() {
        let work = ScreenRect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };
        let left_edge = ScreenRect::from_point(1924, 400);
        let p_left = compute_capsule_placement(
            left_edge,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        assert_eq!(p_left.x, 1920);

        let right_edge = ScreenRect::from_point(3838, 400);
        let p_right = compute_capsule_placement(
            right_edge,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        assert_eq!(p_right.x + p_right.width, 3840);
    }

    #[test]
    fn capsule_layout_276_dip_gives_save_word_generous_non_clipping_width() {
        assert_eq!(CAPSULE_WIDTH_DIP, 276);
        assert_eq!(CAPSULE_DIVIDER_X_DIP, 152);
        assert_eq!(CAPSULE_ANCHOR_GAP_DIP, 22);

        let layout = CapsuleLayout::for_dpi(96);
        assert_eq!(layout.width, 276);
        assert_eq!(layout.divider_x, 152);
        let text_left = layout.divider_x + 26;
        let text_right = layout.width - 12;
        assert!(
            text_right - text_left >= 84,
            "Save Word label rect must be >= 84 DIP wide to prevent clipping"
        );
    }

    #[test]
    fn placement_handles_full_height_anchor_cleanly_inside_work_area() {
        let work = standard_work_area();
        let full_anchor = ScreenRect {
            left: 300,
            top: 10,
            right: 700,
            bottom: 1030,
        };
        let p = compute_capsule_placement(
            full_anchor,
            work,
            CAPSULE_WIDTH_DIP,
            CAPSULE_HEIGHT_DIP,
            CAPSULE_ANCHOR_GAP_DIP,
        );
        assert!(!p.flipped_above);
        assert!(p.y >= work.top);
        assert!(p.y + p.height <= work.bottom);
        assert!(p.y >= work.bottom - CAPSULE_HEIGHT_DIP - 12);
    }

    #[test]
    fn hit_test_respects_pill_corners_and_center_divider() {
        let layout = CapsuleLayout::for_dpi(96);
        // Transparent outer top-left corner of the 34px semicircle must be Outside.
        assert_eq!(hit_test_capsule(0, 0, layout), CapsuleHitZone::Outside);
        assert_eq!(
            hit_test_capsule(layout.width - 1, 0, layout),
            CapsuleHitZone::Outside
        );
        // Left zone -> Translate; right zone -> SaveWord.
        assert_eq!(
            hit_test_capsule(40, layout.height / 2, layout),
            CapsuleHitZone::Translate
        );
        assert_eq!(
            hit_test_capsule(layout.divider_x - 1, layout.height / 2, layout),
            CapsuleHitZone::Translate
        );
        assert_eq!(
            hit_test_capsule(layout.divider_x, layout.height / 2, layout),
            CapsuleHitZone::SaveWord
        );
        assert_eq!(
            hit_test_capsule(layout.width - 20, layout.height / 2, layout),
            CapsuleHitZone::SaveWord
        );
    }

    #[test]
    fn save_word_click_shows_saved_for_900ms_without_closing_and_idle_dismisses_at_6s() {
        let mut sm = CapsuleStateMachine::new();
        let anchor = ScreenRect::from_point(400, 400);
        sm.show(anchor, Some("caveat".to_owned()), 1000);
        assert!(sm.is_visible());
        assert_eq!(sm.save_state().label(), "Save Word");

        let action = sm.on_click(CapsuleHitZone::SaveWord, 1200);
        assert_eq!(
            action,
            Some(CapsuleAction::SaveWord {
                anchor,
                preview_text: Some("caveat".to_owned()),
            })
        );
        assert!(sm.is_visible());
        assert_eq!(sm.save_state().label(), "Saved");

        // Still "Saved" at +899ms.
        let t1 = sm.tick(2099);
        assert!(!t1.needs_repaint);
        assert_eq!(t1.dismissed, None);
        assert_eq!(sm.save_state().label(), "Saved");

        // Reverts to "Save Word" at +900ms.
        let t2 = sm.tick(2100);
        assert!(t2.needs_repaint);
        assert_eq!(t2.dismissed, None);
        assert_eq!(sm.save_state().label(), "Save Word");

        // Idle timeout fires 6000ms after the last activity (1200 + 6000 = 7200).
        let t3 = sm.tick(7199);
        assert_eq!(t3.dismissed, None);
        let t4 = sm.tick(7200);
        assert_eq!(t4.dismissed, Some(DismissReason::IdleTimeout));
        assert!(!sm.is_visible());
    }

    #[test]
    fn translate_click_and_scroll_typing_dismiss_cleanly() {
        let mut sm = CapsuleStateMachine::new();
        let anchor = ScreenRect::from_point(200, 200);
        sm.show(anchor, Some("ephemeral".to_owned()), 100);

        let action = sm.on_click(CapsuleHitZone::Translate, 150);
        assert_eq!(
            action,
            Some(CapsuleAction::Translate {
                anchor,
                preview_text: Some("ephemeral".to_owned()),
            })
        );
        assert!(!sm.is_visible());

        sm.show(anchor, None, 300);
        assert_eq!(
            sm.dismiss(DismissReason::Scroll),
            Some(CapsuleAction::Dismissed(DismissReason::Scroll))
        );
        assert!(!sm.is_visible());

        sm.show(anchor, None, 400);
        assert_eq!(
            sm.dismiss(DismissReason::Typing),
            Some(CapsuleAction::Dismissed(DismissReason::Typing))
        );
        assert!(!sm.is_visible());
    }

    #[test]
    fn rasterizer_produces_transparent_corners_and_neutral_smoked_glass_gradient() {
        let layout = CapsuleLayout::for_dpi(96);
        let mut pixels = vec![0u8; (layout.width * layout.height * 4) as usize];
        rasterize_capsule_chrome(
            &mut pixels,
            layout,
            96,
            CapsuleHitZone::Outside,
            SaveButtonState::Idle,
        );

        // Corner pixel (0, 0) outside the 34px semicircle must be completely transparent.
        assert_eq!(&pixels[0..4], &[0, 0, 0, 0]);

        // Interior top-middle pixel must be pure neutral monochrome (R == G == B) and opaque.
        let top_idx = ((4 * layout.width + 60) * 4) as usize;
        let top_px = &pixels[top_idx..top_idx + 4];
        assert_eq!(top_px[0], top_px[1]);
        assert_eq!(top_px[1], top_px[2]);
        assert!(top_px[3] >= 240);

        // Bottom-middle pixel must be darker than top-middle pixel (#252525 -> #141414).
        let bot_idx = (((layout.height - 5) * layout.width + 60) * 4) as usize;
        let bot_px = &pixels[bot_idx..bot_idx + 4];
        assert_eq!(bot_px[0], bot_px[1]);
        assert_eq!(bot_px[1], bot_px[2]);
        assert!(top_px[0] > bot_px[0]);
    }
}
