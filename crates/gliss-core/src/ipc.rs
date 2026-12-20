//! Backward-compatible IPC facade re-exporting typed errors, wire DTOs, autostart helpers,
//! and shared application state.
//!
//! Wire types use camelCase keys and mirror `src/lib/types.ts`.

pub use crate::error::{require_text, DomainError, ErrorCode, GlissError};
pub use crate::models::{
    DateBucket, DueReviewPayload, EntryKindFilter, ImportWordbookResult, InspectWordResponse,
    LexiconInfo, MasteryFilter, OcrLanguageInfo, ProviderModelInfo, ProviderModelsResult,
    ProviderTestResult, ReviewRating, StudyPulse, TranslateRequest, TranslateResponse, WordEntry,
    WordbookFilter, WordbookPayload, MAX_TRANSLATE_CHARS,
};
pub use crate::platform::autostart::{
    format_autostart_command, sync_open_at_login_registry, RUN_REGISTRY_SUBKEY,
    RUN_REGISTRY_VALUE_NAME,
};
pub use crate::state::{AppState, PlatformBridge};
