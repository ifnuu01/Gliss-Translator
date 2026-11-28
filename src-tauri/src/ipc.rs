//! Typed Tauri IPC surface shared with `src/lib/ipc.ts`.
//!
//! Wire types use camelCase keys and mirror `src/lib/types.ts`. Tauri maps snake_case command
//! arguments to camelCase keys (`req_id` is sent as `reqId`).
//!
//! Every command is wired to its concrete backend owner: `ConfigStore`, `TranslatorService`,
//! `WordbookDb`, Win32 clipboard/OCR helpers, live `PlatformBridge` callbacks, and the Windows
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` autostart registry entry.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::State;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

use crate::config::{
    AppConfig, ConfigError, ConfigStore, Direction, EdgeDockConfig, LoadOutcome, ReplyTone,
    ThemeMode, CONFIG_DIR_NAME, CONFIG_FILE_NAME,
};
use crate::translator::TranslatorService;
use crate::wordbook::{
    WordbookDb, DEFAULT_WORDBOOK_PAGE_SIZE, WORDBOOK_FILE_NAME, WORDBOOK_QUERY_LIMIT,
};

/// Windows Run registry subkey under `HKEY_CURRENT_USER` for `Open at Login`.
pub const RUN_REGISTRY_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Windows Run registry value name for Glossa autostart.
pub const RUN_REGISTRY_VALUE_NAME: &str = "Glossa";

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
    #[serde(default)]
    pub direction_locked: bool,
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
    #[serde(default)]
    pub has_more: bool,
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

/// Bridge connecting `ipc.rs` commands to live Win32 / Tauri shell actors created in `main.rs`.
pub trait PlatformBridge: Send + Sync {
    fn on_edge_dock_updated(&self, cfg: &EdgeDockConfig);
    fn on_pinned_changed(&self, pinned: bool);
    fn on_minimize_to_edge_dock(&self);
    fn on_theme_changed(&self, theme: ThemeMode);
    fn on_set_compact_mode(&self, compact: bool);
}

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

/// Synchronizes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Glossa` for `Open at Login`.
pub fn sync_open_at_login_registry(
    enabled: bool,
    exe_override: Option<&Path>,
) -> Result<(), GlossaError> {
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
        return Err(GlossaError::new(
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
                GlossaError::new(
                    ErrorCode::Platform,
                    format!("Failed to resolve Glossa executable path: {err}"),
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
            return Err(GlossaError::new(
                ErrorCode::Platform,
                format!(
                    "Failed to register Glossa Open at Login entry (error {}).",
                    set_status.0
                ),
            ));
        }
    } else {
        // SAFETY: Removes Glossa value from HKCU Run; missing entry is treated as success.
        let del_status = unsafe { RegDeleteValueW(key_guard.0, PCWSTR(value_name.as_ptr())) };
        if del_status != ERROR_SUCCESS && del_status != ERROR_FILE_NOT_FOUND {
            return Err(GlossaError::new(
                ErrorCode::Platform,
                format!(
                    "Failed to remove Glossa Open at Login entry (error {}).",
                    del_status.0
                ),
            ));
        }
    }

    Ok(())
}

/// Process-wide state managed by Tauri.
pub struct AppState {
    store: ConfigStore,
    config: Mutex<AppConfig>,
    pinned: AtomicBool,
    translator: TranslatorService,
    wordbook: WordbookDb,
    bridge: Mutex<Option<Arc<dyn PlatformBridge>>>,
}

impl AppState {
    #[allow(dead_code)]
    pub fn new(store: ConfigStore, initial: AppConfig) -> Self {
        let wordbook = WordbookDb::open_in_memory().unwrap_or_else(|err| {
            panic!("Glossa failed to initialize in-memory wordbook fallback: {err}")
        });
        Self::with_wordbook(store, initial, wordbook)
    }

    fn with_wordbook(store: ConfigStore, initial: AppConfig, wordbook: WordbookDb) -> Self {
        let translator = TranslatorService::new()
            .unwrap_or_else(|err| panic!("Glossa failed to initialize translator service: {err}"));
        Self {
            store,
            config: Mutex::new(initial),
            pinned: AtomicBool::new(false),
            translator,
            wordbook,
            bridge: Mutex::new(None),
        }
    }

    /// Loads `%APPDATA%\Glossa\config.json` and `%APPDATA%\Glossa\wordbook.db`, falling back to
    /// temporary locations on any failure so the app always starts cleanly.
    pub fn from_env() -> Self {
        let store = ConfigStore::from_env().unwrap_or_else(|err| {
            eprintln!("Glossa: {err}; using a temporary config location");
            ConfigStore::new(
                std::env::temp_dir()
                    .join(CONFIG_DIR_NAME)
                    .join(CONFIG_FILE_NAME),
            )
        });
        let wordbook = WordbookDb::from_env().unwrap_or_else(|err| {
            eprintln!("Glossa: {err}; using a temporary wordbook location");
            let temp_db = std::env::temp_dir()
                .join(CONFIG_DIR_NAME)
                .join(WORDBOOK_FILE_NAME);
            WordbookDb::open(temp_db).unwrap_or_else(|inner| {
                eprintln!("Glossa: {inner}; falling back to in-memory wordbook");
                WordbookDb::open_in_memory().expect("in-memory wordbook")
            })
        });
        let initial = Self::load_config_or_default(&store);
        Self::with_wordbook(store, initial, wordbook)
    }

    #[allow(dead_code)]
    pub fn load(store: ConfigStore) -> Self {
        let initial = Self::load_config_or_default(&store);
        let sibling_db = store.path().with_file_name(WORDBOOK_FILE_NAME);
        let wordbook = WordbookDb::open(&sibling_db)
            .unwrap_or_else(|_| WordbookDb::open_in_memory().expect("in-memory wordbook"));
        Self::with_wordbook(store, initial, wordbook)
    }

    fn load_config_or_default(store: &ConfigStore) -> AppConfig {
        match store.load() {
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
        }
    }

    pub fn attach_bridge(&self, bridge: Arc<dyn PlatformBridge>) {
        let mut guard = self.bridge.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = Some(bridge);
    }

    fn bridge_clone(&self) -> Option<Arc<dyn PlatformBridge>> {
        self.bridge
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn translator(&self) -> &TranslatorService {
        &self.translator
    }

    pub fn wordbook(&self) -> &WordbookDb {
        &self.wordbook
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

    pub fn notify_edge_dock_updated(&self, cfg: &EdgeDockConfig) {
        if let Some(bridge) = self.bridge_clone() {
            bridge.on_edge_dock_updated(cfg);
        }
    }

    pub fn notify_pinned_changed(&self, pinned: bool) {
        if let Some(bridge) = self.bridge_clone() {
            bridge.on_pinned_changed(pinned);
        }
    }

    pub fn notify_minimize_to_edge_dock(&self) {
        if let Some(bridge) = self.bridge_clone() {
            bridge.on_minimize_to_edge_dock();
        }
    }

    pub fn notify_theme_changed(&self, theme: ThemeMode) {
        if let Some(bridge) = self.bridge_clone() {
            bridge.on_theme_changed(theme);
        }
    }

    pub fn notify_set_compact_mode(&self, compact: bool) {
        if let Some(bridge) = self.bridge_clone() {
            bridge.on_set_compact_mode(compact);
        }
    }
}

#[tauri::command]
pub async fn translate_text(
    state: State<'_, AppState>,
    req: TranslateRequest,
) -> Result<TranslateResponse, GlossaError> {
    require_text(&req.text, "Text to translate")?;
    let ai_config = state.config_snapshot().ai_provider;
    let direction_locked = req.direction_locked;
    state
        .translator()
        .translate(req, &ai_config, direction_locked)
        .await
}

#[tauri::command]
pub fn cancel_translation(state: State<'_, AppState>, req_id: u64) {
    let _ = state.translator().cancel(req_id);
}

#[tauri::command]
pub fn copy_clean_text(text: String) -> Result<(), GlossaError> {
    crate::platform::extractor::copy_clean_text(&text)
}

#[tauri::command]
pub fn save_word(
    state: State<'_, AppState>,
    term: String,
    meaning: String,
    phonetic: Option<String>,
    pos: Option<String>,
) -> Result<WordEntry, GlossaError> {
    require_text(&term, "Word")?;
    state
        .wordbook()
        .save_word(&term, &meaning, phonetic.as_deref(), pos.as_deref())
}

#[tauri::command]
pub fn query_wordbook(
    state: State<'_, AppState>,
    query: String,
    filter: WordbookFilter,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<WordbookPayload, GlossaError> {
    let clamped_limit = limit
        .unwrap_or(DEFAULT_WORDBOOK_PAGE_SIZE)
        .clamp(1, WORDBOOK_QUERY_LIMIT);
    let page_offset = offset.unwrap_or(0);
    state
        .wordbook()
        .query_wordbook_page(&query, filter, clamped_limit, page_offset)
}

#[tauri::command]
pub fn delete_word(state: State<'_, AppState>, id: i64) -> Result<(), GlossaError> {
    if id <= 0 {
        return Err(GlossaError::new(
            ErrorCode::InvalidInput,
            format!("Word id {id} is not valid."),
        ));
    }
    state.wordbook().delete_word(id)
}

#[tauri::command]
pub fn bulk_delete_words(state: State<'_, AppState>, ids: Vec<i64>) -> Result<u64, GlossaError> {
    state.wordbook().delete_words(&ids)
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
    let saved = state.update_edge_dock(&cfg)?;
    state.notify_edge_dock_updated(&saved);
    Ok(())
}

#[tauri::command]
pub fn set_window_pinned(state: State<'_, AppState>, pinned: bool) {
    state.set_pinned(pinned);
    state.notify_pinned_changed(pinned);
}

#[tauri::command]
pub fn set_window_compact_mode(state: State<'_, AppState>, compact: bool) {
    state.notify_set_compact_mode(compact);
}

#[tauri::command]
pub fn minimize_to_edge_dock(state: State<'_, AppState>) {
    state.notify_minimize_to_edge_dock();
}

#[tauri::command]
pub async fn trigger_snap_ocr() -> Result<String, GlossaError> {
    tokio::task::spawn_blocking(crate::platform::ocr_win::trigger_snap_ocr)
        .await
        .map_err(|err| {
            GlossaError::new(
                ErrorCode::Internal,
                format!("Snap OCR task failed to join: {err}"),
            )
        })?
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config_snapshot()
}

#[tauri::command]
pub fn save_config(
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<AppConfig, GlossaError> {
    let previous = state.config_snapshot();
    let saved = state.replace_config(&config)?;

    if saved.open_at_login != previous.open_at_login {
        sync_open_at_login_registry(saved.open_at_login, None)?;
    }
    if saved.edge_dock != previous.edge_dock {
        state.notify_edge_dock_updated(&saved.edge_dock);
    }
    if saved.theme != previous.theme {
        state.notify_theme_changed(saved.theme);
    }

    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DockSide, ThemeMode, DOCK_Y_RATIO_MAX};
    use serde_json::json;
    use std::path::PathBuf;

    fn temp_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ConfigStore::new(dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME));
        let state = AppState::load(store);
        (dir, state)
    }

    struct MockPlatformBridge {
        dock_updates: Mutex<Vec<EdgeDockConfig>>,
        pinned_updates: Mutex<Vec<bool>>,
        minimize_count: Mutex<usize>,
        theme_updates: Mutex<Vec<ThemeMode>>,
        compact_updates: Mutex<Vec<bool>>,
    }

    impl MockPlatformBridge {
        fn new() -> Self {
            Self {
                dock_updates: Mutex::new(Vec::new()),
                pinned_updates: Mutex::new(Vec::new()),
                minimize_count: Mutex::new(0),
                theme_updates: Mutex::new(Vec::new()),
                compact_updates: Mutex::new(Vec::new()),
            }
        }
    }

    impl PlatformBridge for MockPlatformBridge {
        fn on_edge_dock_updated(&self, cfg: &EdgeDockConfig) {
            self.dock_updates
                .lock()
                .expect("dock lock")
                .push(cfg.clone());
        }

        fn on_pinned_changed(&self, pinned: bool) {
            self.pinned_updates
                .lock()
                .expect("pinned lock")
                .push(pinned);
        }

        fn on_minimize_to_edge_dock(&self) {
            *self.minimize_count.lock().expect("min lock") += 1;
        }

        fn on_theme_changed(&self, theme: ThemeMode) {
            self.theme_updates.lock().expect("theme lock").push(theme);
        }

        fn on_set_compact_mode(&self, compact: bool) {
            self.compact_updates
                .lock()
                .expect("compact lock")
                .push(compact);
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
        assert!(!req.direction_locked);

        let locked_req: TranslateRequest = serde_json::from_value(json!({
            "reqId": 43,
            "text": "retry handler",
            "direction": "id-en",
            "techSafe": true,
            "tone": "casual",
            "directionLocked": true
        }))
        .expect("parse locked");
        assert!(locked_req.direction_locked);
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
            total_count: 10,
            has_more: true,
        };
        let value = serde_json::to_value(&payload).expect("serialize");
        assert_eq!(value["totalCount"], 10);
        assert_eq!(value["hasMore"], true);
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
    fn wired_wordbook_and_clipboard_validation_work_end_to_end() {
        let (_dir, state) = temp_state();

        assert_eq!(
            copy_clean_text("   ".to_owned()).map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            state
                .wordbook()
                .save_word(" ", "arti", None, None)
                .map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            state.wordbook().delete_word(0).map_err(|e| e.code),
            Err(ErrorCode::InvalidInput)
        );

        let entry = state
            .wordbook()
            .save_word(
                "idempotent",
                "Menghasilkan efek yang sama.",
                Some("/ˌaɪ.demˈpoʊ.tənt/"),
                Some("adjective"),
            )
            .expect("save word");
        assert_eq!(entry.term, "idempotent");
        assert_eq!(entry.group, DateBucket::Today);

        let queried = state
            .wordbook()
            .query_wordbook("idemp", WordbookFilter::Today)
            .expect("query wordbook");
        assert_eq!(queried.total_count, 1);
        assert_eq!(queried.items.len(), 1);
        assert_eq!(queried.items[0].id, entry.id);

        state.wordbook().delete_word(entry.id).expect("delete word");
        let after = state
            .wordbook()
            .query_wordbook("", WordbookFilter::All)
            .expect("query after delete");
        assert_eq!(after.total_count, 0);
        assert!(after.items.is_empty());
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
    fn pinned_flag_and_platform_bridge_notifications_forward_cleanly() {
        let (_dir, state) = temp_state();
        let bridge = Arc::new(MockPlatformBridge::new());
        state.attach_bridge(Arc::clone(&bridge) as Arc<dyn PlatformBridge>);

        state.set_pinned(true);
        state.notify_pinned_changed(true);
        assert!(state.pinned.load(Ordering::Relaxed));
        state.set_pinned(false);
        state.notify_pinned_changed(false);
        assert!(!state.pinned.load(Ordering::Relaxed));

        let dock = EdgeDockConfig {
            enabled: false,
            side: DockSide::Left,
            y_ratio: 0.4,
            idle_edge_peek: true,
        };
        state.notify_edge_dock_updated(&dock);
        state.notify_minimize_to_edge_dock();
        state.notify_theme_changed(ThemeMode::Light);
        state.notify_set_compact_mode(true);
        state.notify_set_compact_mode(false);

        assert_eq!(bridge.pinned_updates.lock().unwrap().as_slice(), &[true, false]);
        assert_eq!(bridge.dock_updates.lock().unwrap().len(), 1);
        assert_eq!(*bridge.minimize_count.lock().unwrap(), 1);
        assert_eq!(
            bridge.theme_updates.lock().unwrap().as_slice(),
            &[ThemeMode::Light]
        );
        assert_eq!(
            bridge.compact_updates.lock().unwrap().as_slice(),
            &[true, false]
        );
    }

    #[test]
    fn autostart_command_quotes_executable_path_cleanly() {
        let path = PathBuf::from(r"C:\Users\rivol\AppData\Local\Glossa\glossa.exe");
        assert_eq!(
            format_autostart_command(&path),
            r#""C:\Users\rivol\AppData\Local\Glossa\glossa.exe""#
        );
        let already_quoted = PathBuf::from(r#""C:\Program Files\Glossa\glossa.exe""#);
        assert_eq!(
            format_autostart_command(&already_quoted),
            r#""C:\Program Files\Glossa\glossa.exe""#
        );
    }
}
