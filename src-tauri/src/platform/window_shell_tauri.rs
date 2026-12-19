//! Tauri-specific WebView2 shell helpers (`apply_dwm_to_webview_window`, `try_suspend_webview`,
//! and `resume_webview`).

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::{GUID, HRESULT};
use windows::Win32::Foundation::{BOOL, E_NOINTERFACE, HWND, S_OK};

use gliss_core::ipc::{ErrorCode, GlissError};
use gliss_core::platform::window_shell::{apply_dwm_window_shell, DwmShellStyle};

/// Applies Windows 11 DWM shell styling and transparent WebView2 surface color to a Tauri
/// `WebviewWindow`.
pub fn apply_dwm_to_webview_window(
    window: &tauri::WebviewWindow,
    style: DwmShellStyle,
) -> Result<(), GlissError> {
    // Ensure the underlying WebView2 surface stays RGBA(0, 0, 0, 0) behind the rounded CSS shell.
    let _ = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
    let raw_hwnd = window.hwnd().map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("Failed to read HWND from Tauri window: {err}"),
        )
    })?;
    apply_dwm_window_shell(HWND(raw_hwnd.0), style)
}

// -------------------------------------------------------------------------------------------------
// Minimal COM bridge for ICoreWebView2_3::TrySuspend and Resume using `windows` 0.58 primitives.
//
// `tauri::WebviewWindow::with_webview` returns `webview2_com::ICoreWebView2Controller` from the
// transitive `webview2-com` crate. Calling `QueryInterface` directly with verified IIDs and vtable
// offsets avoids adding extra crates to `Cargo.toml` while preserving strict RAII COM ownership.
// -------------------------------------------------------------------------------------------------

/// IID of `IUnknown` (`00000000-0000-0000-C000-000000000046`).
const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
/// IID of `ICoreWebView2_3` (`A0D6DF20-3B92-416D-AA0C-437A9C727857`).
const IID_ICOREWEBVIEW2_3: GUID = GUID::from_u128(0xa0d6df20_3b92_416d_aa0c_437a9c727857);
/// IID of `ICoreWebView2TrySuspendCompletedHandler` (`00F206A7-9D17-4605-91F6-4E8E4DE192E3`).
const IID_TRY_SUSPEND_COMPLETED_HANDLER: GUID =
    GUID::from_u128(0x00f206a7_9d17_4605_91f6_4e8e4de192e3);

// Vtable layout verified against WebView2 SDK:
// - IUnknown: 3 slots (0..2)
// - ICoreWebView2: 58 slots (3..60)
// - ICoreWebView2_2: 7 slots (61..67)
// - ICoreWebView2_3::TrySuspend: slot 68
// - ICoreWebView2_3::Resume: slot 69
const IUNKNOWN_QI_SLOT: usize = 0;
const IUNKNOWN_RELEASE_SLOT: usize = 2;
const ICOREWEBVIEW2_3_TRY_SUSPEND_SLOT: usize = 68;
const ICOREWEBVIEW2_3_RESUME_SLOT: usize = 69;

type QueryInterfaceFn = unsafe extern "system" fn(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT;
type ReleaseFn = unsafe extern "system" fn(this: *mut c_void) -> u32;
type TrySuspendFn = unsafe extern "system" fn(this: *mut c_void, handler: *mut c_void) -> HRESULT;
type ResumeFn = unsafe extern "system" fn(this: *mut c_void) -> HRESULT;

/// RAII wrapper around a raw COM interface pointer that invokes `IUnknown::Release` on drop.
struct RawComGuard(*mut c_void);

impl RawComGuard {
    /// Queries an interface `iid` from a non-null COM object pointer.
    ///
    /// # Safety
    /// `unknown` must point to a valid COM object whose first field is a vtable pointer starting
    /// with `IUnknown`.
    unsafe fn query_interface(unknown: *mut c_void, iid: &GUID) -> Option<Self> {
        if unknown.is_null() {
            return None;
        }
        let vtbl = *(unknown as *const *const *const c_void);
        let qi: QueryInterfaceFn = std::mem::transmute(*vtbl.add(IUNKNOWN_QI_SLOT));
        let mut out: *mut c_void = std::ptr::null_mut();
        let hr = qi(unknown, iid as *const GUID, &mut out);
        if hr.is_ok() && !out.is_null() {
            Some(Self(out))
        } else {
            None
        }
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for RawComGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Owned COM reference obtained via `QueryInterface` is released exactly once.
            unsafe {
                let vtbl = *(self.0 as *const *const *const c_void);
                let release: ReleaseFn = std::mem::transmute(*vtbl.add(IUNKNOWN_RELEASE_SLOT));
                let _ = release(self.0);
            }
        }
    }
}

#[repr(C)]
struct TrySuspendHandlerVtbl {
    query_interface: unsafe extern "system" fn(
        this: *mut c_void,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT,
    add_ref: unsafe extern "system" fn(this: *mut c_void) -> u32,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    invoke: unsafe extern "system" fn(
        this: *mut c_void,
        error_code: HRESULT,
        is_successful: BOOL,
    ) -> HRESULT,
}

#[repr(C)]
struct TrySuspendHandlerObject {
    vtbl: &'static TrySuspendHandlerVtbl,
    ref_count: AtomicU32,
    callback: Option<Box<dyn FnOnce(bool) + Send + 'static>>,
}

static TRY_SUSPEND_HANDLER_VTBL: TrySuspendHandlerVtbl = TrySuspendHandlerVtbl {
    query_interface: handler_query_interface,
    add_ref: handler_add_ref,
    release: handler_release,
    invoke: handler_invoke,
};

unsafe extern "system" fn handler_query_interface(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_NOINTERFACE;
    }
    if riid.is_null() {
        *ppv = std::ptr::null_mut();
        return E_NOINTERFACE;
    }
    let requested = *riid;
    if requested == IID_IUNKNOWN || requested == IID_TRY_SUSPEND_COMPLETED_HANDLER {
        handler_add_ref(this);
        *ppv = this;
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn handler_add_ref(this: *mut c_void) -> u32 {
    let obj = &*(this as *const TrySuspendHandlerObject);
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn handler_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const TrySuspendHandlerObject);
    let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut TrySuspendHandlerObject));
    }
    prev.saturating_sub(1)
}

unsafe extern "system" fn handler_invoke(
    this: *mut c_void,
    error_code: HRESULT,
    is_successful: BOOL,
) -> HRESULT {
    let obj = &mut *(this as *mut TrySuspendHandlerObject);
    let succeeded = error_code.is_ok() && is_successful.as_bool();
    if !succeeded {
        tracing::warn!(
            hr = format_args!("{:#010x}", error_code.0 as u32),
            ok = is_successful.as_bool(),
            "WebView2 TrySuspend declined or busy; continuing active"
        );
    }
    if let Some(cb) = obj.callback.take() {
        cb(succeeded);
    }
    S_OK
}

impl TrySuspendHandlerObject {
    /// Allocates a ref-counted COM handler wrapped in `RawComGuard` (initial refcount = 1).
    fn new_guard(callback: Box<dyn FnOnce(bool) + Send + 'static>) -> RawComGuard {
        let boxed = Box::new(Self {
            vtbl: &TRY_SUSPEND_HANDLER_VTBL,
            ref_count: AtomicU32::new(1),
            callback: Some(callback),
        });
        RawComGuard(Box::into_raw(boxed).cast::<c_void>())
    }
}

/// Extracts the raw COM pointer from a `#[repr(transparent)]` COM interface wrapper returned by
/// `webview2-com`.
fn extract_transparent_com_ptr<T>(iface: &T) -> Option<*mut c_void> {
    if size_of::<T>() != size_of::<*mut c_void>() {
        return None;
    }
    // SAFETY: `ICoreWebView2` is `#[repr(transparent)]` over a single `NonNull<c_void>` pointer.
    let ptr = unsafe { *(iface as *const T as *const *mut c_void) };
    if ptr.is_null() {
        None
    } else {
        Some(ptr)
    }
}

/// Calls `ICoreWebView2_3::TrySuspend` on the Tauri window's WebView2 instance.
///
/// Failures (busy, visible, audio playing, or older runtime) are logged and reported via
/// `on_complete(false)` without blocking future wake-ups.
pub fn try_suspend_webview<F>(
    window: &tauri::WebviewWindow,
    on_complete: F,
) -> Result<(), GlissError>
where
    F: FnOnce(bool) + Send + 'static,
{
    window
        .with_webview(move |webview| {
            let controller = webview.controller();
            // WebView2 requires the controller to be non-visible before `TrySuspend` succeeds.
            // SAFETY: Standard WebView2 COM method called on the WebView UI thread.
            let _ = unsafe { controller.SetIsVisible(false) };

            // SAFETY: Standard WebView2 COM getter called on the WebView UI thread.
            let Ok(core_webview) = (unsafe { controller.CoreWebView2() }) else {
                on_complete(false);
                return;
            };

            let Some(raw_core) = extract_transparent_com_ptr(&core_webview) else {
                on_complete(false);
                return;
            };

            // SAFETY: `raw_core` is alive for the duration of `core_webview`; QI returns an owned
            // `ICoreWebView2_3` pointer managed by `RawComGuard`.
            let Some(webview3) =
                (unsafe { RawComGuard::query_interface(raw_core, &IID_ICOREWEBVIEW2_3) })
            else {
                on_complete(false);
                return;
            };

            let handler = TrySuspendHandlerObject::new_guard(Box::new(on_complete));
            // SAFETY: Slot 68 is `ICoreWebView2_3::TrySuspend(handler)`. WebView2 calls `AddRef`
            // on `handler` if it holds it asynchronously; `RawComGuard` releases our reference.
            let hr = unsafe {
                let vtbl = *(webview3.as_ptr() as *const *const *const c_void);
                let try_suspend: TrySuspendFn =
                    std::mem::transmute(*vtbl.add(ICOREWEBVIEW2_3_TRY_SUSPEND_SLOT));
                try_suspend(webview3.as_ptr(), handler.as_ptr())
            };

            if hr.is_err() {
                tracing::warn!(
                    hr = format_args!("{:#010x}", hr.0 as u32),
                    "WebView2 TrySuspend call failed; ignoring cleanly"
                );
                // If TrySuspend failed synchronously, invoke the completion callback if still held.
                // SAFETY: `handler` is our `TrySuspendHandlerObject` and still valid while guarded.
                unsafe {
                    let obj = &mut *(handler.as_ptr() as *mut TrySuspendHandlerObject);
                    if let Some(cb) = obj.callback.take() {
                        cb(false);
                    }
                }
            }
        })
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Platform,
                format!("with_webview(TrySuspend) dispatch failed: {err}"),
            )
        })
}

/// Resumes a suspended WebView2 instance immediately so wake-up is never blocked.
pub fn resume_webview(window: &tauri::WebviewWindow) -> Result<(), GlissError> {
    window
        .with_webview(|webview| {
            let controller = webview.controller();
            // SAFETY: Standard WebView2 COM method called on the WebView UI thread.
            let _ = unsafe { controller.SetIsVisible(true) };

            // SAFETY: Standard WebView2 COM getter called on the WebView UI thread.
            let Ok(core_webview) = (unsafe { controller.CoreWebView2() }) else {
                return;
            };

            let Some(raw_core) = extract_transparent_com_ptr(&core_webview) else {
                return;
            };

            // SAFETY: `raw_core` is valid for the scope of `core_webview`.
            if let Some(webview3) =
                unsafe { RawComGuard::query_interface(raw_core, &IID_ICOREWEBVIEW2_3) }
            {
                // SAFETY: Slot 69 is `ICoreWebView2_3::Resume()`.
                unsafe {
                    let vtbl = *(webview3.as_ptr() as *const *const *const c_void);
                    let resume: ResumeFn =
                        std::mem::transmute(*vtbl.add(ICOREWEBVIEW2_3_RESUME_SLOT));
                    let _ = resume(webview3.as_ptr());
                }
            }
        })
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Platform,
                format!("with_webview(Resume) dispatch failed: {err}"),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn com_try_suspend_handler_invokes_callback_and_releases_cleanly() {
        let observed = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&observed);
        let guard = TrySuspendHandlerObject::new_guard(Box::new(move |ok| {
            sink.lock().expect("lock").push(ok);
        }));

        // SAFETY: Invoking our own COM vtable entries on a valid heap-allocated handler.
        unsafe {
            let mut queried: *mut c_void = std::ptr::null_mut();
            let hr = handler_query_interface(
                guard.as_ptr(),
                &IID_TRY_SUSPEND_COMPLETED_HANDLER,
                &mut queried,
            );
            assert_eq!(hr, S_OK);
            assert_eq!(queried, guard.as_ptr());

            let invoke_hr = handler_invoke(queried, S_OK, BOOL(1));
            assert_eq!(invoke_hr, S_OK);
            assert_eq!(handler_release(queried), 1);
        }
        drop(guard);

        assert_eq!(*observed.lock().expect("lock"), vec![true]);
    }
}
