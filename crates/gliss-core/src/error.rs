//! Domain error types preserving `#[source]` chains and wire serialization for `src/lib/types.ts`.

use std::error::Error as StdError;

use serde::{Deserialize, Serialize};

use crate::config::{ConfigError, ShortcutError};

/// Mirrors `GlissErrorCode` in `src/lib/types.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    EmptyInput,
    InvalidInput,
    Cancelled,
    ElevatedWindowRestricted,
    NotFound,
    Network,
    Database,
    Config,
    Platform,
    OcrCancelled,
    Internal,
}

/// Typed internal domain error that keeps `#[source]` cause chains intact before converting to
/// the boundary wire shape [`GlissError`].
#[derive(Debug, thiserror::Error)]
pub enum DomainError {
    #[error("{0}")]
    EmptyInput(String),
    #[error("{0}")]
    InvalidInput(String),
    #[error(transparent)]
    Shortcut(#[from] ShortcutError),
    #[error("{0}")]
    Cancelled(String),
    #[error("{0}")]
    ElevatedWindowRestricted(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{message}")]
    Network {
        message: String,
        #[source]
        source: Option<Box<dyn StdError + Send + Sync>>,
    },
    #[error("{message}")]
    Database {
        message: String,
        #[source]
        source: Option<rusqlite::Error>,
    },
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("{message}")]
    Platform {
        message: String,
        #[source]
        source: Option<Box<dyn StdError + Send + Sync>>,
    },
    #[error("{0}")]
    OcrCancelled(String),
    #[error("{message}")]
    Internal {
        message: String,
        #[source]
        source: Option<Box<dyn StdError + Send + Sync>>,
    },
}

impl DomainError {
    /// Exhaustively maps every domain variant to its frontend [`ErrorCode`] without wildcards.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::EmptyInput(_) => ErrorCode::EmptyInput,
            Self::InvalidInput(_) | Self::Shortcut(_) => ErrorCode::InvalidInput,
            Self::Cancelled(_) => ErrorCode::Cancelled,
            Self::ElevatedWindowRestricted(_) => ErrorCode::ElevatedWindowRestricted,
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::Network { .. } => ErrorCode::Network,
            Self::Database { .. } => ErrorCode::Database,
            Self::Config(_) => ErrorCode::Config,
            Self::Platform { .. } => ErrorCode::Platform,
            Self::OcrCancelled(_) => ErrorCode::OcrCancelled,
            Self::Internal { .. } => ErrorCode::Internal,
        }
    }
}

impl From<rusqlite::Error> for DomainError {
    fn from(source: rusqlite::Error) -> Self {
        Self::Database {
            message: source.to_string(),
            source: Some(source),
        }
    }
}

/// Serialized as `{ "code": "...", "message": "..." }`, the shape `normalizeGlissError` accepts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct GlissError {
    pub code: ErrorCode,
    pub message: String,
}

impl GlissError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<DomainError> for GlissError {
    fn from(err: DomainError) -> Self {
        let code = err.code();
        Self::new(code, err.to_string())
    }
}

impl From<ConfigError> for GlissError {
    fn from(err: ConfigError) -> Self {
        DomainError::from(err).into()
    }
}

impl From<ShortcutError> for GlissError {
    fn from(err: ShortcutError) -> Self {
        DomainError::from(err).into()
    }
}

/// Validates that `value` is non-empty after trimming whitespace.
pub fn require_text(value: &str, what: &str) -> Result<(), GlissError> {
    if value.trim().is_empty() {
        return Err(DomainError::EmptyInput(format!("{what} cannot be empty.")).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io;

    #[test]
    fn error_serializes_to_frontend_shape() {
        let err = GlissError::new(ErrorCode::ElevatedWindowRestricted, "Run Snap OCR instead.");
        assert_eq!(
            serde_json::to_value(&err).expect("serialize"),
            json!({ "code": "ELEVATED_WINDOW_RESTRICTED", "message": "Run Snap OCR instead." })
        );
        assert_eq!(err.to_string(), "Run Snap OCR instead.");
    }

    #[test]
    fn every_frontend_error_code_is_known() {
        let ts_codes = [
            "EMPTY_INPUT",
            "INVALID_INPUT",
            "CANCELLED",
            "ELEVATED_WINDOW_RESTRICTED",
            "NOT_FOUND",
            "NETWORK",
            "DATABASE",
            "CONFIG",
            "PLATFORM",
            "OCR_CANCELLED",
            "INTERNAL",
        ];
        for code in ts_codes {
            let parsed: ErrorCode = serde_json::from_value(json!(code)).expect(code);
            assert_eq!(
                serde_json::to_value(parsed).expect("serialize"),
                json!(code)
            );
        }
    }

    #[test]
    fn domain_error_preserves_source_chains() {
        let cfg_err = ConfigError::Io {
            path: std::path::PathBuf::from("config.json"),
            source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
        };
        let wrapped_cfg = DomainError::from(cfg_err);
        assert!(wrapped_cfg.source().is_some());
        assert_eq!(wrapped_cfg.code(), ErrorCode::Config);

        let wrapped_db = DomainError::from(rusqlite::Error::QueryReturnedNoRows);
        assert!(wrapped_db.source().is_some());
        assert_eq!(wrapped_db.code(), ErrorCode::Database);

        let wrapped_net = DomainError::Network {
            message: "request timed out".to_owned(),
            source: Some(Box::new(io::Error::new(io::ErrorKind::TimedOut, "timeout"))),
        };
        assert!(wrapped_net.source().is_some());
        assert_eq!(wrapped_net.code(), ErrorCode::Network);

        let wrapped_platform = DomainError::Platform {
            message: "win32 failed".to_owned(),
            source: Some(Box::new(io::Error::other("hresult"))),
        };
        assert!(wrapped_platform.source().is_some());
        assert_eq!(wrapped_platform.code(), ErrorCode::Platform);

        let wrapped_internal = DomainError::Internal {
            message: "join failed".to_owned(),
            source: Some(Box::new(io::Error::other("panic"))),
        };
        assert!(wrapped_internal.source().is_some());
        assert_eq!(wrapped_internal.code(), ErrorCode::Internal);
    }

    #[test]
    fn domain_error_maps_all_error_codes_exhaustively_to_wire_shape() {
        let cases = [
            (DomainError::EmptyInput("empty".to_owned()), "EMPTY_INPUT"),
            (
                DomainError::InvalidInput("invalid".to_owned()),
                "INVALID_INPUT",
            ),
            (
                DomainError::Shortcut(ShortcutError::DuplicateBinding),
                "INVALID_INPUT",
            ),
            (DomainError::Cancelled("cancelled".to_owned()), "CANCELLED"),
            (
                DomainError::ElevatedWindowRestricted("elevated".to_owned()),
                "ELEVATED_WINDOW_RESTRICTED",
            ),
            (DomainError::NotFound("missing".to_owned()), "NOT_FOUND"),
            (
                DomainError::Network {
                    message: "net".to_owned(),
                    source: None,
                },
                "NETWORK",
            ),
            (
                DomainError::Database {
                    message: "db".to_owned(),
                    source: None,
                },
                "DATABASE",
            ),
            (DomainError::Config(ConfigError::MissingAppData), "CONFIG"),
            (
                DomainError::Platform {
                    message: "plat".to_owned(),
                    source: None,
                },
                "PLATFORM",
            ),
            (DomainError::OcrCancelled("ocr".to_owned()), "OCR_CANCELLED"),
            (
                DomainError::Internal {
                    message: "internal".to_owned(),
                    source: None,
                },
                "INTERNAL",
            ),
        ];

        for (err, expected_code) in cases {
            let expected_msg = err.to_string();
            let wire = GlissError::from(err);
            assert_eq!(
                serde_json::to_value(&wire).expect("serialize wire error"),
                json!({ "code": expected_code, "message": expected_msg })
            );
        }
    }

    #[test]
    fn shortcut_error_converts_to_invalid_input_preserving_message() {
        let err = ShortcutError::MissingModifier {
            spec: "Q".to_owned(),
        };
        let wire = GlissError::from(err);
        assert_eq!(wire.code, ErrorCode::InvalidInput);
        assert_eq!(
            wire.message,
            "Shortcut 'Q' must include at least one modifier key (Ctrl, Alt, Shift, or Win)."
        );
    }
}
