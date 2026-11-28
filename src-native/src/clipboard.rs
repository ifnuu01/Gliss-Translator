//! Native Win32 UTF-16 (`CF_UNICODETEXT`) clipboard writer for `glossa-native`.

use glossa_core::ipc::GlossaError;
use glossa_core::platform::extractor::copy_clean_text;

/// Copies clean plain UTF-16 text (`CF_UNICODETEXT`) to the Windows clipboard using
/// `OpenClipboard` / `EmptyClipboard` / `SetClipboardData` via `glossa-core`.
pub fn copy_text(text: &str) -> Result<(), GlossaError> {
    copy_clean_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glossa_core::ipc::ErrorCode;

    #[test]
    fn empty_or_whitespace_text_is_rejected() {
        let err = copy_text("   \n\t  ").expect_err("whitespace copy must fail");
        assert_eq!(err.code, ErrorCode::EmptyInput);
    }
}
