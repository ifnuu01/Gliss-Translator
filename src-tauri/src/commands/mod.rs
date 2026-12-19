//! Thin Tauri IPC command layer split by domain.
//!
//! All blocking I/O (SQLite, config file, Win32 registry, clipboard, OCR, keyring)
//! runs via [`run_blocking`] on Tauri's blocking thread pool so the main UI thread
//! and async worker threads stay responsive.

pub mod config;
pub mod translate;
pub mod window;
pub mod wordbook;

use gliss_core::ipc::{ErrorCode, GlissError};

/// Executes a fallible blocking operation on Tauri's blocking thread pool,
/// mapping join errors (e.g. panics or cancellation) into [`ErrorCode::Internal`].
pub(crate) async fn run_blocking<F, T>(task_name: &'static str, f: F) -> Result<T, GlissError>
where
    F: FnOnce() -> Result<T, GlissError> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|err| {
            tracing::error!(task = task_name, error = %err, "Blocking command task failed to join");
            GlissError::new(
                ErrorCode::Internal,
                format!("Background task '{task_name}' failed: {err}"),
            )
        })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_blocking_propagates_ok_err_and_join_panic() {
        let ok_res = tauri::async_runtime::block_on(run_blocking("test_ok", || Ok(42)));
        assert_eq!(ok_res, Ok(42));

        let err_res: Result<(), GlissError> =
            tauri::async_runtime::block_on(run_blocking("test_err", || {
                Err(GlissError::new(ErrorCode::InvalidInput, "bad input"))
            }));
        assert_eq!(
            err_res,
            Err(GlissError::new(ErrorCode::InvalidInput, "bad input"))
        );

        let panic_res: Result<(), GlissError> =
            tauri::async_runtime::block_on(run_blocking("test_panic", || {
                panic!("simulated blocking panic")
            }));
        let err = panic_res.expect_err("panicking task should map to Internal error");
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(err.message.contains("test_panic"));
    }
}
