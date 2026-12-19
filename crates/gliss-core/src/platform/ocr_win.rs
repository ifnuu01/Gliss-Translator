//! Native offline Snap OCR using a DPI-aware Win32 desktop selection overlay and
//! `Windows.Media.Ocr` (`OcrEngine::TryCreateFromUserProfileLanguages`).
//!
//! Captures the virtual desktop into a 32-bit top-down BGRA DIB before presenting a topmost
//! selection overlay (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW`), crops the user's dragged region in
//! physical pixels, and runs local WinRT OCR without bundling external Tesseract binaries.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::thread;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreatePen, DeleteDC, DeleteObject,
    EndPaint, GetDC, GetStockObject, InvalidateRect, Rectangle, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HPEN,
    NULL_BRUSH, PAINTSTRUCT, PS_SOLID, SRCCOPY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, IDC_CROSS, MSG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_SHOW, WM_CAPTURECHANGED, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::ipc::{ErrorCode, GlissError, OcrLanguageInfo};
use crate::platform::window_shell::BASE_DPI;

/// Minimum width and height in physical pixels for a valid OCR capture region.
pub const MIN_CAPTURE_REGION_PX: i32 = 4;

const OCR_OVERLAY_CLASS: PCWSTR = w!("GlissSnapOcrOverlayClass");

/// Virtual desktop bounding box in physical pixels (may have negative `left` or `top`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualScreenBounds {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl VirtualScreenBounds {
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            width,
            height,
        }
    }

    pub fn right(self) -> i32 {
        self.left.saturating_add(self.width.max(0))
    }

    pub fn bottom(self) -> i32 {
        self.top.saturating_add(self.height.max(0))
    }
}

/// Normalized physical-pixel capture rectangle (`left <= right`, `top <= bottom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRegion {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl CaptureRegion {
    #[allow(dead_code)]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Normalizes two drag endpoints in any corner order into an ordered rectangle.
    pub fn from_drag_points(start_x: i32, start_y: i32, end_x: i32, end_y: i32) -> Self {
        Self {
            left: start_x.min(end_x),
            top: start_y.min(end_y),
            right: start_x.max(end_x),
            bottom: start_y.max(end_y),
        }
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn is_zero_area(self) -> bool {
        self.width() == 0 || self.height() == 0
    }

    /// Clamps the region strictly within `bounds`.
    pub fn clamp_to_bounds(self, bounds: VirtualScreenBounds) -> Self {
        let min_x = bounds.left;
        let max_x = bounds.right();
        let min_y = bounds.top;
        let max_y = bounds.bottom();

        let left = self.left.clamp(min_x, max_x);
        let right = self.right.clamp(left, max_x);
        let top = self.top.clamp(min_y, max_y);
        let bottom = self.bottom.clamp(top, max_y);

        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Translates virtual-screen coordinates into zero-based desktop buffer coordinates.
    pub fn relative_to(self, bounds: VirtualScreenBounds) -> Self {
        Self {
            left: self.left - bounds.left,
            top: self.top - bounds.top,
            right: self.right - bounds.left,
            bottom: self.bottom - bounds.top,
        }
    }
}

/// Scales a logical DIP capture region to physical pixels at `dpi` (minimum 96 DPI).
#[allow(dead_code)]
pub fn scale_region_for_dpi(region: CaptureRegion, dpi: u32) -> CaptureRegion {
    let factor = (dpi.max(BASE_DPI) as f64) / (BASE_DPI as f64);
    let scale = |v: i32| ((v as f64) * factor).round() as i32;
    CaptureRegion::from_drag_points(
        scale(region.left),
        scale(region.top),
        scale(region.right),
        scale(region.bottom),
    )
}

/// Validates a user-selected capture region, returning `ErrorCode::OcrCancelled` if zero-area or
/// smaller than `min_px` along either axis.
pub fn validate_capture_region(
    region: CaptureRegion,
    min_px: i32,
) -> Result<CaptureRegion, GlissError> {
    let min_dim = min_px.max(1);
    if region.is_zero_area() || region.width() < min_dim || region.height() < min_dim {
        return Err(GlissError::new(
            ErrorCode::OcrCancelled,
            "Snap OCR capture was cancelled.",
        ));
    }
    Ok(region)
}

/// Outcome returned by the Win32 selection overlay before OCR runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayOutcome {
    Selected(CaptureRegion),
    Cancelled,
}

/// Maps an [`OverlayOutcome`] into a validated [`CaptureRegion`] or `ErrorCode::OcrCancelled`.
pub fn map_overlay_outcome(
    outcome: OverlayOutcome,
    bounds: VirtualScreenBounds,
) -> Result<CaptureRegion, GlissError> {
    match outcome {
        OverlayOutcome::Cancelled => Err(GlissError::new(
            ErrorCode::OcrCancelled,
            "Snap OCR capture was cancelled.",
        )),
        OverlayOutcome::Selected(raw) => {
            let clamped = raw.clamp_to_bounds(bounds);
            validate_capture_region(clamped, MIN_CAPTURE_REGION_PX)
        }
    }
}

/// Computes the exact byte length of an uncompressed 32-bit BGRA bitmap buffer.
pub fn bgra_buffer_len(width: i32, height: i32) -> Result<usize, GlissError> {
    if width <= 0 || height <= 0 {
        return Err(GlissError::new(
            ErrorCode::OcrCancelled,
            "Snap OCR capture region cannot be empty.",
        ));
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| {
            GlissError::new(
                ErrorCode::Platform,
                "Snap OCR capture region exceeded addressable buffer size.",
            )
        })?;
    Ok(pixels)
}

/// Crops `local_region` (zero-based inside `full_width x full_height`) out of a top-down 32-bit
/// BGRA buffer and forces every pixel's alpha byte to `0xFF` so WinRT `SoftwareBitmap` never treats
/// GDI zero-alpha pixels as transparent.
pub fn crop_bgra_opaque(
    full_bgra: &[u8],
    full_width: i32,
    full_height: i32,
    local_region: CaptureRegion,
) -> Result<Vec<u8>, GlissError> {
    let expected_full = bgra_buffer_len(full_width, full_height)?;
    if full_bgra.len() < expected_full {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "Captured desktop bitmap buffer was shorter than expected.",
        ));
    }

    let bounds = VirtualScreenBounds::new(0, 0, full_width, full_height);
    let region = validate_capture_region(local_region.clamp_to_bounds(bounds), 1)?;
    let out_w = region.width() as usize;
    let out_h = region.height() as usize;
    let out_len = bgra_buffer_len(region.width(), region.height())?;

    let mut cropped = vec![0u8; out_len];
    let src_stride = (full_width as usize) * 4;
    let dst_stride = out_w * 4;

    for row in 0..out_h {
        let src_y = (region.top as usize) + row;
        let src_offset = src_y * src_stride + (region.left as usize) * 4;
        let dst_offset = row * dst_stride;
        let src_slice = &full_bgra[src_offset..src_offset + dst_stride];
        let dst_slice = &mut cropped[dst_offset..dst_offset + dst_stride];
        dst_slice.copy_from_slice(src_slice);
        let (pixels, _) = dst_slice.as_chunks_mut::<4>();
        for px in pixels {
            px[3] = 0xFF;
        }
    }

    Ok(cropped)
}

/// Joins recognized OCR lines cleanly and returns `ErrorCode::EmptyInput` when no readable text
/// was detected.
pub fn normalize_ocr_lines(lines: &[String]) -> Result<String, GlissError> {
    let joined = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");

    if joined.is_empty() {
        return Err(GlissError::new(
            ErrorCode::EmptyInput,
            "No text was detected in the selected screen region.",
        ));
    }
    Ok(joined)
}

/// Applies a uniform dark dim factor (`dim_scale` in `0.0..=1.0`) to a top-down 32-bit BGRA copy
/// for the frozen desktop overlay backdrop.
fn create_dimmed_copy(src_bgra: &[u8]) -> Vec<u8> {
    let mut dimmed = vec![0u8; src_bgra.len()];
    let (dst_pixels, _) = dimmed.as_chunks_mut::<4>();
    let (src_pixels, _) = src_bgra.as_chunks::<4>();
    for (dst, src) in dst_pixels.iter_mut().zip(src_pixels.iter()) {
        dst[0] = ((u16::from(src[0]) * 110) >> 8) as u8;
        dst[1] = ((u16::from(src[1]) * 110) >> 8) as u8;
        dst[2] = ((u16::from(src[2]) * 110) >> 8) as u8;
        dst[3] = 0xFF;
    }
    dimmed
}

// -------------------------------------------------------------------------------------------------
// RAII Win32 / COM Guards
// -------------------------------------------------------------------------------------------------

struct ScreenDcGuard(HDC);

impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: Releases the screen DC acquired via `GetDC(None)`.
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

struct MemoryDcGuard(HDC);

impl Drop for MemoryDcGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: Deletes a memory DC created via `CreateCompatibleDC`.
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct DibSectionGuard {
    dc: MemoryDcGuard,
    bitmap: HBITMAP,
    prev_obj: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl DibSectionGuard {
    fn create(width: i32, height: i32) -> Result<Self, GlissError> {
        let _ = bgra_buffer_len(width, height)?;

        // SAFETY: Creates a memory DC compatible with the primary display.
        let dc_raw = unsafe { CreateCompatibleDC(None) };
        if dc_raw.is_invalid() {
            return Err(GlissError::new(
                ErrorCode::Platform,
                "CreateCompatibleDC failed while preparing Snap OCR buffer.",
            ));
        }
        let dc = MemoryDcGuard(dc_raw);

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = null_mut();
        // SAFETY: Valid BITMAPINFO header and writable `bits` pointer.
        let bitmap = unsafe {
            CreateDIBSection(dc.0, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|err| {
                GlissError::new(
                    ErrorCode::Platform,
                    format!("CreateDIBSection failed for Snap OCR: {err}"),
                )
            })?
        };
        if bits.is_null() {
            // SAFETY: Free newly created bitmap on unexpected null pixel buffer.
            unsafe {
                let _ = DeleteObject(bitmap);
            }
            return Err(GlissError::new(
                ErrorCode::Platform,
                "CreateDIBSection returned a null pixel buffer for Snap OCR.",
            ));
        }

        // SAFETY: Selects our DIB into our private memory DC.
        let prev_obj = unsafe { SelectObject(dc.0, bitmap) };

        Ok(Self {
            dc,
            bitmap,
            prev_obj,
            bits: bits.cast::<u8>(),
            width,
            height,
        })
    }

    fn byte_len(&self) -> usize {
        (self.width as usize) * (self.height as usize) * 4
    }

    fn as_slice(&self) -> &[u8] {
        // SAFETY: `bits` owns `byte_len()` bytes for the lifetime of `bitmap`.
        unsafe { std::slice::from_raw_parts(self.bits, self.byte_len()) }
    }

    fn copy_from_slice(&mut self, data: &[u8]) {
        let len = self.byte_len().min(data.len());
        // SAFETY: Both slices are valid for `len` bytes and non-overlapping.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), self.bits, len);
        }
    }

    fn hdc(&self) -> HDC {
        self.dc.0
    }
}

impl Drop for DibSectionGuard {
    fn drop(&mut self) {
        // SAFETY: Restores previous GDI object before deleting DIB and DC.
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

struct PenGuard(HPEN);

impl Drop for PenGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Frees GDI pen created by `CreatePen`.
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

struct MtaComGuard {
    should_uninit: bool,
}

impl MtaComGuard {
    fn enter() -> Result<Self, GlissError> {
        // SAFETY: Initializes COM in MTA mode for WinRT `IAsyncOperation::get()`.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(GlissError::new(
                ErrorCode::Platform,
                format!(
                    "COM initialization failed for Snap OCR (hr={:#010x}).",
                    hr.0 as u32
                ),
            ))
        }
    }
}

impl Drop for MtaComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Pairs with a successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

// -------------------------------------------------------------------------------------------------
// Virtual Desktop Capture & Interactive Selection Overlay
// -------------------------------------------------------------------------------------------------

fn query_virtual_screen_bounds() -> Result<VirtualScreenBounds, GlissError> {
    // SAFETY: Standard read-only Win32 virtual screen system metrics.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if width <= 0 || height <= 0 {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "Virtual desktop dimensions could not be queried for Snap OCR.",
        ));
    }
    Ok(VirtualScreenBounds::new(left, top, width, height))
}

struct DesktopCapture {
    bounds: VirtualScreenBounds,
    clear_dib: DibSectionGuard,
    dimmed_dib: DibSectionGuard,
}

fn capture_virtual_desktop() -> Result<DesktopCapture, GlissError> {
    let bounds = query_virtual_screen_bounds()?;
    // SAFETY: Acquires read-only screen DC for the entire virtual desktop.
    let screen_raw = unsafe { GetDC(None) };
    if screen_raw.is_invalid() {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "GetDC(None) failed while capturing screen for Snap OCR.",
        ));
    }
    let screen_dc = ScreenDcGuard(screen_raw);

    let clear_dib = DibSectionGuard::create(bounds.width, bounds.height)?;
    // SAFETY: Copies physical desktop pixels into our top-down 32-bit BGRA DIB.
    unsafe {
        BitBlt(
            clear_dib.hdc(),
            0,
            0,
            bounds.width,
            bounds.height,
            screen_dc.0,
            bounds.left,
            bounds.top,
            SRCCOPY | CAPTUREBLT,
        )
    }
    .map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("BitBlt desktop capture failed for Snap OCR: {err}"),
        )
    })?;

    let mut dimmed_dib = DibSectionGuard::create(bounds.width, bounds.height)?;
    let dimmed_bytes = create_dimmed_copy(clear_dib.as_slice());
    dimmed_dib.copy_from_slice(&dimmed_bytes);

    Ok(DesktopCapture {
        bounds,
        clear_dib,
        dimmed_dib,
    })
}

struct OverlayState {
    bounds: VirtualScreenBounds,
    clear_hdc: HDC,
    dimmed_hdc: HDC,
    dragging: bool,
    start_x: i32,
    start_y: i32,
    current_x: i32,
    current_y: i32,
    outcome: OverlayOutcome,
}

impl OverlayState {
    fn current_local_rect(&self) -> Option<CaptureRegion> {
        if !self.dragging {
            return None;
        }
        let region = CaptureRegion::from_drag_points(
            self.start_x,
            self.start_y,
            self.current_x,
            self.current_y,
        )
        .relative_to(self.bounds);
        Some(region)
    }
}

fn ensure_overlay_class_registered() -> Result<(), GlissError> {
    static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
    let res = REGISTERED.get_or_init(|| {
        // SAFETY: Registers a single process-wide overlay window class.
        unsafe {
            let cursor = LoadCursorW(None, IDC_CROSS).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(ocr_overlay_wnd_proc),
                hInstance: HINSTANCE::default(),
                hCursor: cursor,
                lpszClassName: OCR_OVERLAY_CLASS,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 {
                return Err("RegisterClassExW failed for GlissSnapOcrOverlayClass".to_owned());
            }
            Ok(())
        }
    });
    match res {
        Ok(()) => Ok(()),
        Err(msg) => Err(GlissError::new(ErrorCode::Platform, msg.clone())),
    }
}

fn screen_cursor_point() -> POINT {
    let mut pt = POINT::default();
    // SAFETY: Read-only Win32 query for screen cursor position.
    let _ = unsafe { GetCursorPos(&mut pt) };
    pt
}

unsafe fn overlay_state_from_hwnd<'a>(hwnd: HWND) -> Option<&'a mut OverlayState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
    ptr.as_mut()
}

unsafe extern "system" fn ocr_overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),

        WM_KEYDOWN => {
            if wparam.0 == usize::from(VK_ESCAPE.0) {
                if let Some(state) = overlay_state_from_hwnd(hwnd) {
                    state.dragging = false;
                    state.outcome = OverlayOutcome::Cancelled;
                }
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }

        WM_RBUTTONDOWN => {
            if let Some(state) = overlay_state_from_hwnd(hwnd) {
                state.dragging = false;
                state.outcome = OverlayOutcome::Cancelled;
            }
            let _ = ReleaseCapture();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }

        WM_LBUTTONDOWN => {
            if let Some(state) = overlay_state_from_hwnd(hwnd) {
                let pt = screen_cursor_point();
                state.dragging = true;
                state.start_x = pt.x;
                state.start_y = pt.y;
                state.current_x = pt.x;
                state.current_y = pt.y;
                let _ = SetCapture(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_MOUSEMOVE => {
            if let Some(state) = overlay_state_from_hwnd(hwnd) {
                if state.dragging {
                    let pt = screen_cursor_point();
                    state.current_x = pt.x;
                    state.current_y = pt.y;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            if let Some(state) = overlay_state_from_hwnd(hwnd) {
                if state.dragging {
                    let pt = screen_cursor_point();
                    state.dragging = false;
                    let region =
                        CaptureRegion::from_drag_points(state.start_x, state.start_y, pt.x, pt.y);
                    state.outcome = OverlayOutcome::Selected(region);
                } else {
                    state.outcome = OverlayOutcome::Cancelled;
                }
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }

        WM_CAPTURECHANGED => {
            if let Some(state) = overlay_state_from_hwnd(hwnd) {
                if state.dragging {
                    state.dragging = false;
                    state.outcome = OverlayOutcome::Cancelled;
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }

        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(state) = overlay_state_from_hwnd(hwnd) {
                let _ = BitBlt(
                    hdc,
                    0,
                    0,
                    state.bounds.width,
                    state.bounds.height,
                    state.dimmed_hdc,
                    0,
                    0,
                    SRCCOPY,
                );

                if let Some(sel) = state.current_local_rect() {
                    if !sel.is_zero_area() {
                        let _ = BitBlt(
                            hdc,
                            sel.left,
                            sel.top,
                            sel.width(),
                            sel.height(),
                            state.clear_hdc,
                            sel.left,
                            sel.top,
                            SRCCOPY,
                        );

                        // Crisp 2px monochrome selection frame (#F5F5F5).
                        let pen = PenGuard(CreatePen(PS_SOLID, 2, COLORREF(0x00F5_F5F5)));
                        let prev_pen = SelectObject(hdc, pen.0);
                        let prev_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
                        let _ = Rectangle(hdc, sel.left, sel.top, sel.right, sel.bottom);
                        let _ = SelectObject(hdc, prev_brush);
                        let _ = SelectObject(hdc, prev_pen);
                    }
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn run_selection_overlay(capture: &DesktopCapture) -> Result<CaptureRegion, GlissError> {
    ensure_overlay_class_registered()?;

    let mut state = OverlayState {
        bounds: capture.bounds,
        clear_hdc: capture.clear_dib.hdc(),
        dimmed_hdc: capture.dimmed_dib.hdc(),
        dragging: false,
        start_x: 0,
        start_y: 0,
        current_x: 0,
        current_y: 0,
        outcome: OverlayOutcome::Cancelled,
    };

    // SAFETY: Creates a fullscreen virtual-desktop topmost overlay window on the current thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            OCR_OVERLAY_CLASS,
            w!("Gliss Snap OCR"),
            WS_POPUP,
            capture.bounds.left,
            capture.bounds.top,
            capture.bounds.width,
            capture.bounds.height,
            None,
            None,
            HINSTANCE::default(),
            Some(null()),
        )
    }
    .map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("CreateWindowExW failed for Snap OCR overlay: {err}"),
        )
    })?;

    // SAFETY: `state` outlives the modal message loop below; pointer cleared right after loop exit.
    unsafe {
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut state as *mut OverlayState) as isize,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }

    let mut msg = MSG::default();
    // SAFETY: Standard modal Win32 message loop until `WM_DESTROY` calls `PostQuitMessage(0)`.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // SAFETY: Ensure no dangling pointer remains on the window before `state` drops.
    unsafe {
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }

    map_overlay_outcome(state.outcome, capture.bounds)
}

// -------------------------------------------------------------------------------------------------
// Offline Windows.Media.Ocr Execution
// -------------------------------------------------------------------------------------------------

/// Enumerates offline Windows OCR recognizer language packs installed on this device.
pub fn list_available_ocr_languages() -> Vec<OcrLanguageInfo> {
    let Ok(_com) = MtaComGuard::enter() else {
        return Vec::new();
    };
    let Ok(languages) = OcrEngine::AvailableRecognizerLanguages() else {
        return Vec::new();
    };

    let mut list = Vec::new();
    let count = languages.Size().unwrap_or(0);
    for idx in 0..count {
        let Ok(lang) = languages.GetAt(idx) else {
            continue;
        };
        let Ok(tag) = lang.LanguageTag() else {
            continue;
        };
        let tag_str = tag.to_string();
        if tag_str.trim().is_empty() {
            continue;
        }
        let display_name = lang
            .DisplayName()
            .map(|d| d.to_string())
            .unwrap_or_else(|_| tag_str.clone());
        list.push(OcrLanguageInfo {
            tag: tag_str,
            display_name,
        });
    }

    list.sort_by(|a, b| a.display_name.cmp(&b.display_name).then(a.tag.cmp(&b.tag)));
    list
}

fn create_ocr_engine(preferred_lang: Option<&str>) -> Result<OcrEngine, GlissError> {
    if let Some(raw_tag) = preferred_lang {
        let trimmed = raw_tag.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
            if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(trimmed)) {
                if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok(engine);
                }
            }
        }
    }

    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }

    let fallback_lang = Language::CreateLanguage(&HSTRING::from("en-US")).map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to initialize Windows OCR language: {err}"),
        )
    })?;

    OcrEngine::TryCreateFromLanguage(&fallback_lang).map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Windows OCR engine is unavailable for installed languages: {err}"),
        )
    })
}

fn recognize_bgra_winrt(
    bgra: &[u8],
    width: i32,
    height: i32,
    preferred_lang: Option<&str>,
) -> Result<String, GlissError> {
    let expected = bgra_buffer_len(width, height)?;
    if bgra.len() < expected {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "Snap OCR bitmap data length did not match dimensions.",
        ));
    }

    let _com = MtaComGuard::enter()?;
    let engine = create_ocr_engine(preferred_lang)?;

    let writer = DataWriter::new().map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to allocate WinRT DataWriter for Snap OCR: {err}"),
        )
    })?;
    writer.WriteBytes(&bgra[..expected]).map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to buffer bitmap bytes for Snap OCR: {err}"),
        )
    })?;
    let buffer = writer.DetachBuffer().map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to detach WinRT bitmap buffer for Snap OCR: {err}"),
        )
    })?;

    let bitmap =
        SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, width, height)
            .map_err(|err| {
                GlissError::new(
                    ErrorCode::Platform,
                    format!("Failed to construct SoftwareBitmap for Snap OCR: {err}"),
                )
            })?;

    let async_op = engine.RecognizeAsync(&bitmap).map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Windows.Media.Ocr RecognizeAsync failed to start: {err}"),
        )
    })?;
    let ocr_result = async_op.get().map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Windows.Media.Ocr recognition failed: {err}"),
        )
    })?;

    let raw_text = ocr_result
        .Text()
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Platform,
                format!("Failed to read Windows.Media.Ocr result text: {err}"),
            )
        })?
        .to_string();

    let lines: Vec<String> = raw_text.lines().map(str::to_owned).collect();
    normalize_ocr_lines(&lines)
}

/// Interactive entry point for Snap OCR (`Alt+Shift+Q` and Elevated Window Notice fallback).
///
/// 1. Captures the full virtual desktop in physical pixels.
/// 2. Displays a topmost selection overlay (`Esc` or right-click cancels with `OcrCancelled`).
/// 3. Crops the selected region and runs offline `Windows.Media.Ocr` on an MTA worker thread.
pub fn trigger_snap_ocr() -> Result<String, GlissError> {
    trigger_snap_ocr_with_lang(None)
}

/// Interactive Snap OCR using an optional installed BCP-47 Windows OCR recognizer tag.
pub fn trigger_snap_ocr_with_lang(preferred_lang: Option<&str>) -> Result<String, GlissError> {
    let capture = capture_virtual_desktop()?;
    let selected_screen = run_selection_overlay(&capture)?;
    let local_region = selected_screen.relative_to(capture.bounds);
    let cropped = crop_bgra_opaque(
        capture.clear_dib.as_slice(),
        capture.bounds.width,
        capture.bounds.height,
        local_region,
    )?;
    let width = local_region.width();
    let height = local_region.height();
    let owned_lang = preferred_lang.map(str::to_owned);

    // Free full-screen GDI buffers immediately before launching WinRT recognition.
    drop(capture);

    let handle = thread::Builder::new()
        .name("gliss-winrt-ocr".to_owned())
        .spawn(move || recognize_bgra_winrt(&cropped, width, height, owned_lang.as_deref()))
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Platform,
                format!("Failed to spawn Snap OCR worker thread: {err}"),
            )
        })?;

    handle.join().map_err(|_| {
        GlissError::new(
            ErrorCode::Internal,
            "Snap OCR worker thread terminated unexpectedly.",
        )
    })?
}

/// Converts a `CaptureRegion` into a Win32 `RECT` for interoperability tests.
#[allow(dead_code)]
pub fn region_to_win32_rect(region: CaptureRegion) -> RECT {
    RECT {
        left: region.left,
        top: region.top,
        right: region.right,
        bottom: region.bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_drag_coordinates_in_any_direction_and_negative_monitors() {
        let normal = CaptureRegion::from_drag_points(100, 200, 420, 340);
        assert_eq!(normal, CaptureRegion::new(100, 200, 420, 340));
        assert_eq!((normal.width(), normal.height()), (320, 140));

        let reversed = CaptureRegion::from_drag_points(420, 340, 100, 200);
        assert_eq!(reversed, normal);

        let left_monitor = CaptureRegion::from_drag_points(-1200, -40, -1600, -280);
        assert_eq!(left_monitor, CaptureRegion::new(-1600, -280, -1200, -40));
        assert_eq!((left_monitor.width(), left_monitor.height()), (400, 240));
    }

    #[test]
    fn clamps_region_to_multi_monitor_virtual_bounds() {
        let bounds = VirtualScreenBounds::new(-1920, 0, 3840, 1080);
        let oversized = CaptureRegion::new(-2100, -50, 2500, 1400);
        let clamped = oversized.clamp_to_bounds(bounds);
        assert_eq!(clamped, CaptureRegion::new(-1920, 0, 1920, 1080));

        let relative = clamped.relative_to(bounds);
        assert_eq!(relative, CaptureRegion::new(0, 0, 3840, 1080));
    }

    #[test]
    fn zero_area_and_cancelled_outcomes_map_to_ocr_cancelled() {
        let bounds = VirtualScreenBounds::new(0, 0, 1920, 1080);

        let cancelled = map_overlay_outcome(OverlayOutcome::Cancelled, bounds)
            .expect_err("cancelled must error");
        assert_eq!(cancelled.code, ErrorCode::OcrCancelled);

        let zero_point = map_overlay_outcome(
            OverlayOutcome::Selected(CaptureRegion::new(500, 500, 500, 500)),
            bounds,
        )
        .expect_err("zero area must cancel");
        assert_eq!(zero_point.code, ErrorCode::OcrCancelled);

        let tiny = map_overlay_outcome(
            OverlayOutcome::Selected(CaptureRegion::new(10, 10, 12, 12)),
            bounds,
        )
        .expect_err("sub-threshold region must cancel");
        assert_eq!(tiny.code, ErrorCode::OcrCancelled);

        let valid = map_overlay_outcome(
            OverlayOutcome::Selected(CaptureRegion::new(100, 100, 220, 160)),
            bounds,
        )
        .expect("valid region");
        assert_eq!(valid, CaptureRegion::new(100, 100, 220, 160));
    }

    #[test]
    fn dpi_scaling_scales_regions_and_clamps_below_base_dpi() {
        let logical = CaptureRegion::new(100, 50, 300, 150);
        assert_eq!(scale_region_for_dpi(logical, 96), logical);
        assert_eq!(scale_region_for_dpi(logical, 72), logical);
        assert_eq!(
            scale_region_for_dpi(logical, 144),
            CaptureRegion::new(150, 75, 450, 225)
        );
        assert_eq!(
            scale_region_for_dpi(logical, 192),
            CaptureRegion::new(200, 100, 600, 300)
        );
    }

    #[test]
    fn crop_bgra_extracts_exact_pixels_and_forces_opaque_alpha() {
        // 4x4 top-down BGRA image where pixel (x, y) stores [x, y, x+y, 0x00].
        let mut full = Vec::with_capacity(4 * 4 * 4);
        for y in 0u8..4 {
            for x in 0u8..4 {
                full.extend_from_slice(&[x, y, x + y, 0x00]);
            }
        }

        let cropped =
            crop_bgra_opaque(&full, 4, 4, CaptureRegion::new(1, 2, 3, 4)).expect("crop 2x2");
        assert_eq!(cropped.len(), 2 * 2 * 4);
        // Row 0: (1, 2) and (2, 2)
        assert_eq!(&cropped[0..4], &[1, 2, 3, 0xFF]);
        assert_eq!(&cropped[4..8], &[2, 2, 4, 0xFF]);
        // Row 1: (1, 3) and (2, 3)
        assert_eq!(&cropped[8..12], &[1, 3, 4, 0xFF]);
        assert_eq!(&cropped[12..16], &[2, 3, 5, 0xFF]);
    }

    #[test]
    fn normalize_ocr_lines_joins_non_empty_and_rejects_blank() {
        let empty_err = normalize_ocr_lines(&["   ".to_owned(), "\t".to_owned()])
            .expect_err("blank ocr must return EmptyInput");
        assert_eq!(empty_err.code, ErrorCode::EmptyInput);

        let text = normalize_ocr_lines(&[
            "  Ensure every retry handler  ".to_owned(),
            "".to_owned(),
            "remains idempotent.".to_owned(),
        ])
        .expect("valid text");
        assert_eq!(text, "Ensure every retry handler\nremains idempotent.");
    }

    #[test]
    fn win32_rect_conversion_preserves_coordinates() {
        let rect = region_to_win32_rect(CaptureRegion::new(-10, 20, 310, 140));
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (-10, 20, 310, 140)
        );
    }

    #[test]
    fn list_available_ocr_languages_enumerates_non_empty_tags() {
        let langs = list_available_ocr_languages();
        for item in &langs {
            assert!(!item.tag.trim().is_empty());
            assert!(!item.display_name.trim().is_empty());
        }
    }
}
