//! Native Win32 UTF-16 (`CF_UNICODETEXT`) clipboard writer for `gliss-native`.

use gliss_core::ipc::GlissError;
use gliss_core::platform::extractor::copy_clean_text;

/// Copies clean plain UTF-16 text (`CF_UNICODETEXT`) to the Windows clipboard using
/// `OpenClipboard` / `EmptyClipboard` / `SetClipboardData` via `gliss-core`.
pub fn copy_text(text: &str) -> Result<(), GlissError> {
    copy_clean_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gliss_core::ipc::ErrorCode;

    #[test]
    fn empty_or_whitespace_text_is_rejected() {
        let err = copy_text("   \n\t  ").expect_err("whitespace copy must fail");
        assert_eq!(err.code, ErrorCode::EmptyInput);
    }
}
