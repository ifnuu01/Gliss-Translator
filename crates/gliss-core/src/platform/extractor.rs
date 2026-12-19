//! Zero-history text extractor and UIPI elevated-window detector.
//!
//! Extraction order:
//! 1. Verify foreground window elevation (`is_foreground_elevated`) before any input injection.
//! 2. Attempt `IUIAutomationTextPattern::GetSelection` via COM so the clipboard is untouched when possible.
//! 3. Fall back to `SendInput(Ctrl+C)` with explicit `VK_MENU` release, clipboard retry backoff,
//!    zero-history exclusion formats (`ExcludeClipboardContentFromMonitorProcessing` and
//!    `CanIncludeInClipboardHistory = DWORD(0)`), `GetClipboardSequenceNumber()` polling,
//!    and RAII restoration of the user's prior `CF_UNICODETEXT`.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::copy_nonoverlapping;
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, ERROR_ACCESS_DENIED, HANDLE, HGLOBAL, HWND, POINT,
    RPC_E_CHANGED_MODE, S_FALSE, S_OK,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, SAFEARRAY,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayUnaccessData};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTextRange, UIA_TextPatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_MENU, VK_RMENU,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::ipc::{ErrorCode, GlissError};
use crate::platform::mini_capsule::ScreenRect;

/// Standard Win32 clipboard format identifier for UTF-16LE text (`CF_UNICODETEXT`).
pub const CF_UNICODETEXT: u32 = 13;

/// Number of `OpenClipboard` attempts when another process temporarily locks the clipboard.
pub const CLIPBOARD_OPEN_RETRIES: usize = 6;

/// Backoff delay between `OpenClipboard` retries in milliseconds.
pub const CLIPBOARD_RETRY_BACKOFF_MS: u64 = 15;

/// Maximum aggregate payload size (16 MiB) snapshotted per clipboard backup to bound RAM use.
pub const MAX_CLIPBOARD_BACKUP_BYTES: usize = 16 * 1024 * 1024;

pub const CF_TEXT_FMT: u32 = 1;
pub const CF_OEMTEXT_FMT: u32 = 7;
pub const CF_DIB_FMT: u32 = 8;
pub const CF_HDROP_FMT: u32 = 15;
pub const CF_DIBV5_FMT: u32 = 17;

/// Returns `true` when clipboard format `fmt` is safely stored as a movable `HGLOBAL` byte block
/// (never a GDI handle such as `CF_BITMAP`, `CF_PALETTE`, or `CF_ENHMETAFILE`).
pub fn is_safe_hglobal_clipboard_format(fmt: u32, extra_registered_formats: &[u32]) -> bool {
    matches!(
        fmt,
        CF_UNICODETEXT | CF_TEXT_FMT | CF_OEMTEXT_FMT | CF_DIB_FMT | CF_HDROP_FMT | CF_DIBV5_FMT
    ) || extra_registered_formats.contains(&fmt)
}

/// Checks whether appending `next_bytes` would exceed [`MAX_CLIPBOARD_BACKUP_BYTES`].
pub fn can_append_backup_bytes(current_total: usize, next_bytes: usize) -> bool {
    next_bytes > 0
        && current_total
            .checked_add(next_bytes)
            .is_some_and(|total| total <= MAX_CLIPBOARD_BACKUP_BYTES)
}

/// Maximum time to poll `GetClipboardSequenceNumber()` after sending `Ctrl+C`.
pub const CLIPBOARD_POLL_TIMEOUT_MS: u64 = 180;

/// Interval between `GetClipboardSequenceNumber()` checks in milliseconds.
pub const CLIPBOARD_POLL_INTERVAL_MS: u64 = 5;

/// Maximum UTF-16 characters pulled from a single UIA text range.
pub const MAX_UIA_RANGE_CHARS: i32 = 8192;

/// Maximum character count accepted from an extracted selection.
pub const MAX_EXTRACTED_CHARS: usize = 8192;

/// Maximum ancestor depth walked when probing UIA `ElementFromPoint` in nested Chromium/Electron DOMs.
pub const MAX_UIA_ANCESTOR_DEPTH: usize = 16;

/// Virtual-key code for the ASCII `'C'` key.
const VK_KEY_C: VIRTUAL_KEY = VIRTUAL_KEY(0x43);

/// Result of probing the elevation status of a target foreground process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetElevationProbe {
    NotElevated,
    Elevated,
    AccessDenied,
    Unavailable,
}

/// Decision produced by one tick of clipboard sequence polling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollDecision {
    Changed,
    KeepPolling,
    TimedOut,
}

/// Determines whether UIPI blocks `SendInput` from the current process to a foreground window.
pub fn is_uipi_restricted(current_elevated: bool, target: TargetElevationProbe) -> bool {
    !current_elevated
        && matches!(
            target,
            TargetElevationProbe::Elevated | TargetElevationProbe::AccessDenied
        )
}

/// Enforces the UIPI elevation guard before any input synthesis or clipboard polling begins.
pub fn guard_elevation(restricted: bool) -> Result<(), GlissError> {
    if restricted {
        return Err(GlissError::new(
            ErrorCode::ElevatedWindowRestricted,
            "Cannot capture text from an elevated window. Use Snap OCR instead.",
        ));
    }
    Ok(())
}

/// Evaluates whether clipboard sequence polling should stop, continue, or time out.
pub fn evaluate_sequence_poll(
    initial_seq: u32,
    current_seq: u32,
    elapsed_ms: u64,
    timeout_ms: u64,
) -> PollDecision {
    if current_seq != initial_seq {
        return PollDecision::Changed;
    }
    if elapsed_ms >= timeout_ms {
        return PollDecision::TimedOut;
    }
    PollDecision::KeepPolling
}

/// Returns `true` when `text` is empty, whitespace-only, or pure code/punctuation noise.
///
/// Any string with at least one Unicode letter or digit (including Latin, Indonesian, CJK, etc.)
/// is considered potentially translatable. Pure symbol runs such as `{}`, `();`, `->`, `::`, or
/// `===` are skipped.
pub fn is_noise_or_empty(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    !trimmed.chars().any(char::is_alphanumeric)
}

/// Normalizes extracted text by collapsing CRLF to LF, trimming outer whitespace,
/// rejecting empty/symbol-only noise, and truncating cleanly on a UTF-8 boundary.
pub fn normalize_extracted_text(raw: &str) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if is_noise_or_empty(trimmed) {
        return None;
    }
    let bounded: String = trimmed.chars().take(MAX_EXTRACTED_CHARS).collect();
    Some(bounded)
}

/// Encodes a Rust string into a NUL-terminated UTF-16LE buffer suitable for `CF_UNICODETEXT`.
pub fn encode_utf16_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decodes a NUL-terminated UTF-16LE slice into a Rust `String`.
pub fn decode_utf16_nul(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Pure backup state machine used to verify RAII clipboard restoration logic headlessly.
#[derive(Debug, Default)]
pub struct ClipboardSnapshotState<F: FnMut(Option<Vec<u16>>)> {
    prior_unicode: Option<Vec<u16>>,
    active: bool,
    restore_fn: F,
}

impl<F: FnMut(Option<Vec<u16>>)> ClipboardSnapshotState<F> {
    pub fn new(prior_unicode: Option<Vec<u16>>, restore_fn: F) -> Self {
        Self {
            prior_unicode,
            active: true,
            restore_fn,
        }
    }

    pub fn prior_unicode(&self) -> Option<&[u16]> {
        self.prior_unicode.as_deref()
    }

    pub fn disarm(&mut self) {
        self.active = false;
    }
}

impl<F: FnMut(Option<Vec<u16>>)> Drop for ClipboardSnapshotState<F> {
    fn drop(&mut self) {
        if self.active {
            let saved = self.prior_unicode.take();
            (self.restore_fn)(saved);
        }
    }
}

/// RAII wrapper for Win32 `HANDLE` values closed with `CloseHandle`.
struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Handle was returned by OpenProcess or OpenProcessToken and owned exclusively.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// RAII wrapper for single-thread COM initialization.
struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Result<Self, GlissError> {
        // SAFETY: Initializing COM for the current thread with STA concurrency.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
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
                    "COM initialization failed with HRESULT 0x{:08X}.",
                    hr.0 as u32
                ),
            ))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Matches a successful CoInitializeEx returning S_OK or S_FALSE on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// RAII wrapper for an open Win32 clipboard lock.
struct ClipboardLock;

impl ClipboardLock {
    fn open_with_retry() -> Result<Self, GlissError> {
        for attempt in 0..CLIPBOARD_OPEN_RETRIES {
            // SAFETY: Passing None associates the open clipboard with the current task.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if attempt + 1 < CLIPBOARD_OPEN_RETRIES {
                thread::sleep(Duration::from_millis(CLIPBOARD_RETRY_BACKOFF_MS));
            }
        }
        Err(GlissError::new(
            ErrorCode::Platform,
            "Clipboard is busy in another application.",
        ))
    }
}

impl Drop for ClipboardLock {
    fn drop(&mut self) {
        // SAFETY: Clipboard was successfully opened by this guard.
        let _ = unsafe { CloseClipboard() };
    }
}

/// RAII wrapper for `GlobalAlloc` memory prior to ownership transfer via `SetClipboardData`.
struct OwnedGlobalMem {
    handle: HGLOBAL,
    armed: bool,
}

impl OwnedGlobalMem {
    fn from_bytes(bytes: &[u8]) -> Result<Self, GlissError> {
        let alloc_len = bytes.len().max(1);
        // SAFETY: Allocating moveable global memory for Win32 clipboard APIs.
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, alloc_len) }.map_err(|err| {
            GlissError::new(
                ErrorCode::Platform,
                format!("Failed to allocate clipboard memory: {err}"),
            )
        })?;
        let owned = Self {
            handle,
            armed: true,
        };
        {
            let lock = GlobalLockGuard::lock(owned.handle)?;
            if !bytes.is_empty() {
                // SAFETY: `lock.ptr` points to at least `bytes.len()` writable bytes.
                unsafe {
                    copy_nonoverlapping(bytes.as_ptr(), lock.ptr.cast::<u8>(), bytes.len());
                }
            }
        }
        Ok(owned)
    }

    fn from_utf16(units: &[u16]) -> Result<Self, GlissError> {
        let byte_len = std::mem::size_of_val(units);
        // SAFETY: `units` is a contiguous slice of `u16` values with exact byte length `byte_len`.
        let bytes = unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), byte_len) };
        Self::from_bytes(bytes)
    }

    fn as_handle(&self) -> HANDLE {
        HANDLE(self.handle.0)
    }

    /// Disarms `GlobalFree` once Windows takes ownership via `SetClipboardData`.
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for OwnedGlobalMem {
    fn drop(&mut self) {
        if self.armed && !self.handle.0.is_null() {
            // SAFETY: Memory was allocated via GlobalAlloc and never transferred to Windows.
            let _ = unsafe { GlobalFree(self.handle) };
        }
    }
}

/// RAII wrapper for `GlobalLock` / `GlobalUnlock`.
struct GlobalLockGuard {
    handle: HGLOBAL,
    ptr: *mut c_void,
}

impl GlobalLockGuard {
    fn lock(handle: HGLOBAL) -> Result<Self, GlissError> {
        // SAFETY: Locking a valid HGLOBAL handle.
        let ptr = unsafe { GlobalLock(handle) };
        if ptr.is_null() {
            return Err(GlissError::new(
                ErrorCode::Platform,
                "Failed to lock clipboard global memory.",
            ));
        }
        Ok(Self { handle, ptr })
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: Matches a successful GlobalLock on the same HGLOBAL.
        let _ = unsafe { GlobalUnlock(self.handle) };
    }
}

/// RAII guard that restores the user's prior safe multi-format clipboard payloads (`CF_UNICODETEXT`,
/// `CF_DIB`, `CF_HDROP`, `PNG`, `HTML Format`, etc.) on drop without recording restoration in
/// Windows Clipboard History.
struct ClipboardBackupGuard {
    prior_formats: Vec<(u32, Vec<u8>)>,
}

impl ClipboardBackupGuard {
    fn capture(prior_formats: Vec<(u32, Vec<u8>)>) -> Self {
        Self { prior_formats }
    }
}

impl Drop for ClipboardBackupGuard {
    fn drop(&mut self) {
        let Ok(_lock) = ClipboardLock::open_with_retry() else {
            return;
        };
        // SAFETY: Clipboard is currently open on this thread.
        if unsafe { EmptyClipboard() }.is_err() {
            return;
        }
        let _ = set_clipboard_history_exclusion_markers();
        for &(fmt, ref bytes) in &self.prior_formats {
            let _ = set_clipboard_raw_format(fmt, bytes);
        }
    }
}

/// Checks whether the token of `process_handle` is elevated via `TokenElevation`.
fn query_token_elevation(process_handle: HANDLE) -> TargetElevationProbe {
    let mut raw_token = HANDLE::default();
    // SAFETY: Opening token with TOKEN_QUERY on a valid process handle.
    if unsafe { OpenProcessToken(process_handle, TOKEN_QUERY, &mut raw_token) }.is_err() {
        // SAFETY: Reading thread-local Win32 error code immediately after failed API call.
        let err = unsafe { GetLastError() };
        return if err == ERROR_ACCESS_DENIED {
            TargetElevationProbe::AccessDenied
        } else {
            TargetElevationProbe::Unavailable
        };
    }
    let token = OwnedHandle(raw_token);
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned_len = 0u32;
    // SAFETY: `elevation` buffer matches `size_of::<TOKEN_ELEVATION>()`.
    let res = unsafe {
        GetTokenInformation(
            token.raw(),
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned_len,
        )
    };
    if res.is_err() {
        return TargetElevationProbe::Unavailable;
    }
    if elevation.TokenIsElevated != 0 {
        TargetElevationProbe::Elevated
    } else {
        TargetElevationProbe::NotElevated
    }
}

fn is_current_process_elevated() -> bool {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle that must not be closed.
    let current = unsafe { GetCurrentProcess() };
    matches!(
        query_token_elevation(current),
        TargetElevationProbe::Elevated
    )
}

fn probe_foreground_elevation() -> TargetElevationProbe {
    // SAFETY: Read-only Win32 query for the active foreground HWND.
    let hwnd: HWND = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return TargetElevationProbe::Unavailable;
    }
    let mut pid = 0u32;
    // SAFETY: Querying process ID owning `hwnd`. No process or executable name is ever queried.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return TargetElevationProbe::Unavailable;
    }
    // SAFETY: Requesting minimal query rights to inspect TokenElevation only.
    match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(raw_proc) => {
            let proc_handle = OwnedHandle(raw_proc);
            query_token_elevation(proc_handle.raw())
        }
        Err(_) => {
            // SAFETY: Reading thread-local Win32 error code immediately after OpenProcess failure.
            let err = unsafe { GetLastError() };
            if err == ERROR_ACCESS_DENIED {
                TargetElevationProbe::AccessDenied
            } else {
                TargetElevationProbe::Unavailable
            }
        }
    }
}

/// Returns `true` if the current foreground window is elevated relative to Gliss (UIPI restricted).
pub fn is_foreground_elevated() -> bool {
    let current_elevated = is_current_process_elevated();
    let target = probe_foreground_elevation();
    is_uipi_restricted(current_elevated, target)
}

/// Snapshot of an active UI Automation text selection paired with its optional bounding box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiaSelectionSnapshot {
    pub text: String,
    pub bounding_rect: Option<ScreenRect>,
}

/// Unions UIA `GetBoundingRectangles` `[left, top, width, height]` `f64` quads into one
/// `ScreenRect`, ignoring non-finite or non-positive-size rectangles.
pub fn union_uia_bounding_quads(values: &[f64]) -> Option<ScreenRect> {
    let mut union: Option<ScreenRect> = None;
    let (quads, _) = values.as_chunks::<4>();
    for &[left, top, width, height] in quads {
        if !left.is_finite() || !top.is_finite() || !width.is_finite() || !height.is_finite() {
            continue;
        }
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let rect = ScreenRect {
            left: left.floor() as i32,
            top: top.floor() as i32,
            right: (left + width).ceil() as i32,
            bottom: (top + height).ceil() as i32,
        };
        union = Some(match union {
            None => rect,
            Some(acc) => ScreenRect {
                left: acc.left.min(rect.left),
                top: acc.top.min(rect.top),
                right: acc.right.max(rect.right),
                bottom: acc.bottom.max(rect.bottom),
            },
        });
    }
    union
}

fn union_optional_rects(acc: Option<ScreenRect>, next: Option<ScreenRect>) -> Option<ScreenRect> {
    match (acc, next) {
        (Some(a), Some(b)) => Some(ScreenRect {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// RAII wrapper ensuring a COM `SAFEARRAY` returned by UIA is always freed via `SafeArrayDestroy`.
struct OwnedSafeArray(*mut SAFEARRAY);

impl Drop for OwnedSafeArray {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by `IUIAutomationTextRange::GetBoundingRectangles`.
            let _ = unsafe { SafeArrayDestroy(self.0) };
        }
    }
}

/// RAII wrapper pairing `SafeArrayAccessData` with `SafeArrayUnaccessData`.
struct SafeArrayAccessGuard {
    psa: *const SAFEARRAY,
    data: *mut c_void,
}

impl SafeArrayAccessGuard {
    fn lock(psa: *const SAFEARRAY) -> Option<Self> {
        let mut data: *mut c_void = std::ptr::null_mut();
        // SAFETY: `psa` is a valid non-null `SAFEARRAY` pointer owned by `OwnedSafeArray`.
        unsafe { SafeArrayAccessData(psa, &mut data) }.ok()?;
        if data.is_null() {
            // SAFETY: Releases the lock acquired by `SafeArrayAccessData` above.
            let _ = unsafe { SafeArrayUnaccessData(psa) };
            return None;
        }
        Some(Self { psa, data })
    }
}

impl Drop for SafeArrayAccessGuard {
    fn drop(&mut self) {
        // SAFETY: Matches a successful `SafeArrayAccessData` call on `self.psa`.
        let _ = unsafe { SafeArrayUnaccessData(self.psa) };
    }
}

fn read_uia_range_bounding_rect(range: &IUIAutomationTextRange) -> Option<ScreenRect> {
    // SAFETY: Standard COM call returning a 1D `SAFEARRAY` of `f64` quads.
    let raw_psa = unsafe { range.GetBoundingRectangles() }.ok()?;
    if raw_psa.is_null() {
        return None;
    }
    let psa = OwnedSafeArray(raw_psa);

    // SAFETY: `psa.0` is non-null and valid while owned by `OwnedSafeArray`.
    let (dims, elem_size, count) = unsafe {
        let header = &*psa.0;
        (
            header.cDims,
            header.cbElements as usize,
            header.rgsabound[0].cElements as usize,
        )
    };
    if dims != 1 || elem_size != size_of::<f64>() || !(4..=4096).contains(&count) {
        return None;
    }

    let access = SafeArrayAccessGuard::lock(psa.0)?;
    // SAFETY: `SafeArrayAccessData` locked `count` contiguous `f64` elements for the guard lifetime.
    let values = unsafe { std::slice::from_raw_parts(access.data.cast::<f64>(), count) };
    union_uia_bounding_quads(values)
}

fn extract_text_pattern_selection(element: &IUIAutomationElement) -> Option<UiaSelectionSnapshot> {
    // SAFETY: Querying `TextPattern` from the UIA element.
    let pattern_unk = unsafe { element.GetCurrentPattern(UIA_TextPatternId) }.ok()?;
    let text_pattern = pattern_unk.cast::<IUIAutomationTextPattern>().ok()?;

    // SAFETY: Reading active selection ranges from `IUIAutomationTextPattern`.
    let ranges = unsafe { text_pattern.GetSelection() }.ok()?;

    // SAFETY: Querying range count on valid `IUIAutomationTextRangeArray`.
    let count = unsafe { ranges.Length() }.unwrap_or(0);
    if count <= 0 {
        return None;
    }

    let mut combined = String::new();
    let mut bounding_rect: Option<ScreenRect> = None;
    for idx in 0..count {
        // SAFETY: `idx` is bounded by `0..count`.
        let Ok(range) = (unsafe { ranges.GetElement(idx) }) else {
            continue;
        };
        // SAFETY: Reading up to `MAX_UIA_RANGE_CHARS` characters from the UIA range.
        let Ok(bstr) = (unsafe { range.GetText(MAX_UIA_RANGE_CHARS) }) else {
            continue;
        };
        let chunk = bstr.to_string();
        if !chunk.is_empty() {
            if !combined.is_empty() {
                combined.push('\n');
            }
            combined.push_str(&chunk);
            bounding_rect =
                union_optional_rects(bounding_rect, read_uia_range_bounding_rect(&range));
            if combined.len() >= MAX_EXTRACTED_CHARS {
                break;
            }
        }
    }

    normalize_extracted_text(&combined).map(|text| UiaSelectionSnapshot {
        text,
        bounding_rect,
    })
}

/// Deduplicates probe coordinates while preserving order.
pub fn dedup_probe_points(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out = Vec::with_capacity(points.len());
    for &pt in points {
        if !out.contains(&pt) {
            out.push(pt);
        }
    }
    out
}

fn extract_text_pattern_with_ancestors(
    automation: &IUIAutomation,
    start: IUIAutomationElement,
    max_depth: usize,
) -> Option<UiaSelectionSnapshot> {
    if let Some(snapshot) = extract_text_pattern_selection(&start) {
        return Some(snapshot);
    }
    // SAFETY: Accessing UIA ControlViewWalker to inspect up to `max_depth` ancestor elements.
    let walker = unsafe { automation.ControlViewWalker() }.ok()?;
    let mut current = start;
    for _ in 0..max_depth {
        // SAFETY: Walking parent element in ControlView tree.
        let Ok(parent) = (unsafe { walker.GetParentElement(&current) }) else {
            break;
        };
        if let Some(snapshot) = extract_text_pattern_selection(&parent) {
            return Some(snapshot);
        }
        current = parent;
    }
    None
}

/// Attempts to read the active text selection and its screen bounding rectangle via COM
/// `IUIAutomationTextPattern::GetSelection` and `IUIAutomationTextRange::GetBoundingRectangles`.
///
/// Tries `GetFocusedElement()` first (including up to `MAX_UIA_ANCESTOR_DEPTH` ancestors); when
/// that yields `None`, iterates through deduplicated `points`, calling `ElementFromPoint` and
/// walking up to `MAX_UIA_ANCESTOR_DEPTH` ancestors via `ControlViewWalker`. Never queries process
/// or application names.
pub fn try_extract_via_uia_with_rect_points(
    points: &[(i32, i32)],
) -> Result<Option<UiaSelectionSnapshot>, GlissError> {
    let _com = ComGuard::init_sta()?;
    // SAFETY: Creating standard in-process UI Automation COM server on an STA thread.
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(|err| {
            GlissError::new(
                ErrorCode::Platform,
                format!("Failed to initialize UI Automation: {err}"),
            )
        })?;

    // SAFETY: Calling COM method on valid `IUIAutomation` instance.
    if let Ok(focused) = unsafe { automation.GetFocusedElement() } {
        if let Some(snapshot) =
            extract_text_pattern_with_ancestors(&automation, focused, MAX_UIA_ANCESTOR_DEPTH)
        {
            return Ok(Some(snapshot));
        }
    }

    for (x, y) in dedup_probe_points(points) {
        // SAFETY: Querying UIA element at physical screen coordinates (no process/app name queried).
        if let Ok(element) = unsafe { automation.ElementFromPoint(POINT { x, y }) } {
            if let Some(snapshot) =
                extract_text_pattern_with_ancestors(&automation, element, MAX_UIA_ANCESTOR_DEPTH)
            {
                return Ok(Some(snapshot));
            }
        }
    }

    Ok(None)
}

/// Attempts to read the active text selection and its screen bounding rectangle via COM
/// `IUIAutomationTextPattern::GetSelection` and `IUIAutomationTextRange::GetBoundingRectangles`.
pub fn try_extract_via_uia_with_rect_at(
    point: Option<(i32, i32)>,
) -> Result<Option<UiaSelectionSnapshot>, GlissError> {
    match point {
        Some(pt) => try_extract_via_uia_with_rect_points(&[pt]),
        None => try_extract_via_uia_with_rect_points(&[]),
    }
}

/// Attempts to read the active text selection and its screen bounding rectangle via COM
/// `IUIAutomationTextPattern::GetSelection` from the focused UIA element.
pub fn try_extract_via_uia_with_rect() -> Result<Option<UiaSelectionSnapshot>, GlissError> {
    try_extract_via_uia_with_rect_at(None)
}

/// Attempts to read the active text selection via COM `IUIAutomationTextPattern::GetSelection`.
///
/// Returns `Ok(Some(text))` when UIA exposes non-empty non-noise text, or `Ok(None)` when the
/// focused control does not implement `TextPattern` or has no UIA selection.
pub fn try_extract_via_uia() -> Result<Option<String>, GlissError> {
    try_extract_via_uia_with_rect().map(|opt| opt.map(|snap| snap.text))
}

fn register_optional_format(name: PCWSTR) -> Option<u32> {
    // SAFETY: Standard Win32 clipboard format registration lookup.
    let fmt = unsafe { RegisterClipboardFormatW(name) };
    (fmt != 0).then_some(fmt)
}

fn read_clipboard_format_bytes_open(fmt: u32) -> Option<Vec<u8>> {
    // SAFETY: Clipboard is open on the current thread and `fmt` was validated as `HGLOBAL`-backed.
    let Ok(handle) = (unsafe { GetClipboardData(fmt) }) else {
        return None;
    };
    let hglobal = HGLOBAL(handle.0);
    // SAFETY: Querying size of valid clipboard global memory handle.
    let byte_len = unsafe { GlobalSize(hglobal) };
    if byte_len == 0 || byte_len > MAX_CLIPBOARD_BACKUP_BYTES {
        return None;
    }
    let Ok(lock) = GlobalLockGuard::lock(hglobal) else {
        return None;
    };
    // SAFETY: `lock.ptr` points to `byte_len` valid bytes while `lock` is held.
    let slice = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u8>(), byte_len) };
    Some(slice.to_vec())
}

fn snapshot_safe_clipboard_formats_open() -> Vec<(u32, Vec<u8>)> {
    let extra_formats: Vec<u32> = [
        register_optional_format(w!("PNG")),
        register_optional_format(w!("HTML Format")),
        register_optional_format(w!("Rich Text Format")),
    ]
    .into_iter()
    .flatten()
    .collect();

    let mut snapshots: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut total_bytes: usize = 0;
    let mut fmt = 0u32;

    loop {
        // SAFETY: Clipboard is open on this thread.
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            break;
        }
        if !is_safe_hglobal_clipboard_format(fmt, &extra_formats) {
            continue;
        }
        if let Some(bytes) = read_clipboard_format_bytes_open(fmt) {
            if can_append_backup_bytes(total_bytes, bytes.len()) {
                total_bytes += bytes.len();
                snapshots.push((fmt, bytes));
            }
        }
    }

    snapshots
}

fn set_clipboard_raw_format(fmt: u32, bytes: &[u8]) -> Result<(), GlissError> {
    let mut mem = OwnedGlobalMem::from_bytes(bytes)?;
    // SAFETY: Clipboard is open; ownership transfers to Windows upon success.
    unsafe { SetClipboardData(fmt, mem.as_handle()) }.map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to restore clipboard format {fmt}: {err}"),
        )
    })?;
    mem.disarm();
    Ok(())
}

fn read_clipboard_utf16_open() -> Option<Vec<u16>> {
    // SAFETY: Clipboard is open on the current thread.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() {
        return None;
    }
    // SAFETY: Clipboard is open; returned HANDLE belongs to the clipboard and must not be freed.
    let Ok(handle) = (unsafe { GetClipboardData(CF_UNICODETEXT) }) else {
        return None;
    };
    let hglobal = HGLOBAL(handle.0);
    // SAFETY: Querying size of valid clipboard global memory handle.
    let byte_len = unsafe { GlobalSize(hglobal) };
    if byte_len < size_of::<u16>() {
        return None;
    }
    let Ok(lock) = GlobalLockGuard::lock(hglobal) else {
        return None;
    };
    let unit_len = byte_len / size_of::<u16>();
    // SAFETY: `lock.ptr` points to `unit_len` UTF-16 code units while `lock` is held.
    let slice = unsafe { std::slice::from_raw_parts(lock.ptr.cast::<u16>(), unit_len) };
    let nul_pos = slice.iter().position(|&c| c == 0);
    let mut copy = match nul_pos {
        Some(pos) => slice[..=pos].to_vec(),
        None => {
            let mut v = slice.to_vec();
            v.push(0);
            v
        }
    };
    if copy.is_empty() {
        copy.push(0);
    }
    Some(copy)
}

fn set_clipboard_utf16(units: &[u16]) -> Result<(), GlissError> {
    let mut mem = OwnedGlobalMem::from_utf16(units)?;
    // SAFETY: Clipboard is open; Windows assumes ownership of `mem` only if `SetClipboardData` succeeds.
    unsafe { SetClipboardData(CF_UNICODETEXT, mem.as_handle()) }.map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to write UTF-16 text to clipboard: {err}"),
        )
    })?;
    mem.disarm();
    Ok(())
}

fn set_clipboard_dword_format(format_name: PCWSTR, value: u32) -> Result<(), GlissError> {
    // SAFETY: Registering standard Windows Clipboard History control format name.
    let fmt = unsafe { RegisterClipboardFormatW(format_name) };
    if fmt == 0 {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "Failed to register Windows clipboard exclusion format.",
        ));
    }
    let mut mem = OwnedGlobalMem::from_bytes(&value.to_ne_bytes())?;
    // SAFETY: Clipboard is open; ownership transfers to Windows upon success.
    unsafe { SetClipboardData(fmt, mem.as_handle()) }.map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to set clipboard exclusion format: {err}"),
        )
    })?;
    mem.disarm();
    Ok(())
}

/// Registers and writes Windows 10/11 Clipboard History exclusion markers on an open clipboard.
fn set_clipboard_history_exclusion_markers() -> Result<(), GlissError> {
    set_clipboard_dword_format(w!("ExcludeClipboardContentFromMonitorProcessing"), 0)?;
    set_clipboard_dword_format(w!("CanIncludeInClipboardHistory"), 0)?;
    Ok(())
}

fn keyboard_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn is_key_currently_down(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: Read-only query of current asynchronous key state.
    (unsafe { GetAsyncKeyState(i32::from(vk.0)) } as u16 & 0x8000) != 0
}

fn send_keyboard_inputs(inputs: &[INPUT]) -> Result<(), GlissError> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: `inputs` is a valid contiguous slice of `INPUT` structs.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "SendInput was blocked or partially delivered.",
        ));
    }
    Ok(())
}

/// Explicitly releases Alt (`VK_MENU` / `VK_LMENU` / `VK_RMENU`) if held so `Ctrl+C` never turns
/// into `Ctrl+Alt+C` when invoked from the `Alt+Q` hotkey.
fn release_alt_if_pressed(from_hotkey: bool) -> Result<(), GlissError> {
    let mut releases = Vec::with_capacity(3);
    if from_hotkey || is_key_currently_down(VK_MENU) {
        releases.push(keyboard_input(VK_MENU, KEYEVENTF_KEYUP));
    }
    if is_key_currently_down(VK_LMENU) {
        releases.push(keyboard_input(VK_LMENU, KEYEVENTF_KEYUP));
    }
    if is_key_currently_down(VK_RMENU) {
        releases.push(keyboard_input(VK_RMENU, KEYEVENTF_KEYUP));
    }
    send_keyboard_inputs(&releases)
}

fn send_ctrl_c() -> Result<(), GlissError> {
    // SAFETY: Zeroed flags represent key-down events.
    let key_down: KEYBD_EVENT_FLAGS = unsafe { zeroed() };
    let seq = [
        keyboard_input(VK_CONTROL, key_down),
        keyboard_input(VK_KEY_C, key_down),
        keyboard_input(VK_KEY_C, KEYEVENTF_KEYUP),
        keyboard_input(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    send_keyboard_inputs(&seq)
}

fn extract_via_clipboard_fallback(from_hotkey: bool) -> Result<String, GlissError> {
    // 1. Open clipboard with retry, back up safe multi-format payloads, mark exclusion formats,
    //    then release the clipboard lock so the foreground window can write into it.
    let prior_formats = {
        let _lock = ClipboardLock::open_with_retry()?;
        let backup = snapshot_safe_clipboard_formats_open();
        // SAFETY: Clipboard is open on this thread.
        let _ = unsafe { EmptyClipboard() };
        let _ = set_clipboard_history_exclusion_markers();
        backup
    };

    // 2. Arm RAII backup guard so the user's prior clipboard is restored on every exit path.
    let _restore_guard = ClipboardBackupGuard::capture(prior_formats);

    // SAFETY: Read-only Win32 sequence counter query.
    let seq_before = unsafe { GetClipboardSequenceNumber() };

    // 3. Release VK_MENU if pressed and synthesize Ctrl+C.
    release_alt_if_pressed(from_hotkey)?;
    send_ctrl_c()?;

    // 4. Poll GetClipboardSequenceNumber() up to 180ms.
    let started = Instant::now();
    loop {
        // SAFETY: Read-only Win32 sequence counter query.
        let current_seq = unsafe { GetClipboardSequenceNumber() };
        let elapsed_ms = started.elapsed().as_millis() as u64;
        match evaluate_sequence_poll(
            seq_before,
            current_seq,
            elapsed_ms,
            CLIPBOARD_POLL_TIMEOUT_MS,
        ) {
            PollDecision::Changed => break,
            PollDecision::TimedOut => {
                return Err(GlissError::new(
                    ErrorCode::EmptyInput,
                    "No selected text was detected.",
                ));
            }
            PollDecision::KeepPolling => {
                thread::sleep(Duration::from_millis(CLIPBOARD_POLL_INTERVAL_MS));
            }
        }
    }

    // 5. Read captured Unicode text and re-apply exclusion markers before backup restoration.
    let captured_units = {
        let _lock = ClipboardLock::open_with_retry()?;
        let units = read_clipboard_utf16_open();
        let _ = set_clipboard_history_exclusion_markers();
        units
    };

    let Some(units) = captured_units else {
        return Err(GlissError::new(
            ErrorCode::EmptyInput,
            "No selected text was detected.",
        ));
    };

    let decoded = decode_utf16_nul(&units);
    normalize_extracted_text(&decoded).ok_or_else(|| {
        GlissError::new(
            ErrorCode::EmptyInput,
            "Selected text is empty or contains only symbols.",
        )
    })
}

/// Extracts currently selected text from the foreground window.
///
/// 1. Rejects elevated foreground windows immediately with `ErrorCode::ElevatedWindowRestricted`.
/// 2. Tries `IUIAutomationTextPattern::GetSelection` without touching the clipboard.
/// 3. Falls back to zero-history `Ctrl+C` clipboard extraction with full RAII restoration.
pub fn extract_selected_text(from_hotkey: bool) -> Result<String, GlissError> {
    guard_elevation(is_foreground_elevated())?;

    if let Ok(Some(text)) = try_extract_via_uia() {
        return Ok(text);
    }

    extract_via_clipboard_fallback(from_hotkey)
}

/// Copies clean plain UTF-16 text to the Windows clipboard for the primary `Copy Translation`
/// action (copy-only model, zero rich-text bloat, zero `Ctrl+V` paste injection).
pub fn copy_clean_text(text: &str) -> Result<(), GlissError> {
    if text.trim().is_empty() {
        return Err(GlissError::new(
            ErrorCode::EmptyInput,
            "Text to copy cannot be empty.",
        ));
    }
    let units = encode_utf16_nul(text);
    let _lock = ClipboardLock::open_with_retry()?;
    // SAFETY: Clipboard is open on this thread.
    unsafe { EmptyClipboard() }.map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to clear clipboard before copying: {err}"),
        )
    })?;
    set_clipboard_utf16(&units)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn uipi_restricts_only_standard_user_targeting_elevated_or_denied() {
        assert!(!is_uipi_restricted(
            false,
            TargetElevationProbe::NotElevated
        ));
        assert!(is_uipi_restricted(false, TargetElevationProbe::Elevated));
        assert!(is_uipi_restricted(
            false,
            TargetElevationProbe::AccessDenied
        ));
        assert!(!is_uipi_restricted(
            false,
            TargetElevationProbe::Unavailable
        ));
        // If Gliss itself runs elevated, UIPI does not block elevated windows.
        assert!(!is_uipi_restricted(true, TargetElevationProbe::Elevated));
        assert!(!is_uipi_restricted(
            true,
            TargetElevationProbe::AccessDenied
        ));
    }

    #[test]
    fn guard_elevation_returns_elevated_window_restricted_error() {
        assert!(guard_elevation(false).is_ok());
        let err = guard_elevation(true).expect_err("elevated foreground must fail immediately");
        assert_eq!(err.code, ErrorCode::ElevatedWindowRestricted);
    }

    #[test]
    fn noise_filter_rejects_empty_whitespace_and_pure_code_symbols() {
        let noisy = [
            "",
            "   \t\r\n  ",
            "{}",
            "();",
            "-> => ::",
            "/// *** ---",
            "[]<>!@#$%^&*",
        ];
        for sample in noisy {
            assert!(is_noise_or_empty(sample), "expected noise for {sample:?}");
            assert_eq!(normalize_extracted_text(sample), None);
        }
    }

    #[test]
    fn noise_filter_accepts_english_indonesian_and_unicode_words() {
        assert!(!is_noise_or_empty("caveat"));
        assert!(!is_noise_or_empty("  selamat pagi  "));
        assert!(!is_noise_or_empty("retry_handler()"));
        assert!(!is_noise_or_empty("404"));
        assert!(!is_noise_or_empty("caf\u{00E9}"));
        assert_eq!(
            normalize_extracted_text("  line one\r\nline two  "),
            Some("line one\nline two".to_owned())
        );
    }

    #[test]
    fn utf16_roundtrip_preserves_unicode_and_strips_nul() {
        let text = "Hello \u{201C}Gliss\u{201D} \u{65E5}\u{672C}\u{8A9E}";
        let encoded = encode_utf16_nul(text);
        assert_eq!(encoded.last().copied(), Some(0));
        assert_eq!(decode_utf16_nul(&encoded), text);
    }

    #[test]
    fn sequence_poll_decision_handles_change_continue_and_timeout() {
        assert_eq!(
            evaluate_sequence_poll(10, 11, 5, CLIPBOARD_POLL_TIMEOUT_MS),
            PollDecision::Changed
        );
        assert_eq!(
            evaluate_sequence_poll(10, 10, 179, CLIPBOARD_POLL_TIMEOUT_MS),
            PollDecision::KeepPolling
        );
        assert_eq!(
            evaluate_sequence_poll(10, 10, 180, CLIPBOARD_POLL_TIMEOUT_MS),
            PollDecision::TimedOut
        );
        // Sequence wrap-around (u32::MAX -> 0) still counts as changed.
        assert_eq!(
            evaluate_sequence_poll(u32::MAX, 0, 10, CLIPBOARD_POLL_TIMEOUT_MS),
            PollDecision::Changed
        );
    }

    #[test]
    fn clipboard_snapshot_raii_restores_on_drop_and_early_return() {
        let restored = Rc::new(RefCell::new(None::<Option<Vec<u16>>>));
        let restored_clone = Rc::clone(&restored);
        let original = encode_utf16_nul("prior user clipboard");

        fn run_failing_guard(
            original: Vec<u16>,
            restored: Rc<RefCell<Option<Option<Vec<u16>>>>>,
        ) -> Result<(), &'static str> {
            let _guard = ClipboardSnapshotState::new(Some(original), move |saved| {
                *restored.borrow_mut() = Some(saved);
            });
            Err("simulated timeout")
        }

        let outcome = run_failing_guard(original.clone(), restored_clone);

        assert!(outcome.is_err());
        assert_eq!(*restored.borrow(), Some(Some(original)));
    }

    #[test]
    fn copy_clean_text_rejects_empty_input_without_touching_clipboard() {
        let err = copy_clean_text("   ").expect_err("blank copy must be rejected");
        assert_eq!(err.code, ErrorCode::EmptyInput);
    }

    #[test]
    fn union_uia_bounding_quads_merges_valid_rects_and_ignores_invalid() {
        assert_eq!(union_uia_bounding_quads(&[]), None);
        assert_eq!(union_uia_bounding_quads(&[10.0, 20.0, 0.0, 18.0]), None);
        assert_eq!(
            union_uia_bounding_quads(&[f64::NAN, 10.0, 40.0, 18.0]),
            None
        );

        let merged = union_uia_bounding_quads(&[
            100.4, 200.2, 80.3, 18.4, // -> [100, 200, 181, 219]
            95.0, 220.0, 120.5, 20.0, // -> [95, 220, 216, 240]
            50.0, 50.0, -10.0, 10.0, // invalid negative width, ignored
        ]);
        assert_eq!(
            merged,
            Some(ScreenRect {
                left: 95,
                top: 200,
                right: 216,
                bottom: 240,
            })
        );
    }

    #[test]
    fn safe_clipboard_format_filter_protects_hglobal_and_skips_gdi_handles() {
        let png_fmt = 0xC100;
        let gdi_bitmap = 2; // CF_BITMAP
        let enh_metafile = 14; // CF_ENHMETAFILE
        assert!(is_safe_hglobal_clipboard_format(CF_UNICODETEXT, &[png_fmt]));
        assert!(is_safe_hglobal_clipboard_format(CF_DIB_FMT, &[png_fmt]));
        assert!(is_safe_hglobal_clipboard_format(CF_HDROP_FMT, &[png_fmt]));
        assert!(is_safe_hglobal_clipboard_format(png_fmt, &[png_fmt]));
        assert!(!is_safe_hglobal_clipboard_format(gdi_bitmap, &[png_fmt]));
        assert!(!is_safe_hglobal_clipboard_format(enh_metafile, &[png_fmt]));

        assert!(can_append_backup_bytes(0, MAX_CLIPBOARD_BACKUP_BYTES));
        assert!(!can_append_backup_bytes(0, MAX_CLIPBOARD_BACKUP_BYTES + 1));
        assert!(!can_append_backup_bytes(1024, 0));
    }

    #[test]
    fn uia_ancestor_depth_and_probe_dedup_cover_deep_doms() {
        const { assert!(MAX_UIA_ANCESTOR_DEPTH >= 16) };
        assert_eq!(dedup_probe_points(&[]), Vec::<(i32, i32)>::new());
        assert_eq!(
            dedup_probe_points(&[(100, 200), (100, 200), (50, 120), (100, 200)]),
            vec![(100, 200), (50, 120)]
        );
    }
}
