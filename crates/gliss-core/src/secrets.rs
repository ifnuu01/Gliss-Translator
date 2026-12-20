//! Secret storage abstraction backed by the OS credential manager (`keyring`) with an
//! in-memory implementation for isolated unit tests.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};

use crate::config::{provider_display_label, AiProviderConfig, TranslationProvider};
use crate::ipc::{ErrorCode, GlissError};

/// OS Credential Manager service target name for Gliss.
pub const KEYRING_SERVICE_NAME: &str = "Gliss";
/// Legacy account name under [`KEYRING_SERVICE_NAME`] retained for one-time migration.
pub const AI_API_KEY_ACCOUNT: &str = "ai-provider-api-key";

/// Returns the isolated keyring account name for the configured translation provider.
pub fn secret_account_for_config(cfg: &AiProviderConfig) -> &'static str {
    match cfg.provider {
        TranslationProvider::Gtx => "ai-key-gtx",
        TranslationProvider::Deepl => "ai-key-deepl",
        TranslationProvider::Gemini => "ai-key-gemini",
        TranslationProvider::Ollama => "ai-key-ollama",
        TranslationProvider::OpenaiCompatible => match provider_display_label(cfg).as_str() {
            "Groq" => "ai-key-groq",
            "DeepSeek" => "ai-key-deepseek",
            "OpenRouter" => "ai-key-openrouter",
            "OpenAI" => "ai-key-openai",
            _ => "ai-key-openai-compatible",
        },
    }
}

/// Abstraction over secret persistence so tests never touch Windows Credential Manager.
pub trait SecretStore: Send + Sync {
    /// Reads a stored secret for `account`, returning `Ok(None)` when missing or empty.
    fn get_secret(&self, account: &str) -> Result<Option<SecretString>, GlissError>;

    /// Stores `secret` under `account`. Empty or whitespace-only values delete the entry.
    fn set_secret(&self, account: &str, secret: &SecretString) -> Result<(), GlissError>;

    /// Deletes the stored secret for `account`, treating missing entries as success.
    fn delete_secret(&self, account: &str) -> Result<(), GlissError>;
}

/// OS keyring-backed [`SecretStore`] targeting Windows Credential Manager.
#[derive(Debug, Clone)]
pub struct KeyringSecretStore {
    service: String,
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new(KEYRING_SERVICE_NAME)
    }
}

impl KeyringSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    pub fn service(&self) -> &str {
        &self.service
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry, GlissError> {
        keyring::Entry::new(&self.service, account).map_err(|err| {
            GlissError::new(
                ErrorCode::Config,
                format!("Failed to initialize OS credential store entry: {err}"),
            )
        })
    }
}

impl SecretStore for KeyringSecretStore {
    fn get_secret(&self, account: &str) -> Result<Option<SecretString>, GlissError> {
        let entry = self.entry(account)?;
        match entry.get_password() {
            Ok(value) if !value.trim().is_empty() => Ok(Some(SecretString::from(value))),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(GlissError::new(
                ErrorCode::Config,
                format!("Failed to read secret from OS credential store: {err}"),
            )),
        }
    }

    fn set_secret(&self, account: &str, secret: &SecretString) -> Result<(), GlissError> {
        let value = secret.expose_secret();
        if value.trim().is_empty() {
            return self.delete_secret(account);
        }
        let entry = self.entry(account)?;
        entry.set_password(value).map_err(|err| {
            GlissError::new(
                ErrorCode::Config,
                format!("Failed to store secret in OS credential store: {err}"),
            )
        })
    }

    fn delete_secret(&self, account: &str) -> Result<(), GlissError> {
        let entry = self.entry(account)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(GlissError::new(
                ErrorCode::Config,
                format!("Failed to delete secret from OS credential store: {err}"),
            )),
        }
    }
}

/// Thread-safe in-memory [`SecretStore`] for unit tests and ephemeral contexts.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, SecretString>>,
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let mut accounts: Vec<&str> = guard.keys().map(String::as_str).collect();
        accounts.sort_unstable();
        f.debug_struct("MemorySecretStore")
            .field("count", &accounts.len())
            .field("accounts", &accounts)
            .finish()
    }
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn get_secret(&self, account: &str) -> Result<Option<SecretString>, GlissError> {
        let guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(guard.get(account).cloned())
    }

    fn set_secret(&self, account: &str, secret: &SecretString) -> Result<(), GlissError> {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if secret.expose_secret().trim().is_empty() {
            guard.remove(account);
        } else {
            guard.insert(account.to_owned(), secret.clone());
        }
        Ok(())
    }

    fn delete_secret(&self, account: &str) -> Result<(), GlissError> {
        let mut guard = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        guard.remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_secret_store_round_trips_overwrites_and_deletes() {
        let store = MemorySecretStore::new();
        assert!(store.get_secret(AI_API_KEY_ACCOUNT).expect("get").is_none());

        store
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from("sk-first-secret"))
            .expect("set first");
        assert_eq!(
            store
                .get_secret(AI_API_KEY_ACCOUNT)
                .expect("get first")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("sk-first-secret")
        );

        store
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from("sk-second-secret"))
            .expect("overwrite");
        assert_eq!(
            store
                .get_secret(AI_API_KEY_ACCOUNT)
                .expect("get second")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("sk-second-secret")
        );

        store.delete_secret(AI_API_KEY_ACCOUNT).expect("delete");
        assert!(store
            .get_secret(AI_API_KEY_ACCOUNT)
            .expect("get after delete")
            .is_none());

        // Deleting a missing entry succeeds idempotently.
        store
            .delete_secret(AI_API_KEY_ACCOUNT)
            .expect("delete missing");
    }

    #[test]
    fn whitespace_secret_removes_entry() {
        let store = MemorySecretStore::new();
        store
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from("sk-temp"))
            .expect("set");
        store
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from("   "))
            .expect("set whitespace");
        assert!(store.get_secret(AI_API_KEY_ACCOUNT).expect("get").is_none());
    }

    #[test]
    fn debug_output_never_leaks_secret_values() {
        let store = MemorySecretStore::new();
        let secret_val = "sk-super-sensitive-999";
        store
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from(secret_val))
            .expect("set");

        let rendered = format!("{store:?}");
        assert!(!rendered.contains(secret_val));
        assert!(rendered.contains(AI_API_KEY_ACCOUNT));
    }

    #[test]
    fn keyring_secret_store_defaults_to_gliss_service() {
        assert_eq!(KeyringSecretStore::default().service(), "Gliss");
        assert_eq!(KeyringSecretStore::new("Custom").service(), "Custom");
    }

    #[test]
    fn secret_account_for_config_isolates_every_provider_and_preset_host() {
        let base = AiProviderConfig::default();
        assert_eq!(secret_account_for_config(&base), "ai-key-gtx");
        assert_eq!(
            secret_account_for_config(&AiProviderConfig {
                provider: TranslationProvider::Deepl,
                ..base.clone()
            }),
            "ai-key-deepl"
        );
        assert_eq!(
            secret_account_for_config(&AiProviderConfig {
                provider: TranslationProvider::Gemini,
                ..base.clone()
            }),
            "ai-key-gemini"
        );
        assert_eq!(
            secret_account_for_config(&AiProviderConfig {
                provider: TranslationProvider::Ollama,
                ..base.clone()
            }),
            "ai-key-ollama"
        );

        let openai_cases = [
            ("https://api.groq.com/openai/v1", "ai-key-groq"),
            ("https://api.deepseek.com/v1", "ai-key-deepseek"),
            ("https://openrouter.ai/api/v1", "ai-key-openrouter"),
            ("https://api.openai.com/v1", "ai-key-openai"),
            ("http://localhost:1234/v1", "ai-key-openai-compatible"),
            ("", "ai-key-openai-compatible"),
            ("https://custom.example.com/v1", "ai-key-openai-compatible"),
        ];
        for (endpoint, expected_account) in openai_cases {
            let cfg = AiProviderConfig {
                provider: TranslationProvider::OpenaiCompatible,
                endpoint: endpoint.to_owned(),
                ..base.clone()
            };
            assert_eq!(
                secret_account_for_config(&cfg),
                expected_account,
                "endpoint: {endpoint:?}"
            );
        }
    }
}
