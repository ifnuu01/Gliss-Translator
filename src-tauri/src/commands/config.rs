//! Configuration, translate preferences, and OS credential store commands.

use tauri::{AppHandle, Manager, State};

use gliss_core::config::{AppConfig, Direction, ReplyTone};
use gliss_core::ipc::{
    require_text, AppState, GlissError, ProviderModelsResult, ProviderTestResult,
};

use super::run_blocking;

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config_snapshot()
}

#[tauri::command]
pub async fn save_config(app: AppHandle, config: AppConfig) -> Result<AppConfig, GlissError> {
    run_blocking("save_config", move || {
        app.state::<AppState>()
            .save_config_with_sync(&config)
            .map(|saved| saved.public_view())
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn patch_translate_preferences(
    app: AppHandle,
    tech_safe: Option<bool>,
    default_direction: Option<Direction>,
    default_tone: Option<ReplyTone>,
    source_lang: Option<String>,
    target_lang: Option<String>,
    secondary_target_lang: Option<String>,
    recent_languages: Option<Vec<String>>,
) -> Result<AppConfig, GlissError> {
    run_blocking("patch_translate_preferences", move || {
        app.state::<AppState>()
            .patch_translate_preferences_ext(
                tech_safe,
                default_direction,
                default_tone,
                source_lang,
                target_lang,
                secondary_target_lang,
                recent_languages,
            )
            .map(|saved| saved.public_view())
    })
    .await
}

/// Validates and stores a non-empty API key in the OS credential store, returning the redacted
/// config view (`api_key == ""`, `has_api_key == true`).
pub(crate) fn set_api_key_in_state(
    state: &AppState,
    api_key: &str,
) -> Result<AppConfig, GlissError> {
    require_text(api_key, "API key")?;
    let mut next = state.config_snapshot();
    next.ai_provider.api_key = api_key.trim().to_owned();
    state.replace_config(&next).map(|saved| saved.public_view())
}

#[tauri::command]
pub async fn set_api_key(app: AppHandle, api_key: String) -> Result<AppConfig, GlissError> {
    run_blocking("set_api_key", move || {
        set_api_key_in_state(&app.state::<AppState>(), &api_key)
    })
    .await
}

#[tauri::command]
pub async fn clear_api_key(app: AppHandle) -> Result<AppConfig, GlissError> {
    run_blocking("clear_api_key", move || {
        app.state::<AppState>()
            .clear_api_key()
            .map(|saved| saved.public_view())
    })
    .await
}

#[tauri::command]
pub async fn test_ai_provider(
    state: State<'_, AppState>,
) -> Result<ProviderTestResult, GlissError> {
    state.test_ai_provider().await
}

#[tauri::command]
pub async fn list_provider_models(
    state: State<'_, AppState>,
) -> Result<ProviderModelsResult, GlissError> {
    state.list_provider_models().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    use gliss_core::config::{
        AiProviderConfig, ConfigStore, TranslationProvider, CONFIG_FILE_NAME,
    };
    use gliss_core::ipc::ErrorCode;
    use gliss_core::secrets::{secret_account_for_config, MemorySecretStore, SecretStore};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempConfigDir(PathBuf);

    impl TempConfigDir {
        fn new() -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "gliss-cmd-config-test-{}-{}",
                std::process::id(),
                seq
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }

        fn config_path(&self) -> PathBuf {
            self.0.join(CONFIG_FILE_NAME)
        }
    }

    impl Drop for TempConfigDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_state() -> (TempConfigDir, Arc<MemorySecretStore>, AppState) {
        let dir = TempConfigDir::new();
        let store = ConfigStore::new(dir.config_path());
        let secrets = Arc::new(MemorySecretStore::new());
        let initial = AppConfig {
            ai_provider: AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: "https://api.openai.com/v1".to_owned(),
                model: "gpt-4o-mini".to_owned(),
                api_key: String::new(),
                has_api_key: false,
                fallback_to_gtx: true,
            },
            ..AppConfig::default()
        };
        let state = AppState::try_new_with_secrets(
            store,
            initial,
            Arc::clone(&secrets) as Arc<dyn SecretStore>,
        )
        .expect("initialize test AppState");
        (dir, secrets, state)
    }

    #[test]
    fn set_api_key_rejects_empty_and_whitespace() {
        let (_dir, secrets, state) = test_state();
        let account = secret_account_for_config(&state.config_snapshot().ai_provider);

        let empty_err = set_api_key_in_state(&state, "").expect_err("empty key must fail");
        assert_eq!(empty_err.code, ErrorCode::EmptyInput);

        let ws_err = set_api_key_in_state(&state, "   \t\n  ").expect_err("whitespace must fail");
        assert_eq!(ws_err.code, ErrorCode::EmptyInput);

        assert!(secrets.get_secret(account).expect("get").is_none());
        assert!(!state.config_snapshot().ai_provider.has_api_key);
    }

    #[test]
    fn set_replace_preserve_and_clear_api_key_redacts_output() {
        let (dir, secrets, state) = test_state();
        let account = secret_account_for_config(&state.config_snapshot().ai_provider);
        assert_eq!(account, "ai-key-openai");

        let saved = set_api_key_in_state(&state, "  sk-first-123  ").expect("save first key");
        assert_eq!(saved.ai_provider.api_key, "");
        assert!(saved.ai_provider.has_api_key);
        assert!(secrets.get_secret(account).expect("get").is_some());
        let disk_after_set = std::fs::read_to_string(dir.config_path()).expect("read config.json");
        assert!(!disk_after_set.contains("sk-first-123"));

        let replaced = set_api_key_in_state(&state, "sk-second-456").expect("replace key");
        assert_eq!(replaced.ai_provider.api_key, "");
        assert!(replaced.ai_provider.has_api_key);
        assert!(secrets.get_secret(account).expect("get").is_some());
        let disk_after_replace =
            std::fs::read_to_string(dir.config_path()).expect("read config.json");
        assert!(!disk_after_replace.contains("sk-second-456"));

        // Saving other fields with empty api_key preserves the stored secret.
        let mut other_edit = state.config_snapshot();
        other_edit.ai_provider.model = "gpt-4.1-mini".to_owned();
        other_edit.ai_provider.api_key = String::new();
        let after_other = state.replace_config(&other_edit).expect("save other field");
        assert_eq!(after_other.ai_provider.api_key, "");
        assert!(after_other.ai_provider.has_api_key);
        assert_eq!(after_other.ai_provider.model, "gpt-4.1-mini");
        assert!(secrets.get_secret(account).expect("get").is_some());

        let cleared = state.clear_api_key().expect("clear api key").public_view();
        assert_eq!(cleared.ai_provider.api_key, "");
        assert!(!cleared.ai_provider.has_api_key);
        assert!(secrets.get_secret(account).expect("get").is_none());
    }
}
