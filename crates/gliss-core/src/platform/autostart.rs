//! Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` autostart registry helpers.

use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

use crate::error::{ErrorCode, GlissError};

/// Windows Run registry subkey under `HKEY_CURRENT_USER` for `Open at Login`.
pub const RUN_REGISTRY_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Windows Run registry value name for Gliss autostart.
pub const RUN_REGISTRY_VALUE_NAME: &str = "Gliss";

/// Formats a quoted Windows Run registry command for `exe_path`.
pub fn format_autostart_command(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    let sanitized = raw.trim().trim_matches('"');
    format!("\"{sanitized}\"")
}

fn to_utf16_nul(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closes a registry handle opened by `RegCreateKeyExW`.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

/// Synchronizes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Gliss` for `Open at Login`.
pub fn sync_open_at_login_registry(
    enabled: bool,
    exe_override: Option<&Path>,
) -> Result<(), GlissError> {
    let subkey = to_utf16_nul(RUN_REGISTRY_SUBKEY);
    let value_name = to_utf16_nul(RUN_REGISTRY_VALUE_NAME);
    let mut hkey = HKEY::default();

    // SAFETY: Creates or opens HKCU Run key with write permission for the current user only.
    let open_status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if open_status != ERROR_SUCCESS {
        return Err(GlissError::new(
            ErrorCode::Platform,
            format!(
                "Failed to open Windows startup registry key (error {}).",
                open_status.0
            ),
        ));
    }
    let key_guard = OwnedRegKey(hkey);

    if enabled {
        let exe_path = match exe_override {
            Some(p) => p.to_path_buf(),
            None => std::env::current_exe().map_err(|err| {
                GlissError::new(
                    ErrorCode::Platform,
                    format!("Failed to resolve Gliss executable path: {err}"),
                )
            })?,
        };
        let command = format_autostart_command(&exe_path);
        let wide = to_utf16_nul(&command);
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 slice; byte length is `wide.len() * 2`.
        let byte_slice = unsafe {
            std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * size_of::<u16>())
        };
        // SAFETY: Writes REG_SZ value to the opened HKCU Run handle.
        let set_status = unsafe {
            RegSetValueExW(
                key_guard.0,
                PCWSTR(value_name.as_ptr()),
                0,
                REG_SZ,
                Some(byte_slice),
            )
        };
        if set_status != ERROR_SUCCESS {
            return Err(GlissError::new(
                ErrorCode::Platform,
                format!(
                    "Failed to register Gliss Open at Login entry (error {}).",
                    set_status.0
                ),
            ));
        }
    } else {
        // SAFETY: Removes Gliss value from HKCU Run; missing entry is treated as success.
        let del_status = unsafe { RegDeleteValueW(key_guard.0, PCWSTR(value_name.as_ptr())) };
        if del_status != ERROR_SUCCESS && del_status != ERROR_FILE_NOT_FOUND {
            return Err(GlissError::new(
                ErrorCode::Platform,
                format!(
                    "Failed to remove Gliss Open at Login entry (error {}).",
                    del_status.0
                ),
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn autostart_command_quotes_executable_path_cleanly() {
        let path = PathBuf::from(r"C:\Users\rivol\AppData\Local\Gliss\gliss.exe");
        assert_eq!(
            format_autostart_command(&path),
            r#""C:\Users\rivol\AppData\Local\Gliss\gliss.exe""#
        );
        let already_quoted = PathBuf::from(r#""C:\Program Files\Gliss\gliss.exe""#);
        assert_eq!(
            format_autostart_command(&already_quoted),
            r#""C:\Program Files\Gliss\gliss.exe""#
        );
    }
}
