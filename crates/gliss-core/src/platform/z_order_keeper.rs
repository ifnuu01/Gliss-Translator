//! Out-of-context `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` topmost guard for the Edge Dock.
//!
//! Re-asserts `HWND_TOPMOST` with `SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE` whenever another
//! desktop window gains foreground focus, ensuring maximized applications never cover the dock.
//! Strictly avoids `WH_MOUSE_LL`, `WH_KEYBOARD_LL`, and foreground process-name inspection.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, SetWindowPos, EVENT_SYSTEM_FOREGROUND, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

use crate::ipc::{ErrorCode, GlissError};

/// Global registry of topmost target HWNDs watched by active `ZOrderKeeper` instances.
///
/// `SetWinEventHook` callbacks cannot receive a user-data pointer, so raw `isize` handle values
/// are stored here and removed automatically when their owning `ZOrderKeeper` is dropped.
fn tracked_hwnds() -> &'static Mutex<Vec<isize>> {
    static REGISTRY: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

fn lock_registry(registry: &Mutex<Vec<isize>>) -> MutexGuard<'_, Vec<isize>> {
    registry.lock().unwrap_or_else(PoisonError::into_inner)
}

fn register_hwnd(registry: &Mutex<Vec<isize>>, raw_hwnd: isize) {
    if raw_hwnd == 0 {
        return;
    }
    let mut guard = lock_registry(registry);
    if !guard.contains(&raw_hwnd) {
        guard.push(raw_hwnd);
    }
}

fn unregister_hwnd(registry: &Mutex<Vec<isize>>, raw_hwnd: isize) {
    let mut guard = lock_registry(registry);
    guard.retain(|&entry| entry != raw_hwnd);
}

/// Pure predicate deciding whether a WinEvent notification should trigger a topmost re-assertion.
pub fn should_reassert_topmost(event: u32, target_hwnd: isize, foreground_hwnd: isize) -> bool {
    if event != EVENT_SYSTEM_FOREGROUND {
        return false;
    }
    if target_hwnd == 0 {
        return false;
    }
    target_hwnd != foreground_hwnd
}

/// Re-asserts `HWND_TOPMOST` on `hwnd` without moving, resizing, or activating it.
pub fn reassert_topmost(hwnd: HWND) -> Result<(), GlissError> {
    if hwnd.0.is_null() {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "Cannot re-assert topmost z-order on a null window handle.",
        ));
    }

    // SAFETY: Caller passes a Win32 HWND; `IsWindow` validates it before `SetWindowPos`.
    let valid = unsafe { IsWindow(hwnd).as_bool() };
    if !valid {
        return Err(GlissError::new(
            ErrorCode::Platform,
            "Cannot re-assert topmost z-order on a destroyed window handle.",
        ));
    }

    // SAFETY: Validated HWND with non-activating topmost flags; no state is mutated outside Win32.
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    }
    .map_err(|err| {
        GlissError::new(
            ErrorCode::Platform,
            format!("SetWindowPos(HWND_TOPMOST) failed: {err}"),
        )
    })
}

/// RAII wrapper that guarantees `UnhookWinEvent` runs on drop.
struct WinEventHookGuard(HWINEVENTHOOK);

impl Drop for WinEventHookGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Hook handle was created by `SetWinEventHook` and is unhooked once here.
            unsafe {
                let _ = UnhookWinEvent(self.0);
            }
        }
    }
}

/// Out-of-context foreground monitor that keeps the Edge Dock layered window topmost.
///
/// Dropping `ZOrderKeeper` immediately unhooks `EVENT_SYSTEM_FOREGROUND` and removes the window
/// handle from the active registry.
pub struct ZOrderKeeper {
    dock_hwnd_raw: isize,
    _hook: WinEventHookGuard,
}

impl ZOrderKeeper {
    /// Installs an out-of-context `EVENT_SYSTEM_FOREGROUND` hook for `dock_hwnd`.
    pub fn start(dock_hwnd: HWND) -> Result<Self, GlissError> {
        if dock_hwnd.0.is_null() {
            return Err(GlissError::new(
                ErrorCode::Platform,
                "ZOrderKeeper requires a non-null dock window handle.",
            ));
        }

        let dock_hwnd_raw = dock_hwnd.0 as isize;
        register_hwnd(tracked_hwnds(), dock_hwnd_raw);

        // SAFETY: Out-of-context hook invokes our extern "system" callback on the installing thread's
        // message loop without injecting into external processes.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };

        if hook.is_invalid() {
            unregister_hwnd(tracked_hwnds(), dock_hwnd_raw);
            return Err(GlissError::new(
                ErrorCode::Platform,
                "SetWinEventHook(EVENT_SYSTEM_FOREGROUND) returned a null hook handle.",
            ));
        }

        Ok(Self {
            dock_hwnd_raw,
            _hook: WinEventHookGuard(hook),
        })
    }

    /// Returns the tracked dock window handle.
    pub fn dock_hwnd(&self) -> HWND {
        HWND(self.dock_hwnd_raw as *mut c_void)
    }

    /// Manually re-asserts topmost z-order for the tracked dock window.
    pub fn assert_now(&self) -> Result<(), GlissError> {
        reassert_topmost(self.dock_hwnd())
    }
}

impl Drop for ZOrderKeeper {
    fn drop(&mut self) {
        unregister_hwnd(tracked_hwnds(), self.dock_hwnd_raw);
    }
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND {
        return;
    }

    let foreground_raw = hwnd.0 as isize;
    let targets: Vec<isize> = {
        let guard = lock_registry(tracked_hwnds());
        guard.clone()
    };

    for target_raw in targets {
        if !should_reassert_topmost(event, target_raw, foreground_raw) {
            continue;
        }
        let target = HWND(target_raw as *mut c_void);
        if IsWindow(target).as_bool() {
            let _ = SetWindowPos(
                target,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasserts_on_external_foreground_transition() {
        assert!(should_reassert_topmost(
            EVENT_SYSTEM_FOREGROUND,
            0x1000,
            0x2000
        ));
        assert!(should_reassert_topmost(EVENT_SYSTEM_FOREGROUND, 0x1000, 0));
    }

    #[test]
    fn suppresses_reassert_for_self_null_or_other_events() {
        assert!(!should_reassert_topmost(EVENT_SYSTEM_FOREGROUND, 0, 0x2000));
        assert!(!should_reassert_topmost(
            EVENT_SYSTEM_FOREGROUND,
            0x1000,
            0x1000
        ));
        assert!(!should_reassert_topmost(
            EVENT_SYSTEM_FOREGROUND + 1,
            0x1000,
            0x2000
        ));
    }

    #[test]
    fn registry_deduplicates_and_cleans_up_handles() {
        let registry = Mutex::new(Vec::new());
        register_hwnd(&registry, 0);
        register_hwnd(&registry, 101);
        register_hwnd(&registry, 101);
        register_hwnd(&registry, 202);
        assert_eq!(*lock_registry(&registry), vec![101, 202]);

        unregister_hwnd(&registry, 101);
        assert_eq!(*lock_registry(&registry), vec![202]);
    }

    #[test]
    fn start_rejects_null_hwnd() {
        let err = ZOrderKeeper::start(HWND(std::ptr::null_mut()))
            .err()
            .expect("null HWND must fail");
        assert_eq!(err.code, ErrorCode::Platform);
    }

    #[test]
    fn reassert_topmost_rejects_null_hwnd() {
        let err = reassert_topmost(HWND(std::ptr::null_mut())).expect_err("null HWND must fail");
        assert_eq!(err.code, ErrorCode::Platform);
    }
}
