//! Typed Tauri IPC surface shared with `src/lib/ipc.ts`.
//!
//! Wire types use camelCase keys and mirror `src/lib/types.ts`. Tauri maps snake_case command
//! arguments to camelCase keys (`req_id` is sent as `reqId`).
//!
//! Config and edge dock commands are fully backed by [`ConfigStore`]. Translation, wordbook,
//! clipboard, and OCR commands validate their input and then return a typed `INTERNAL` error until
//! the owning modules are wired in TKT-742-08 (translator: TKT-742-02, wordbook: TKT-742-03,
//! platform: TKT-742-04, TKT-742-05, TKT-742-08).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::config::{
    AppConfig, ConfigError, ConfigStore, Direction, EdgeDockConfig, LoadOutcome, ReplyTone,
    CONFIG_DIR_NAME, CONFIG_FILE_NAME,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordbookFilter {
    All,
    Today,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateBucket {
    Today,
    Yesterday,
    Earlier,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateRequest {
    pub req_id: u64,
    pub text: String,
    pub direction: Direction,
    pub tech_safe: bool,
    pub tone: ReplyTone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResponse {
    pub req_id: u64,
    pub translated_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_direction: Option<Direction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phonetic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of_speech: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordEntry {
    pub id: i64,
    pub term: String,
    pub phonetic: String,
    pub pos: String,
    pub meaning: String,
    pub group: DateBucket,
    pub date_label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordbookPayload {
    pub items: Vec<WordEntry>,
    pub total_count: u64,
}

/// Mirrors `GlossaErrorCode` in `src/lib/types.ts`.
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

/// Serialized as `{ "code": "...", "message": "..." }`, the shape `normalizeGlossaError` accepts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct GlossaError {
    pub code: ErrorCode,
    pub message: String,
}

impl GlossaError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn not_available(feature: &str) -> Self {
        Self::new(
            ErrorCode::Internal,
            format!("{feature} is not available in this build yet."),
        )
    }
}

impl From<ConfigError> for GlossaError {
    fn from(err: ConfigError) -> Self {
        Self::new(ErrorCode::Config, err.to_string())
    }
}

fn require_text(value: &str, what: &str) -> Result<(), GlossaError> {
    if value.trim().is_empty() {
        return Err(GlossaError::new(
            ErrorCode::EmptyInput,
            format!("{what} cannot be empty."),
        ));
    }
    Ok(())
}

/// Process-wide state managed by Tauri.
pub struct AppState {
    store: ConfigStore,
    config: Mutex<AppConfig>,
    pinned: AtomicBool,
}

impl AppState {
    pub fn new(store: ConfigStore, initial: AppConfig) -> Self {
        Self {
            store,
            config: Mutex::new(initial),
            pinned: AtomicBool::new(false),
        }
    }

    /// Loads `%APPDATA%\Glossa\config.json`, falling back to defaults on any failure so the app
    /// always starts.
    pub fn from_env() -> Self {
        let store = ConfigStore::from_env().unwrap_or_else(|err| {
            eprintln!("Glossa: {err}; using a temporary config location");
            ConfigStore::new(
                std::env::temp_dir()
                    .join(CONFIG_DIR_NAME)
                    .join(CONFIG_FILE_NAME),
            )
        });
        Self::load(store)
    }

    pub fn load(store: ConfigStore) -> Self {
        let initial = match store.load() {
            Ok(LoadOutcome::RecoveredFromCorrupt(cfg)) => {
                eprintln!(
                    "Glossa: {} was unreadable; moved it to {} and loaded defaults",
                    store.path().display(),
                    store.corrupt_backup_path().display()
                );
                cfg
            }
            Ok(outcome) => outcome.into_config(),
            Err(err) => {
                eprintln!("Glossa: {err}; loading defaults");
                AppConfig::default()
            }
        };
        Self::new(store, initial)
    }

    fn lock_config(&self) -> MutexGuard<'_, AppConfig> {
        self.config.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn config_snapshot(&self) -> AppConfig {
        self.lock_config().clone()
    }

    /// Persists first, then updates memory, holding the lock so concurrent saves never interleave
    /// on the shared `.tmp` file.
    pub fn replace_config(&self, next: &AppConfig) -> Result<AppConfig, GlossaError> {
        let mut guard = self.lock_config();
        let saved = self.store.save(next)?;
        *guard = saved.clone();
        Ok(saved)
    }

    pub fn update_edge_dock(&self, dock: &EdgeDockConfig) -> Result<EdgeDockConfig, GlossaError> {
        let mut guard = self.lock_config();
        let next = AppConfig {
            edge_dock: dock.clone(),
            ..guard.clone()
        };
        let saved = self.store.save(&next)?;
        *guard = saved;
        Ok(guard.edge_dock.clone())
    }

    pub fn set_pinned(&self, pinned: bool) {
        self.pinned.store(pinned, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn translate_text(req: TranslateRequest) -> Result<TranslateResponse, GlossaError> {
    require_text(&req.text, "Text to translate")?;
    Err(GlossaError::not_available("Translation"))
}

#[tauri::command]
pub fn cancel_translation(req_id: u64) {
    // The cancellation registry lives in the translator module; nothing is in flight yet.
    let _ = req_id;
}

#[tauri::command]
pub fn copy_clean_text(text: String) -> Result<(), GlossaError> {
    require_text(&text, "Text to copy")?;
    Err(GlossaError::not_available("Clipboard copy"))
}

#[tauri::command]
pub fn save_word(
    term: String,
    meaning: String,
    phonetic: Option<String>,
    pos: Option<String>,
) -> Result<WordEntry, GlossaError> {
    require_text(&term, "Word")?;
    let _ = (meaning, phonetic, pos);
    Err(GlossaError::not_available("Wordbook"))
}

#[tauri::command]
pub fn query_wordbook(query: String, filter: WordbookFilter) -> Result<WordbookPayload, GlossaError> {
    let _ = (query, filter);
    Err(GlossaError::not_available("Wordbook"))
}

#[tauri::command]
pub fn delete_word(id: i64) -> Result<(), GlossaError> {
    if id <= 0 {
        return Err(GlossaError::new(
            ErrorCode::InvalidInput,
            format!("Word id {id} is not valid."),
        ));
    }
    Err(GlossaError::not_available("Wordbook"))
}

#[tauri::command]
pub fn get_edge_dock_state(state: State<'_, AppState>) -> EdgeDockConfig {
    state.config_snapshot().edge_dock
}

#[tauri::command]
pub fn set_edge_dock_state(
    state: State<'_, AppState>,
    cfg: EdgeDockConfig,
) -> Result<(), GlossaError> {
    state.update_edge_dock(&cfg).map(|_| ())
}

#[tauri::command]
pub fn set_window_pinned(state: State<'_, AppState>, pinned: bool) {
    state.set_pinned(pinned);
}

#[tauri::command]
pub fn minimize_to_edge_dock() {
    // Window hiding and dock handoff land with the platform window shell.
}

#[tauri::command]
pub fn trigger_snap_ocr() -> Result<String, GlossaError> {
    Err(GlossaError::not_available("Snap OCR"))
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config_snapshot()
}

#[tauri::command]
pub fn save_config(state: State<'_, AppState>, config: AppConfig) -> Result<AppConfig, GlossaError> {
    state.replace_config(&config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DockSide, ThemeMode, DOCK_Y_RATIO_MAX};
    use serde_json::json;

    fn temp_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ConfigStore::new(dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME));
        let state = AppState::load(store);
        (dir, state)
    }

    fn sample_request(text: &str) -> TranslateRequest {
        TranslateRequest {
            req_id: 7,
            text: text.to_owned(),
            direction: Direction::EnId,
            tech_safe: true,
            tone: ReplyTone::Casual,
        }
    }

    #[test]
    fn error_serializes_to_frontend_shape() {
        let err = GlossaError::new(ErrorCode::ElevatedWindowRestricted, "Run Snap OCR instead.");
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
            assert_eq!(serde_json::to_value(parsed).expect("serialize"), json!(code));
        }
    }

    #[test]
    fn translate_request_parses_frontend_payload() {
        let req: TranslateRequest = serde_json::from_value(json!({
            "reqId": 42,
            "text": "retry handler",
            "direction": "id-en",
            "techSafe": false,
            "tone": "formal"
        }))
        .expect("parse");
        assert_eq!(req.req_id, 42);
        assert_eq!(req.direction, Direction::IdEn);
        assert!(!req.tech_safe);
        assert_eq!(req.tone, ReplyTone::Formal);
    }

    #[test]
    fn translate_response_omits_absent_optionals() {
        let resp = TranslateResponse {
            req_id: 1,
            translated_text: "halo".to_owned(),
            detected_direction: None,
            phonetic: Some("/həˈloʊ/".to_owned()),
            part_of_speech: None,
        };
        assert_eq!(
            serde_json::to_value(&resp).expect("serialize"),
            json!({ "reqId": 1, "translatedText": "halo", "phonetic": "/həˈloʊ/" })
        );
    }

    #[test]
    fn wordbook_payload_matches_frontend_shape() {
        let payload = WordbookPayload {
            items: vec![WordEntry {
                id: 3,
                term: "caveat".to_owned(),
                phonetic: "/ˈkæv.i.æt/".to_owned(),
                pos: "noun".to_owned(),
                meaning: "Catatan peringatan.".to_owned(),
                group: DateBucket::Yesterday,
                date_label: "Yesterday".to_owned(),
            }],
            total_count: 1,
        };
        let value = serde_json::to_value(&payload).expect("serialize");
        assert_eq!(value["totalCount"], 1);
        assert_eq!(value["items"][0]["group"], "Yesterday");
        assert_eq!(value["items"][0]["dateLabel"], "Yesterday");
    }

    #[test]
    fn wordbook_filter_accepts_only_known_values() {
        let all: WordbookFilter = serde_json::from_value(json!("all")).expect("all");
        let today: WordbookFilter = serde_json::from_value(json!("today")).expect("today");
        assert_eq!((all, today), (WordbookFilter::All, WordbookFilter::Today));
        assert!(serde_json::from_value::<WordbookFilter>(json!("week")).is_err());
    }

    #[test]
    fn stubs_reject_empty_input_before_reporting_unavailable() {
        assert_eq!(
            translate_text(sample_request("   ")).map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            translate_text(sample_request("hello")).map_err(|e| e.code),
            Err(ErrorCode::Internal)
        );
        assert_eq!(
            copy_clean_text(String::new()).map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            save_word(" ".to_owned(), "arti".to_owned(), None, None).map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            delete_word(0).map_err(|e| e.code),
            Err(ErrorCode::InvalidInput)
        );
        assert_eq!(
            query_wordbook(String::new(), WordbookFilter::All).map_err(|e| e.code),
            Err(ErrorCode::Internal)
        );
        assert_eq!(
            trigger_snap_ocr().map_err(|e| e.code),
            Err(ErrorCode::Internal)
        );
        cancel_translation(7);
        minimize_to_edge_dock();
    }

    #[test]
    fn config_starts_from_defaults_and_persists_saves() {
        let (_dir, state) = temp_state();
        assert_eq!(state.config_snapshot(), AppConfig::default());

        let mut next = AppConfig::default();
        next.theme = ThemeMode::Light;
        next.open_at_login = true;
        let saved = state.replace_config(&next).expect("save");
        assert_eq!(saved, next);
        assert_eq!(state.config_snapshot(), next);

        let reloaded = AppState::load(state.store.clone());
        assert_eq!(reloaded.config_snapshot(), next);
    }

    #[test]
    fn edge_dock_update_clamps_and_keeps_other_settings() {
        let (_dir, state) = temp_state();
        let mut base = AppConfig::default();
        base.tech_safe = false;
        state.replace_config(&base).expect("seed");

        let dock = EdgeDockConfig {
            enabled: true,
            side: DockSide::Left,
            y_ratio: 4.0,
            idle_edge_peek: true,
        };
        let saved = state.update_edge_dock(&dock).expect("update");
        assert_eq!(saved.side, DockSide::Left);
        assert!((saved.y_ratio - DOCK_Y_RATIO_MAX).abs() < f64::EPSILON);

        let snapshot = state.config_snapshot();
        assert_eq!(snapshot.edge_dock, saved);
        assert!(!snapshot.tech_safe);
    }

    #[test]
    fn config_save_failure_maps_to_config_error_and_keeps_memory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blocker = dir.path().join("not-a-dir");
        std::fs::write(&blocker, b"file").expect("write blocker");
        let state = AppState::new(
            ConfigStore::new(blocker.join(CONFIG_FILE_NAME)),
            AppConfig::default(),
        );

        let mut next = AppConfig::default();
        next.theme = ThemeMode::Light;
        let err = state.replace_config(&next).expect_err("save must fail");
        assert_eq!(err.code, ErrorCode::Config);
        assert_eq!(state.config_snapshot().theme, ThemeMode::Dark);
    }

    #[test]
    fn pinned_flag_tracks_latest_value() {
        let (_dir, state) = temp_state();
        state.set_pinned(true);
        assert!(state.pinned.load(Ordering::Relaxed));
        state.set_pinned(false);
        assert!(!state.pinned.load(Ordering::Relaxed));
    }
}
