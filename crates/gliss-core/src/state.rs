//! Process-wide application state and live platform callback bridge shared by `gliss` and
//! `gliss-native`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use secrecy::SecretString;

use crate::config::{
    normalize_language_code, AppConfig, ConfigStore, Direction, EdgeDockConfig, LoadOutcome,
    ReplyTone, ShortcutConfig, ThemeMode, TranslationProvider, CONFIG_DIR_NAME, CONFIG_FILE_NAME,
};
use crate::error::{require_text, ErrorCode, GlissError};
use crate::models::{
    DueReviewPayload, EntryKindFilter, ImportWordbookResult, InspectWordResponse, MasteryFilter,
    ProviderModelsResult, ProviderTestResult, ReviewRating, StudyPulse, TranslateRequest,
    TranslateResponse, WordEntry, WordbookFilter, WordbookPayload,
};
use crate::platform::autostart::sync_open_at_login_registry;
use crate::secrets::{
    secret_account_for_config, KeyringSecretStore, MemorySecretStore, SecretStore,
    AI_API_KEY_ACCOUNT,
};
use crate::translator::TranslatorService;
use crate::wordbook::{
    WordbookDb, DEFAULT_WORDBOOK_PAGE_SIZE, WORDBOOK_FILE_NAME, WORDBOOK_QUERY_LIMIT,
};

/// Bridge connecting shared `AppState` commands to live Win32 / shell actors.
pub trait PlatformBridge: Send + Sync {
    fn on_edge_dock_updated(&self, cfg: &EdgeDockConfig);
    fn on_pinned_changed(&self, pinned: bool);
    fn on_minimize_to_edge_dock(&self);
    fn on_theme_changed(&self, theme: ThemeMode);
    fn on_set_compact_mode(&self, compact: bool);
    fn on_shortcuts_updated(&self, _shortcuts: &ShortcutConfig) {}
}

/// Process-wide state shared across Tauri and standalone native shells.
pub struct AppState {
    store: ConfigStore,
    config: Mutex<AppConfig>,
    secrets: Arc<dyn SecretStore>,
    pinned: AtomicBool,
    translator: TranslatorService,
    wordbook: WordbookDb,
    bridge: Mutex<Option<Arc<dyn PlatformBridge>>>,
}

impl AppState {
    /// Fallible constructor using the supplied `secrets` backend and an in-memory wordbook.
    pub fn try_new_with_secrets(
        store: ConfigStore,
        initial: AppConfig,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, GlissError> {
        let wordbook = WordbookDb::open_in_memory()?;
        Self::try_with_wordbook(store, initial, wordbook, secrets)
    }

    fn try_with_wordbook(
        store: ConfigStore,
        initial: AppConfig,
        wordbook: WordbookDb,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, GlissError> {
        let finalized = Self::finalize_loaded_config(&store, initial, secrets.as_ref());
        let translator = TranslatorService::with_secret_store(Arc::clone(&secrets))?;
        Ok(Self {
            store,
            config: Mutex::new(finalized),
            secrets,
            pinned: AtomicBool::new(false),
            translator,
            wordbook,
            bridge: Mutex::new(None),
        })
    }

    /// Loads `%APPDATA%\Gliss\config.json` and `%APPDATA%\Gliss\wordbook.db` without panicking,
    /// falling back to temporary locations and finally an in-memory wordbook on failure.
    pub fn try_from_env() -> Result<Self, GlissError> {
        let store = ConfigStore::from_env().unwrap_or_else(|err| {
            tracing::warn!("Gliss: {err}; using a temporary config location");
            ConfigStore::new(
                std::env::temp_dir()
                    .join(CONFIG_DIR_NAME)
                    .join(CONFIG_FILE_NAME),
            )
        });
        let wordbook = match WordbookDb::from_env() {
            Ok(db) => db,
            Err(err) => {
                tracing::warn!("Gliss: {err}; using a temporary wordbook location");
                let temp_db = std::env::temp_dir()
                    .join(CONFIG_DIR_NAME)
                    .join(WORDBOOK_FILE_NAME);
                match WordbookDb::open(temp_db) {
                    Ok(db) => db,
                    Err(inner) => {
                        tracing::error!("Gliss: {inner}; falling back to in-memory wordbook");
                        WordbookDb::open_in_memory()?
                    }
                }
            }
        };
        let secrets: Arc<dyn SecretStore> = Arc::new(KeyringSecretStore::default());
        let initial = Self::load_config_or_default(&store);
        Self::try_with_wordbook(store, initial, wordbook, secrets)
    }

    /// Loads `store` and its sibling wordbook database using the OS credential store.
    pub fn try_load(store: ConfigStore) -> Result<Self, GlissError> {
        let secrets: Arc<dyn SecretStore> = Arc::new(KeyringSecretStore::default());
        Self::try_load_with_secrets(store, secrets)
    }

    /// Loads `store` and its sibling wordbook database using a custom [`SecretStore`].
    pub fn try_load_with_secrets(
        store: ConfigStore,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, GlissError> {
        let initial = Self::load_config_or_default(&store);
        let sibling_db = store.path().with_file_name(WORDBOOK_FILE_NAME);
        let wordbook = match WordbookDb::open(&sibling_db) {
            Ok(db) => db,
            Err(_) => WordbookDb::open_in_memory()?,
        };
        Self::try_with_wordbook(store, initial, wordbook, secrets)
    }

    /// Migrates any legacy plaintext `api_key` or legacy keyring entry into the provider-scoped
    /// keyring account and rewrites `config.json` with an empty `api_key` and accurate
    /// `has_api_key` flag. Never panics when the keyring is absent.
    fn finalize_loaded_config(
        store: &ConfigStore,
        mut cfg: AppConfig,
        secrets: &dyn SecretStore,
    ) -> AppConfig {
        let target_account = secret_account_for_config(&cfg.ai_provider);
        let legacy_key = cfg.ai_provider.api_key.trim().to_owned();
        if !legacy_key.is_empty() {
            if cfg.ai_provider.provider == TranslationProvider::Gtx {
                cfg.ai_provider.api_key.clear();
                cfg.ai_provider.has_api_key = false;
                if let Err(err) = store.save(&cfg) {
                    tracing::warn!(
                        error = %err,
                        "Failed to rewrite config.json after clearing plaintext API key on GTX"
                    );
                }
                return cfg;
            }
            let secret = SecretString::from(legacy_key);
            match secrets.set_secret(target_account, &secret) {
                Ok(()) => {
                    cfg.ai_provider.api_key.clear();
                    cfg.ai_provider.has_api_key = true;
                    if let Err(err) = store.save(&cfg) {
                        tracing::warn!(
                            error = %err,
                            "Failed to rewrite config.json after migrating legacy API key"
                        );
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Failed to migrate legacy plaintext API key to OS credential store"
                    );
                    cfg.ai_provider.api_key.clear();
                    cfg.ai_provider.has_api_key = false;
                }
            }
            return cfg;
        }

        cfg.ai_provider.api_key.clear();
        if cfg.ai_provider.provider == TranslationProvider::Gtx {
            cfg.ai_provider.has_api_key = false;
            return cfg;
        }
        match secrets.get_secret(target_account) {
            Ok(Some(_)) => {
                cfg.ai_provider.has_api_key = true;
            }
            Ok(None) => match secrets.get_secret(AI_API_KEY_ACCOUNT) {
                Ok(Some(legacy_secret)) => match secrets.set_secret(target_account, &legacy_secret)
                {
                    Ok(()) => {
                        if let Err(err) = secrets.delete_secret(AI_API_KEY_ACCOUNT) {
                            tracing::warn!(
                                error = %err,
                                "Failed to remove legacy keyring entry after migration"
                            );
                        }
                        cfg.ai_provider.has_api_key = true;
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "Failed to migrate legacy keyring entry to provider-scoped account"
                        );
                        cfg.ai_provider.has_api_key = false;
                    }
                },
                Ok(None) => {
                    cfg.ai_provider.has_api_key = false;
                }
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Failed to check legacy OS credential store entry during startup"
                    );
                    cfg.ai_provider.has_api_key = false;
                }
            },
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "OS credential store unavailable during startup; continuing with has_api_key = false"
                );
                cfg.ai_provider.has_api_key = false;
            }
        }
        cfg
    }

    #[allow(
        clippy::expect_used,
        reason = "legacy infallible shim kept for src-tauri/src-native until callers migrate to try_new_with_secrets"
    )]
    pub fn new(store: ConfigStore, initial: AppConfig) -> Self {
        Self::try_new_with_secrets(store, initial, Arc::new(MemorySecretStore::new()))
            .expect("AppState::new failed to initialize")
    }

    /// Loads `%APPDATA%\Gliss\config.json` and `%APPDATA%\Gliss\wordbook.db`, falling back to
    /// temporary locations on any failure so the app always starts cleanly.
    #[allow(
        clippy::expect_used,
        reason = "legacy infallible shim kept for src-tauri/src-native until callers migrate to try_from_env"
    )]
    pub fn from_env() -> Self {
        Self::try_from_env().expect("AppState::from_env failed to initialize")
    }

    #[allow(
        clippy::expect_used,
        reason = "legacy infallible shim kept for callers until migrated to try_load"
    )]
    pub fn load(store: ConfigStore) -> Self {
        Self::try_load(store).expect("AppState::load failed to initialize")
    }

    fn load_config_or_default(store: &ConfigStore) -> AppConfig {
        match store.load() {
            Ok(LoadOutcome::RecoveredFromCorrupt(cfg)) => {
                tracing::warn!(
                    path = %store.path().display(),
                    backup = %store.corrupt_backup_path().display(),
                    "Gliss config was unreadable; moved to backup and loaded defaults"
                );
                cfg
            }
            Ok(outcome) => outcome.into_config(),
            Err(err) => {
                tracing::warn!("Gliss: {err}; loading defaults");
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
        self.lock_config().public_view()
    }

    /// Explicitly removes the stored API key for the active provider from the OS credential store
    /// and updates config.
    pub fn clear_api_key(&self) -> Result<AppConfig, GlissError> {
        let mut guard = self.lock_config();
        let target_account = secret_account_for_config(&guard.ai_provider);
        self.secrets.delete_secret(target_account)?;
        let mut next = guard.clone();
        next.ai_provider.api_key.clear();
        next.ai_provider.has_api_key = false;
        let saved = self.store.save(&next)?;
        *guard = saved.clone();
        Ok(saved)
    }

    /// Persists first, then updates memory, holding the lock so concurrent saves never interleave
    /// on the shared `.tmp` file. Non-empty `ai_provider.api_key` values are moved into the
    /// provider-scoped keyring account; an empty `api_key` preserves that provider's stored secret
    /// and recomputes `has_api_key` for the target provider.
    pub fn replace_config(&self, next: &AppConfig) -> Result<AppConfig, GlissError> {
        let mut guard = self.lock_config();
        let incoming_key = next.ai_provider.api_key.trim().to_owned();
        let mut sanitized = next.sanitized();
        let target_account = secret_account_for_config(&sanitized.ai_provider);
        if !incoming_key.is_empty() {
            let secret = SecretString::from(incoming_key);
            self.secrets.set_secret(target_account, &secret)?;
            sanitized.ai_provider.api_key.clear();
            sanitized.ai_provider.has_api_key = true;
        } else {
            sanitized.ai_provider.api_key.clear();
            sanitized.ai_provider.has_api_key =
                if sanitized.ai_provider.provider == TranslationProvider::Gtx {
                    false
                } else {
                    match self.secrets.get_secret(target_account) {
                        Ok(Some(_)) => true,
                        Ok(None) => false,
                        Err(err) => {
                            tracing::warn!(
                                error = %err,
                                account = target_account,
                                "OS credential store unavailable while checking provider key"
                            );
                            false
                        }
                    }
                };
        }
        if *guard == sanitized {
            return Ok(sanitized);
        }
        let saved = self.store.save(&sanitized)?;
        *guard = saved.clone();
        Ok(saved)
    }

    pub fn update_edge_dock(&self, dock: &EdgeDockConfig) -> Result<EdgeDockConfig, GlissError> {
        let mut guard = self.lock_config();
        let sanitized_dock = dock.sanitized();
        if guard.edge_dock == sanitized_dock {
            return Ok(sanitized_dock);
        }
        let next = AppConfig {
            edge_dock: sanitized_dock,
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

    pub fn notify_shortcuts_updated(&self, shortcuts: &ShortcutConfig) {
        if let Some(bridge) = self.bridge_clone() {
            bridge.on_shortcuts_updated(shortcuts);
        }
    }

    pub async fn translate_request(
        &self,
        req: TranslateRequest,
    ) -> Result<TranslateResponse, GlissError> {
        require_text(&req.text, "Text to translate")?;
        crate::translator::validate_text_length(&req.text)?;
        let snapshot = self.config_snapshot();
        let direction_locked = req.direction_locked;
        self.translator()
            .translate_with_glossary(
                req,
                &snapshot.ai_provider,
                direction_locked,
                &snapshot.secondary_target_lang,
                &snapshot.custom_glossary,
            )
            .await
    }

    /// Tests the currently configured AI provider directly (without GTX fallback).
    pub async fn test_ai_provider(&self) -> Result<ProviderTestResult, GlissError> {
        let snapshot = self.config_snapshot();
        self.translator().test_provider(&snapshot.ai_provider).await
    }

    /// Queries the live model catalog for the currently configured AI provider.
    pub async fn list_provider_models(&self) -> Result<ProviderModelsResult, GlissError> {
        let snapshot = self.config_snapshot();
        self.translator()
            .list_provider_models(&snapshot.ai_provider)
            .await
    }

    pub async fn inspect_word(
        &self,
        word: &str,
        source_lang: Option<&str>,
        target_lang: Option<&str>,
    ) -> Result<InspectWordResponse, GlissError> {
        require_text(word, "Word")?;
        let snapshot = self.config_snapshot();
        let src = source_lang
            .and_then(|s| normalize_language_code(s, true))
            .unwrap_or_else(|| "auto".to_owned());
        let mut tgt = target_lang
            .and_then(|t| normalize_language_code(t, false))
            .unwrap_or_else(|| snapshot.secondary_target_lang.clone());
        if src != "auto" && src == tgt {
            tgt = if tgt == "en" {
                "id".to_owned()
            } else {
                "en".to_owned()
            };
        }
        self.translator()
            .inspect_single_word(word, &src, &tgt, &snapshot.ai_provider)
            .await
    }

    pub fn save_word_checked(
        &self,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
    ) -> Result<WordEntry, GlissError> {
        self.save_word_with_langs(term, meaning, phonetic, pos, None, None)
    }

    pub fn save_word_with_langs(
        &self,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
        source_lang: Option<&str>,
        target_lang: Option<&str>,
    ) -> Result<WordEntry, GlissError> {
        self.save_word_full(term, meaning, phonetic, pos, source_lang, target_lang, None)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors existing public Tauri IPC command signature kept backward-compatible for parallel TKT-742-51"
    )]
    pub fn save_word_full(
        &self,
        term: &str,
        meaning: &str,
        phonetic: Option<&str>,
        pos: Option<&str>,
        source_lang: Option<&str>,
        target_lang: Option<&str>,
        example_sentence: Option<&str>,
    ) -> Result<WordEntry, GlissError> {
        require_text(term, "Word")?;
        let resolved_source = source_lang
            .and_then(|s| normalize_language_code(s, false))
            .unwrap_or_else(|| "en".to_owned());
        let resolved_target = target_lang
            .and_then(|t| normalize_language_code(t, false))
            .unwrap_or_else(|| "id".to_owned());
        self.wordbook().save_word_full(
            term,
            meaning,
            phonetic,
            pos,
            &resolved_source,
            &resolved_target,
            example_sentence,
        )
    }

    pub fn query_wordbook_page(
        &self,
        query: &str,
        filter: WordbookFilter,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<WordbookPayload, GlissError> {
        self.query_wordbook_filtered(query, filter, limit, offset, None, MasteryFilter::All)
    }

    pub fn query_wordbook_filtered(
        &self,
        query: &str,
        filter: WordbookFilter,
        limit: Option<usize>,
        offset: Option<usize>,
        lang_filter: Option<&str>,
        mastery_filter: MasteryFilter,
    ) -> Result<WordbookPayload, GlissError> {
        self.query_wordbook_with_kind(
            query,
            filter,
            limit,
            offset,
            lang_filter,
            mastery_filter,
            EntryKindFilter::All,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors existing public Tauri IPC command signature kept backward-compatible for parallel TKT-742-51"
    )]
    pub fn query_wordbook_with_kind(
        &self,
        query: &str,
        filter: WordbookFilter,
        limit: Option<usize>,
        offset: Option<usize>,
        lang_filter: Option<&str>,
        mastery_filter: MasteryFilter,
        kind_filter: EntryKindFilter,
    ) -> Result<WordbookPayload, GlissError> {
        let clamped_limit = limit
            .unwrap_or(DEFAULT_WORDBOOK_PAGE_SIZE)
            .clamp(1, WORDBOOK_QUERY_LIMIT);
        let page_offset = offset.unwrap_or(0);
        self.wordbook().query_wordbook_with_kind(
            query,
            filter,
            clamped_limit,
            page_offset,
            lang_filter,
            mastery_filter,
            kind_filter,
        )
    }

    pub fn list_wordbook_languages(&self) -> Result<Vec<String>, GlissError> {
        self.wordbook().list_wordbook_languages()
    }

    pub fn update_word_notes(
        &self,
        id: i64,
        notes: &str,
        tags: &str,
    ) -> Result<WordEntry, GlissError> {
        self.wordbook().update_word_notes(id, notes, tags)
    }

    pub fn query_study_pulse(&self) -> Result<StudyPulse, GlissError> {
        self.wordbook().query_study_pulse()
    }

    pub fn export_anki_tsv(&self) -> Result<String, GlissError> {
        self.wordbook().export_anki_tsv()
    }

    pub fn export_wordbook_json(&self) -> Result<String, GlissError> {
        self.wordbook().export_wordbook_json()
    }

    pub fn import_wordbook_json(&self, json: &str) -> Result<ImportWordbookResult, GlissError> {
        self.wordbook().import_wordbook_json(json)
    }

    pub fn delete_word_checked(&self, id: i64) -> Result<(), GlissError> {
        if id <= 0 {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Word id {id} is not valid."),
            ));
        }
        self.wordbook().delete_word(id)
    }

    pub fn get_due_review_cards(
        &self,
        limit: Option<usize>,
    ) -> Result<DueReviewPayload, GlissError> {
        let clamped_limit = limit.unwrap_or(20).clamp(1, WORDBOOK_QUERY_LIMIT);
        self.wordbook().get_due_review_cards(clamped_limit)
    }

    pub fn submit_word_review(
        &self,
        id: i64,
        rating: ReviewRating,
    ) -> Result<WordEntry, GlissError> {
        self.wordbook().submit_word_review(id, rating)
    }

    pub fn save_config_with_sync(&self, config: &AppConfig) -> Result<AppConfig, GlissError> {
        self.save_config_with_registry_sync(config, |enabled| {
            sync_open_at_login_registry(enabled, None)
        })
    }

    pub fn save_config_with_registry_sync<F>(
        &self,
        config: &AppConfig,
        sync_registry: F,
    ) -> Result<AppConfig, GlissError>
    where
        F: FnOnce(bool) -> Result<(), GlissError>,
    {
        if let Err(err) = config.shortcuts.validate() {
            return Err(err.into());
        }

        let mut normalized = config.clone();
        normalized.shortcuts = config.shortcuts.canonicalized();

        let previous = self.config_snapshot();
        let saved = self.replace_config(&normalized)?;

        if saved.open_at_login != previous.open_at_login {
            if let Err(err) = sync_registry(saved.open_at_login) {
                let _ = self.replace_config(&previous);
                return Err(err);
            }
        }
        if saved.edge_dock != previous.edge_dock {
            self.notify_edge_dock_updated(&saved.edge_dock);
        }
        if saved.theme != previous.theme {
            self.notify_theme_changed(saved.theme);
        }
        if saved.shortcuts != previous.shortcuts {
            self.notify_shortcuts_updated(&saved.shortcuts);
        }

        Ok(saved)
    }

    /// Patches translate-bar preferences (`techSafe`, `defaultDirection`, `defaultTone`, and
    /// language pairs) without touching backend-managed fields such as `edge_dock` or `shortcuts`.
    pub fn patch_translate_preferences(
        &self,
        tech_safe: Option<bool>,
        default_direction: Option<Direction>,
        default_tone: Option<ReplyTone>,
    ) -> Result<AppConfig, GlissError> {
        self.patch_translate_preferences_ext(
            tech_safe,
            default_direction,
            default_tone,
            None,
            None,
            None,
            None,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "mirrors existing public Tauri IPC command signature kept backward-compatible for parallel TKT-742-51"
    )]
    pub fn patch_translate_preferences_ext(
        &self,
        tech_safe: Option<bool>,
        default_direction: Option<Direction>,
        default_tone: Option<ReplyTone>,
        source_lang: Option<String>,
        target_lang: Option<String>,
        secondary_target_lang: Option<String>,
        recent_languages: Option<Vec<String>>,
    ) -> Result<AppConfig, GlissError> {
        let mut guard = self.lock_config();
        let mut next = guard.clone();
        if let Some(ts) = tech_safe {
            next.tech_safe = ts;
        }
        if let Some(dir) = default_direction {
            next.default_direction = dir;
        }
        if let Some(tone) = default_tone {
            next.default_tone = tone;
        }
        if let Some(src) = source_lang {
            next.source_lang = src;
        }
        if let Some(tgt) = target_lang {
            next.target_lang = tgt;
        }
        if let Some(sec) = secondary_target_lang {
            next.secondary_target_lang = sec;
        }
        if let Some(recent) = recent_languages {
            next.recent_languages = recent;
        }
        let sanitized = next.sanitized();
        if *guard == sanitized {
            return Ok(sanitized);
        }
        let saved = self.store.save(&sanitized)?;
        *guard = saved.clone();
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AiProviderConfig, DockSide, ShortcutConfig, ThemeMode, DOCK_Y_RATIO_MAX};
    use crate::models::{DateBucket, MAX_TRANSLATE_CHARS};
    use secrecy::ExposeSecret;

    fn temp_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ConfigStore::new(dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME));
        let secrets = Arc::new(MemorySecretStore::new());
        let state = AppState::try_load_with_secrets(store, secrets).expect("temp state");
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
    fn wired_wordbook_and_clipboard_validation_work_end_to_end() {
        let (_dir, state) = temp_state();

        assert_eq!(
            crate::platform::extractor::copy_clean_text("   ").map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            state
                .save_word_checked(" ", "arti", None, None)
                .map_err(|e| e.code),
            Err(ErrorCode::EmptyInput)
        );
        assert_eq!(
            state.delete_word_checked(0).map_err(|e| e.code),
            Err(ErrorCode::InvalidInput)
        );

        let entry = state
            .save_word_checked(
                "idempotent",
                "Menghasilkan efek yang sama.",
                Some("/ˌaɪ.demˈpoʊ.tənt/"),
                Some("adjective"),
            )
            .expect("save word");
        assert_eq!(entry.term, "idempotent");
        assert_eq!(entry.group, DateBucket::Today);

        let queried = state
            .query_wordbook_page("idemp", WordbookFilter::Today, None, None)
            .expect("query wordbook");
        assert_eq!(queried.total_count, 1);
        assert_eq!(queried.items.len(), 1);
        assert_eq!(queried.items[0].id, entry.id);

        state.delete_word_checked(entry.id).expect("delete word");
        let after = state
            .query_wordbook_page("", WordbookFilter::All, None, None)
            .expect("query after delete");
        assert_eq!(after.total_count, 0);
        assert!(after.items.is_empty());
    }

    #[test]
    fn config_starts_from_defaults_and_persists_saves() {
        let (_dir, state) = temp_state();
        assert_eq!(state.config_snapshot(), AppConfig::default());

        let next = AppConfig {
            theme: ThemeMode::Light,
            open_at_login: true,
            ..AppConfig::default()
        };
        let saved = state.replace_config(&next).expect("save");
        assert_eq!(saved, next);
        assert_eq!(state.config_snapshot(), next);

        let reloaded =
            AppState::try_load_with_secrets(state.store.clone(), Arc::clone(&state.secrets))
                .expect("reload");
        assert_eq!(reloaded.config_snapshot(), next);
    }

    #[test]
    fn edge_dock_update_clamps_and_keeps_other_settings() {
        let (_dir, state) = temp_state();
        let base = AppConfig {
            tech_safe: false,
            ..AppConfig::default()
        };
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
        let state = AppState::try_new_with_secrets(
            ConfigStore::new(blocker.join(CONFIG_FILE_NAME)),
            AppConfig::default(),
            Arc::new(MemorySecretStore::new()),
        )
        .expect("state");

        let next = AppConfig {
            theme: ThemeMode::Light,
            ..AppConfig::default()
        };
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

        assert_eq!(
            bridge.pinned_updates.lock().unwrap().as_slice(),
            &[true, false]
        );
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
    fn save_config_validates_shortcuts_and_rolls_back_on_registry_failure() {
        let (_dir, state) = temp_state();
        let bridge = Arc::new(MockPlatformBridge::new());
        state.attach_bridge(Arc::clone(&bridge) as Arc<dyn PlatformBridge>);

        let bad_shortcuts = AppConfig {
            shortcuts: ShortcutConfig {
                translate_selection: "Q".to_owned(),
                ..ShortcutConfig::default()
            },
            ..AppConfig::default()
        };
        let err = state
            .save_config_with_registry_sync(&bad_shortcuts, |_| Ok(()))
            .expect_err("bare shortcut must fail validation");
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(state.config_snapshot(), AppConfig::default());

        let fail_reg = AppConfig {
            open_at_login: true,
            ..AppConfig::default()
        };
        let reg_err = state
            .save_config_with_registry_sync(&fail_reg, |_| {
                Err(GlissError::new(ErrorCode::Platform, "registry denied"))
            })
            .expect_err("registry failure must return error");
        assert_eq!(reg_err.code, ErrorCode::Platform);
        assert!(!state.config_snapshot().open_at_login);
        let reloaded =
            AppState::try_load_with_secrets(state.store.clone(), Arc::clone(&state.secrets))
                .expect("reload");
        assert!(!reloaded.config_snapshot().open_at_login);
    }

    #[test]
    fn patch_translate_preferences_preserves_backend_edge_dock_side() {
        let (_dir, state) = temp_state();
        let left_dock = EdgeDockConfig {
            enabled: true,
            side: DockSide::Left,
            y_ratio: 0.32,
            idle_edge_peek: true,
        };
        state.update_edge_dock(&left_dock).expect("pin dock left");

        let patched = state
            .patch_translate_preferences(None, None, Some(ReplyTone::Formal))
            .expect("patch tone");
        assert_eq!(patched.default_tone, ReplyTone::Formal);
        assert_eq!(patched.edge_dock.side, DockSide::Left);
        assert!((patched.edge_dock.y_ratio - 0.32).abs() < f64::EPSILON);
    }

    struct FailingSecretStore;

    impl SecretStore for FailingSecretStore {
        fn get_secret(&self, _account: &str) -> Result<Option<SecretString>, GlissError> {
            Err(GlissError::new(ErrorCode::Config, "keyring unavailable"))
        }

        fn set_secret(&self, _account: &str, _secret: &SecretString) -> Result<(), GlissError> {
            Err(GlissError::new(ErrorCode::Config, "keyring denied"))
        }

        fn delete_secret(&self, _account: &str) -> Result<(), GlissError> {
            Err(GlissError::new(ErrorCode::Config, "keyring denied"))
        }
    }

    #[test]
    fn legacy_plaintext_api_key_migrates_to_secret_store_and_rewrites_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(
            &path,
            br#"{
                "aiProvider": {
                    "provider": "openai-compatible",
                    "endpoint": "https://api.openai.com/v1",
                    "model": "gpt-4o-mini",
                    "apiKey": "sk-legacy-plaintext-123"
                }
            }"#,
        )
        .expect("write legacy config");

        let secrets = Arc::new(MemorySecretStore::new());
        let state = AppState::try_load_with_secrets(
            ConfigStore::new(path.clone()),
            Arc::clone(&secrets) as Arc<dyn SecretStore>,
        )
        .expect("load with migration");

        let snapshot = state.config_snapshot();
        assert_eq!(snapshot.ai_provider.api_key, "");
        assert!(snapshot.ai_provider.has_api_key);
        assert_eq!(
            secrets
                .get_secret("ai-key-openai")
                .expect("read migrated secret")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("sk-legacy-plaintext-123")
        );
        assert!(secrets
            .get_secret(AI_API_KEY_ACCOUNT)
            .expect("legacy account should stay empty")
            .is_none());

        let disk_raw = std::fs::read_to_string(&path).expect("read rewritten config");
        assert!(!disk_raw.contains("sk-legacy-plaintext-123"));
        let disk_json: serde_json::Value =
            serde_json::from_str(&disk_raw).expect("parse rewritten json");
        assert_eq!(disk_json["aiProvider"]["apiKey"], "");
        assert_eq!(disk_json["aiProvider"]["hasApiKey"], true);
    }

    #[test]
    fn saving_empty_api_key_preserves_existing_secret_until_cleared_explicitly() {
        let (_dir, state) = temp_state();
        let openai_cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: "https://api.openai.com/v1".to_owned(),
            model: "gpt-4o-mini".to_owned(),
            api_key: "sk-keep-me".to_owned(),
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let account = secret_account_for_config(&openai_cfg);
        assert_eq!(account, "ai-key-openai");
        let with_key = AppConfig {
            ai_provider: openai_cfg,
            ..AppConfig::default()
        };
        let saved = state.replace_config(&with_key).expect("save key");
        assert_eq!(saved.ai_provider.api_key, "");
        assert!(saved.ai_provider.has_api_key);

        // Frontend sends redacted config with api_key == "" when updating another field.
        let mut updated = state.config_snapshot();
        updated.theme = ThemeMode::Light;
        updated.ai_provider.api_key = String::new();
        let saved_again = state.replace_config(&updated).expect("save theme");
        assert_eq!(saved_again.theme, ThemeMode::Light);
        assert!(saved_again.ai_provider.has_api_key);
        assert_eq!(
            state
                .secrets
                .get_secret(account)
                .expect("get preserved secret")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("sk-keep-me")
        );

        let cleared = state.clear_api_key().expect("clear api key");
        assert_eq!(cleared.ai_provider.api_key, "");
        assert!(!cleared.ai_provider.has_api_key);
        assert!(state
            .secrets
            .get_secret(account)
            .expect("get after clear")
            .is_none());
    }

    #[test]
    fn per_provider_keyring_isolates_keys_across_provider_switches() {
        let (_dir, state) = temp_state();

        let groq_cfg = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: "https://api.groq.com/openai/v1".to_owned(),
                model: "llama-3.1-8b-instant".to_owned(),
                api_key: "gsk-groq-secret".to_owned(),
                has_api_key: false,
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };
        let saved_groq = state.replace_config(&groq_cfg).expect("save groq");
        assert!(saved_groq.ai_provider.has_api_key);
        assert_eq!(saved_groq.ai_provider.api_key, "");

        // Switch to Gemini with empty api_key -> must report has_api_key == false.
        let gemini_empty = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::Gemini,
                endpoint: "https://generativelanguage.googleapis.com".to_owned(),
                model: "gemini-2.5-flash".to_owned(),
                api_key: String::new(),
                has_api_key: true, // stale flag from frontend must be recomputed
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };
        let switched_gemini = state.replace_config(&gemini_empty).expect("switch gemini");
        assert!(!switched_gemini.ai_provider.has_api_key);

        // Save Gemini key -> Gemini now has its own key while Groq key remains untouched.
        let mut gemini_with_key = switched_gemini.clone();
        gemini_with_key.ai_provider.api_key = "AIza-gemini-secret".to_owned();
        let saved_gemini = state
            .replace_config(&gemini_with_key)
            .expect("save gemini key");
        assert!(saved_gemini.ai_provider.has_api_key);

        // Switch back to Groq with empty api_key -> has_api_key recomputes to true.
        let groq_again = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: "https://api.groq.com/openai/v1".to_owned(),
                model: "llama-3.1-8b-instant".to_owned(),
                api_key: String::new(),
                has_api_key: false,
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };
        let switched_back = state.replace_config(&groq_again).expect("switch back groq");
        assert!(switched_back.ai_provider.has_api_key);

        // Clearing Groq deletes only Groq's key; Gemini's key remains intact.
        let cleared_groq = state.clear_api_key().expect("clear groq");
        assert!(!cleared_groq.ai_provider.has_api_key);
        assert!(state
            .secrets
            .get_secret("ai-key-groq")
            .expect("read groq")
            .is_none());
        assert_eq!(
            state
                .secrets
                .get_secret("ai-key-gemini")
                .expect("read gemini")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("AIza-gemini-secret")
        );

        // Switching to GTX always sets has_api_key = false.
        let gtx_cfg = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::Gtx,
                has_api_key: true,
                ..AiProviderConfig::default()
            },
            ..AppConfig::default()
        };
        assert!(
            !state
                .replace_config(&gtx_cfg)
                .expect("switch gtx")
                .ai_provider
                .has_api_key
        );
    }

    #[test]
    fn legacy_keyring_entry_migrates_once_without_bleeding_to_other_providers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME);
        let store = ConfigStore::new(path);
        store
            .save(&AppConfig {
                ai_provider: AiProviderConfig {
                    provider: TranslationProvider::OpenaiCompatible,
                    endpoint: "https://api.groq.com/openai/v1".to_owned(),
                    model: "llama-3.1-8b-instant".to_owned(),
                    api_key: String::new(),
                    has_api_key: false,
                    fallback_to_gtx: true,
                },
                ..AppConfig::default()
            })
            .expect("seed groq config");

        let secrets = Arc::new(MemorySecretStore::new());
        secrets
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from("gsk-legacy-key"))
            .expect("seed legacy keyring");

        let state =
            AppState::try_load_with_secrets(store, Arc::clone(&secrets) as Arc<dyn SecretStore>)
                .expect("load state");
        assert!(state.config_snapshot().ai_provider.has_api_key);
        assert_eq!(
            secrets
                .get_secret("ai-key-groq")
                .expect("read migrated groq")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("gsk-legacy-key")
        );
        assert!(secrets
            .get_secret(AI_API_KEY_ACCOUNT)
            .expect("legacy entry should be deleted")
            .is_none());

        // Switching to Gemini afterwards must NOT inherit the migrated Groq key.
        let gemini = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::Gemini,
                endpoint: "https://generativelanguage.googleapis.com".to_owned(),
                model: "gemini-2.5-flash".to_owned(),
                api_key: String::new(),
                has_api_key: false,
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };
        let switched = state.replace_config(&gemini).expect("switch to gemini");
        assert!(!switched.ai_provider.has_api_key);
    }

    #[test]
    fn failing_secret_store_falls_back_on_load_and_errors_cleanly_on_save() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ConfigStore::new(dir.path().join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME));
        let state = AppState::try_load_with_secrets(store, Arc::new(FailingSecretStore))
            .expect("must not panic when secret store unavailable");
        assert!(!state.config_snapshot().ai_provider.has_api_key);

        let next = AppConfig {
            ai_provider: AiProviderConfig {
                api_key: "sk-fail-save".to_owned(),
                ..AiProviderConfig::default()
            },
            ..AppConfig::default()
        };
        let err = state
            .replace_config(&next)
            .expect_err("saving key must return config error");
        assert_eq!(err.code, ErrorCode::Config);
        assert!(!state.config_snapshot().ai_provider.has_api_key);
    }

    #[tokio::test]
    async fn app_state_translate_request_rejects_input_over_limit() {
        let (_dir, state) = temp_state();
        let req = TranslateRequest {
            req_id: 77,
            text: "x".repeat(MAX_TRANSLATE_CHARS + 1),
            direction: Direction::EnId,
            tech_safe: true,
            tone: ReplyTone::Casual,
            direction_locked: false,
            source_lang: None,
            target_lang: None,
        };
        let err = state
            .translate_request(req)
            .await
            .expect_err("over-limit text must fail");
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }

    #[tokio::test]
    async fn app_state_test_ai_provider_uses_active_config_without_fallback() {
        use crate::config::TranslationProvider;

        let (_dir, state) = temp_state();
        let cfg = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::Deepl,
                endpoint: String::new(),
                model: String::new(),
                api_key: String::new(),
                has_api_key: false,
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };
        state.replace_config(&cfg).expect("save deepl config");

        let err = state
            .test_ai_provider()
            .await
            .expect_err("missing DeepL key must fail test_ai_provider without fallback");
        assert_eq!(err.code, ErrorCode::Config);
    }
}
