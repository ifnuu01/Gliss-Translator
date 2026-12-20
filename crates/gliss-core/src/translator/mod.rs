//! Async translation pipeline, Tech-Safe token shield, language detection, and request
//! cancellation registry.

pub mod deepl_client;
pub mod gtx_client;
pub mod lang_detect;
pub mod llm_client;
pub(crate) mod model_discovery;
pub mod sanitizer;
pub mod tech_shield;
pub mod tone_style;

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use secrecy::{ExposeSecret, SecretString};
use tokio_util::sync::CancellationToken;

use crate::config::{
    normalize_language_code, provider_display_label, AiProviderConfig, Direction, GlossaryRule,
    ReplyTone, TranslationProvider, DEFAULT_SECONDARY_TARGET_LANG,
};
use crate::ipc::{
    ErrorCode, GlissError, InspectWordResponse, LexiconInfo, ProviderModelsResult,
    ProviderTestResult, TranslateRequest, TranslateResponse,
};
use crate::secrets::{secret_account_for_config, SecretStore, AI_API_KEY_ACCOUNT};
use crate::translator::deepl_client::DeeplClient;
use crate::translator::gtx_client::{GtxClient, GtxOutput};
use crate::translator::llm_client::{LlmClient, LlmTranslateParams};

/// Maximum number of raw provider translations retained in RAM before FIFO eviction.
pub const MAX_TRANSLATION_CACHE_ENTRIES: usize = 256;
/// Maximum input length accepted by the translation pipeline (in Unicode scalar values).
pub const MAX_TRANSLATE_CHARS: usize = 50_000;

/// Rejects input text exceeding [`MAX_TRANSLATE_CHARS`] Unicode scalar values.
pub fn validate_text_length(text: &str) -> Result<(), GlissError> {
    if text.chars().nth(MAX_TRANSLATE_CHARS).is_some() {
        return Err(GlissError::new(
            ErrorCode::InvalidInput,
            format!(
                "Text to translate exceeds the maximum length of {MAX_TRANSLATE_CHARS} characters."
            ),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct ActiveRequest {
    req_id: u64,
    generation: u64,
    token: CancellationToken,
}

/// Tracks the currently in-flight translation request by `req_id`.
///
/// Starting a newer request automatically cancels the prior active request so stale translations
/// are never emitted. Explicit `cancel(req_id)` aborts the matching in-flight request cleanly.
#[derive(Debug, Clone, Default)]
pub struct CancellationRegistry {
    active: Arc<Mutex<Option<ActiveRequest>>>,
    next_generation: Arc<AtomicU64>,
}

/// RAII cleanup handle that removes a finished request from [`CancellationRegistry`] on drop.
pub struct RegistrationGuard {
    active: Arc<Mutex<Option<ActiveRequest>>>,
    generation: u64,
}

impl Drop for RegistrationGuard {
    fn drop(&mut self) {
        let mut guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if guard
            .as_ref()
            .is_some_and(|entry| entry.generation == self.generation)
        {
            *guard = None;
        }
    }
}

impl CancellationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `req_id`, cancelling any previous in-flight request first.
    pub fn register(&self, req_id: u64) -> (CancellationToken, RegistrationGuard) {
        let token = CancellationToken::new();
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed) + 1;

        let mut guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(previous) = guard.take() {
            previous.token.cancel();
        }
        *guard = Some(ActiveRequest {
            req_id,
            generation,
            token: token.clone(),
        });

        let reg_guard = RegistrationGuard {
            active: Arc::clone(&self.active),
            generation,
        };
        (token, reg_guard)
    }

    /// Cancels the active request if its ID matches `req_id`. Returns `true` when cancelled.
    pub fn cancel(&self, req_id: u64) -> bool {
        let mut guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(active) = guard.as_ref() {
            if active.req_id == req_id {
                active.token.cancel();
                *guard = None;
                return true;
            }
        }
        false
    }

    /// Cancels whatever request is currently active, returning its `req_id` if one existed.
    pub fn cancel_active(&self) -> Option<u64> {
        let mut guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        let active = guard.take()?;
        active.token.cancel();
        Some(active.req_id)
    }

    /// Returns the currently active `req_id`, if any.
    pub fn active_req_id(&self) -> Option<u64> {
        let guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().map(|entry| entry.req_id)
    }
}

/// Provider output normalized before Tech-Safe restoration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProviderTranslation {
    pub translated_text: String,
    pub phonetic: Option<String>,
    pub part_of_speech: Option<String>,
    pub detected_source_lang: Option<String>,
    pub lexicon: Option<LexiconInfo>,
}

impl From<GtxOutput> for ProviderTranslation {
    fn from(value: GtxOutput) -> Self {
        Self {
            translated_text: value.translated_text,
            phonetic: value.phonetic,
            part_of_speech: value.part_of_speech,
            detected_source_lang: value.detected_source_lang,
            lexicon: value.lexicon,
        }
    }
}

fn direction_to_pair(direction: Direction) -> (&'static str, &'static str) {
    match direction {
        Direction::EnId => ("en", "id"),
        Direction::IdEn => ("id", "en"),
    }
}

fn pair_to_direction(source_lang: &str, target_lang: &str) -> Option<Direction> {
    match (source_lang, target_lang) {
        ("en", "id") => Some(Direction::EnId),
        ("id", "en") => Some(Direction::IdEn),
        _ => None,
    }
}

/// Deterministic lookup key for [`TranslationCache`].
///
/// For Google GTX, tone is intentionally omitted because raw neutral GTX output is cached prior
/// to deterministic English tone styling (`tone_style::apply_english_tone`). Non-GTX LLM
/// providers include endpoint, model, and tone in `provider_tag`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TranslationCacheKey {
    provider_tag: String,
    source_lang: String,
    target_lang: String,
    tech_safe: bool,
    masked_text: String,
}

impl TranslationCacheKey {
    #[cfg(test)]
    fn new(
        ai_config: &AiProviderConfig,
        direction: Direction,
        tech_safe: bool,
        masked_text: &str,
        tone: ReplyTone,
    ) -> Self {
        let (source_lang, target_lang) = direction_to_pair(direction);
        Self::for_langs(
            ai_config,
            source_lang,
            target_lang,
            tech_safe,
            masked_text,
            tone,
        )
    }

    fn for_langs(
        ai_config: &AiProviderConfig,
        source_lang: &str,
        target_lang: &str,
        tech_safe: bool,
        masked_text: &str,
        tone: ReplyTone,
    ) -> Self {
        Self {
            provider_tag: provider_cache_tag(ai_config, tone),
            source_lang: source_lang.to_owned(),
            target_lang: target_lang.to_owned(),
            tech_safe,
            masked_text: masked_text.to_owned(),
        }
    }
}

fn provider_cache_tag(cfg: &AiProviderConfig, tone: ReplyTone) -> String {
    let tone_tag = match tone {
        ReplyTone::Casual => "casual",
        ReplyTone::Formal => "formal",
    };
    match cfg.provider {
        TranslationProvider::Gtx => "gtx".to_owned(),
        TranslationProvider::Deepl => format!("deepl:{}:{tone_tag}", cfg.endpoint.trim()),
        TranslationProvider::Gemini => format!("gemini:{}:{tone_tag}", cfg.model.trim()),
        TranslationProvider::OpenaiCompatible => format!(
            "openai-compatible:{}:{}:{tone_tag}",
            cfg.endpoint.trim(),
            cfg.model.trim()
        ),
        TranslationProvider::Ollama => format!(
            "ollama:{}:{}:{tone_tag}",
            cfg.endpoint.trim(),
            cfg.model.trim()
        ),
    }
}

/// Bounded in-memory FIFO cache preventing redundant network requests for repeated phrases
/// and GTX Casual/Formal tone switches.
#[derive(Debug)]
pub struct TranslationCache {
    capacity: usize,
    entries: HashMap<TranslationCacheKey, ProviderTranslation>,
    order: VecDeque<TranslationCacheKey>,
}

impl Default for TranslationCache {
    fn default() -> Self {
        Self::with_capacity(MAX_TRANSLATION_CACHE_ENTRIES)
    }
}

impl TranslationCache {
    pub fn with_capacity(capacity: usize) -> Self {
        let prealloc = capacity.min(MAX_TRANSLATION_CACHE_ENTRIES);
        Self {
            capacity,
            entries: HashMap::with_capacity(prealloc),
            order: VecDeque::with_capacity(prealloc),
        }
    }

    pub fn get(&self, key: &TranslationCacheKey) -> Option<ProviderTranslation> {
        self.entries.get(key).cloned()
    }

    pub fn insert(&mut self, key: TranslationCacheKey, value: ProviderTranslation) {
        if self.capacity == 0 {
            return;
        }
        if let Some(existing) = self.entries.get_mut(&key) {
            *existing = value;
            return;
        }
        while self.entries.len() >= self.capacity {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// High-level async translation service coordinating sanitization, Tech-Safe masking,
/// language detection, cancellation, bounded RAM caching, and GTX/DeepL/LLM execution.
#[derive(Clone)]
pub struct TranslatorService {
    gtx: GtxClient,
    deepl: DeeplClient,
    llm: LlmClient,
    registry: CancellationRegistry,
    cache: Arc<Mutex<TranslationCache>>,
    secret_store: Option<Arc<dyn SecretStore>>,
}

impl std::fmt::Debug for TranslatorService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TranslatorService")
            .field("gtx", &self.gtx)
            .field("deepl", &self.deepl)
            .field("llm", &self.llm)
            .field("registry", &self.registry)
            .field("cache", &self.cache)
            .field("has_secret_store", &self.secret_store.is_some())
            .finish()
    }
}

impl TranslatorService {
    pub fn new() -> Result<Self, GlissError> {
        Self::build(None)
    }

    /// Creates a `TranslatorService` sharing one HTTP client across GTX, DeepL, and LLM while
    /// resolving provider API keys from `secret_store` when `AiProviderConfig.api_key` is redacted.
    pub fn with_secret_store(secret_store: Arc<dyn SecretStore>) -> Result<Self, GlissError> {
        Self::build(Some(secret_store))
    }

    fn build(secret_store: Option<Arc<dyn SecretStore>>) -> Result<Self, GlissError> {
        let http_client = gtx_client::build_http_client()?;
        Ok(Self {
            gtx: GtxClient::with_client(http_client.clone()),
            deepl: DeeplClient::with_client(http_client.clone()),
            llm: LlmClient::with_client(http_client),
            registry: CancellationRegistry::new(),
            cache: Arc::new(Mutex::new(TranslationCache::default())),
            secret_store,
        })
    }

    fn resolve_runtime_api_key(
        &self,
        ai_config: &AiProviderConfig,
    ) -> Result<Option<SecretString>, GlissError> {
        let inline = ai_config.api_key.trim();
        if !inline.is_empty() {
            return Ok(Some(SecretString::from(inline.to_owned())));
        }
        if ai_config.provider == TranslationProvider::Gtx {
            return Ok(None);
        }
        let Some(ref store) = self.secret_store else {
            return Ok(None);
        };
        let target_account = secret_account_for_config(ai_config);
        if let Some(scoped) = store.get_secret(target_account)? {
            return Ok(Some(scoped));
        }
        store.get_secret(AI_API_KEY_ACCOUNT)
    }

    pub fn registry(&self) -> &CancellationRegistry {
        &self.registry
    }

    pub fn cancel(&self, req_id: u64) -> bool {
        self.registry.cancel(req_id)
    }

    fn cache_get(&self, key: &TranslationCacheKey) -> Option<ProviderTranslation> {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
    }

    fn cache_insert(&self, key: TranslationCacheKey, value: ProviderTranslation) {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }

    /// Runs the full translation pipeline for `req` against the configured provider.
    pub async fn translate(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
    ) -> Result<TranslateResponse, GlissError> {
        self.translate_with_secondary(
            req,
            ai_config,
            direction_locked_by_user,
            DEFAULT_SECONDARY_TARGET_LANG,
        )
        .await
    }

    /// Runs the full multi-language translation pipeline with configurable secondary auto-flip target.
    pub async fn translate_with_secondary(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
        secondary_target_lang: &str,
    ) -> Result<TranslateResponse, GlissError> {
        self.translate_with_glossary(
            req,
            ai_config,
            direction_locked_by_user,
            secondary_target_lang,
            &[],
        )
        .await
    }

    /// Runs the full multi-language translation pipeline with user `custom_glossary` rules
    /// and smart auto-fallback to Google GTX when enabled.
    pub async fn translate_with_glossary(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
        secondary_target_lang: &str,
        custom_glossary: &[GlossaryRule],
    ) -> Result<TranslateResponse, GlissError> {
        let preserve_placeholders = req.tech_safe;
        let primary_service = self.clone();
        let primary_cfg = ai_config.clone();
        let primary_glossary = custom_glossary.to_vec();
        let gtx_fallback = self.gtx.clone();

        self.translate_with_fallback_runners(
            req,
            ai_config,
            direction_locked_by_user,
            secondary_target_lang,
            custom_glossary,
            move |payload, src, tgt, tone| {
                let svc = primary_service.clone();
                let cfg = primary_cfg.clone();
                let glossary = primary_glossary.clone();
                async move {
                    svc.run_provider_direct(
                        &payload,
                        &src,
                        &tgt,
                        tone,
                        preserve_placeholders,
                        &cfg,
                        &glossary,
                    )
                    .await
                }
            },
            move |payload, src, tgt, _tone| {
                let gtx = gtx_fallback.clone();
                async move { Ok(gtx.translate_langs(&payload, &src, &tgt).await?.into()) }
            },
        )
        .await
    }

    /// Directly tests `ai_config` with `"Hello, world!"` (`en` -> `id`) **without** GTX fallback,
    /// cache lookup, or cancelling active main translations.
    pub async fn test_provider(
        &self,
        ai_config: &AiProviderConfig,
    ) -> Result<ProviderTestResult, GlissError> {
        let started = Instant::now();
        let output = self
            .run_provider_direct(
                "Hello, world!",
                "en",
                "id",
                ReplyTone::Casual,
                false,
                ai_config,
                &[],
            )
            .await?;
        let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let model = match ai_config.provider {
            TranslationProvider::Gtx => "gtx".to_owned(),
            TranslationProvider::Deepl => {
                let is_free = self
                    .resolve_runtime_api_key(ai_config)?
                    .is_some_and(|s| s.expose_secret().trim().ends_with(":fx"));
                if is_free {
                    "deepl-free".to_owned()
                } else {
                    "deepl-pro".to_owned()
                }
            }
            TranslationProvider::OpenaiCompatible
            | TranslationProvider::Gemini
            | TranslationProvider::Ollama => ai_config.model.trim().to_owned(),
        };

        Ok(ProviderTestResult {
            provider_label: provider_display_label(ai_config),
            model,
            latency_ms,
            sample_output: output.translated_text,
        })
    }

    /// Queries the live model list for `ai_config`, resolving any stored keyring secret first.
    pub async fn list_provider_models(
        &self,
        ai_config: &AiProviderConfig,
    ) -> Result<ProviderModelsResult, GlissError> {
        let provider_label = provider_display_label(ai_config);
        if matches!(
            ai_config.provider,
            TranslationProvider::Deepl | TranslationProvider::Gtx
        ) {
            return Ok(ProviderModelsResult {
                provider_label,
                models: Vec::new(),
            });
        }
        let runtime_secret = self.resolve_runtime_api_key(ai_config)?;
        let models = self
            .llm
            .list_models(ai_config, runtime_secret.as_ref())
            .await?;
        Ok(ProviderModelsResult {
            provider_label,
            models,
        })
    }

    /// Inspects a single clicked word cleanly WITHOUT cancelling an in-flight main translation.
    pub async fn inspect_single_word(
        &self,
        word: &str,
        source_lang: &str,
        target_lang: &str,
        ai_config: &AiProviderConfig,
    ) -> Result<InspectWordResponse, GlissError> {
        let svc = self.clone();
        let cfg = ai_config.clone();

        self.inspect_single_word_with_runner(
            word,
            source_lang,
            target_lang,
            ai_config,
            move |payload, src, tgt| {
                let svc = svc.clone();
                let cfg = cfg.clone();
                async move {
                    svc.run_provider_with_optional_fallback(
                        &payload,
                        &src,
                        &tgt,
                        ReplyTone::Casual,
                        false,
                        &cfg,
                        &[],
                    )
                    .await
                    .map(|(out, _used_fallback)| out)
                }
            },
        )
        .await
    }

    /// Inspects a single word using an injected runner and independent timeout, bypassing
    /// [`CancellationRegistry`] so active main translations stay intact.
    pub async fn inspect_single_word_with_runner<F, Fut>(
        &self,
        word: &str,
        source_lang: &str,
        target_lang: &str,
        ai_config: &AiProviderConfig,
        runner: F,
    ) -> Result<InspectWordResponse, GlissError>
    where
        F: Fn(String, String, String) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
    {
        let cleaned = sanitizer::clean_source_text(word);
        let clean_word = cleaned.trim();
        if clean_word.is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Word to inspect cannot be empty.",
            ));
        }

        let norm_src =
            normalize_language_code(source_lang, true).unwrap_or_else(|| "auto".to_owned());
        let norm_tgt =
            normalize_language_code(target_lang, false).unwrap_or_else(|| "en".to_owned());
        let cache_key = TranslationCacheKey::for_langs(
            ai_config,
            &norm_src,
            &norm_tgt,
            false,
            clean_word,
            ReplyTone::Casual,
        );
        let raw_output = match self.cache_get(&cache_key) {
            Some(cached) => cached,
            None => {
                let timeout_secs = llm_client::provider_timeout_secs(ai_config.provider).max(10);
                let fetched = tokio::time::timeout(
                    Duration::from_secs(timeout_secs),
                    runner(clean_word.to_owned(), norm_src.clone(), norm_tgt.clone()),
                )
                .await
                .map_err(|_| {
                    GlissError::new(
                        ErrorCode::Network,
                        "Word inspect timed out. Please try again.",
                    )
                })??;
                self.cache_insert(cache_key, fetched.clone());
                fetched
            }
        };

        Ok(InspectWordResponse {
            word: clean_word.to_owned(),
            translated_text: raw_output.translated_text,
            phonetic: raw_output.phonetic,
            part_of_speech: raw_output.part_of_speech,
            detected_source_lang: raw_output
                .detected_source_lang
                .or_else(|| (norm_src != "auto").then_some(norm_src)),
            effective_target_lang: Some(norm_tgt),
        })
    }

    /// Executes the deterministic pipeline with an injected async provider runner using default
    /// GTX provider cache semantics.
    pub async fn translate_with_runner<F, Fut>(
        &self,
        req: TranslateRequest,
        direction_locked_by_user: bool,
        runner: F,
    ) -> Result<TranslateResponse, GlissError>
    where
        F: Fn(String, Direction, ReplyTone) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
    {
        self.translate_with_config_runner(
            req,
            &AiProviderConfig::default(),
            direction_locked_by_user,
            runner,
        )
        .await
    }

    /// Executes the deterministic pipeline with an injected async provider runner and explicit
    /// provider config for cache key isolation and GTX post-cache tone styling.
    pub async fn translate_with_config_runner<F, Fut>(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
        runner: F,
    ) -> Result<TranslateResponse, GlissError>
    where
        F: Fn(String, Direction, ReplyTone) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
    {
        self.translate_with_langs_runner(
            req,
            ai_config,
            direction_locked_by_user,
            DEFAULT_SECONDARY_TARGET_LANG,
            move |payload, src, tgt, tone| {
                let dir = pair_to_direction(&src, &tgt).unwrap_or(Direction::EnId);
                runner(payload, dir, tone)
            },
        )
        .await
    }

    /// Executes the full multi-language pipeline against any runner `(text, src, tgt, tone)`.
    pub async fn translate_with_langs_runner<F, Fut>(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
        secondary_target_lang: &str,
        runner: F,
    ) -> Result<TranslateResponse, GlissError>
    where
        F: Fn(String, String, String, ReplyTone) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
    {
        self.translate_with_langs_and_glossary_runner(
            req,
            ai_config,
            direction_locked_by_user,
            secondary_target_lang,
            &[],
            runner,
        )
        .await
    }

    /// Executes the full multi-language pipeline with smart auto-fallback to Google GTX when a
    /// non-GTX primary provider fails with a recoverable error and `ai_config.fallback_to_gtx`
    /// is enabled.
    #[allow(
        clippy::too_many_arguments,
        reason = "testable pipeline runner accepting explicit primary and GTX fallback async closures"
    )]
    pub async fn translate_with_fallback_runners<F, Fut, G, GFut>(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
        secondary_target_lang: &str,
        custom_glossary: &[GlossaryRule],
        primary_runner: F,
        gtx_fallback_runner: G,
    ) -> Result<TranslateResponse, GlissError>
    where
        F: Fn(String, String, String, ReplyTone) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
        G: Fn(String, String, String, ReplyTone) -> GFut,
        GFut: Future<Output = Result<ProviderTranslation, GlissError>>,
    {
        match self
            .translate_with_langs_and_glossary_runner(
                req.clone(),
                ai_config,
                direction_locked_by_user,
                secondary_target_lang,
                custom_glossary,
                primary_runner,
            )
            .await
        {
            Ok(mut resp) => {
                resp.provider_used = Some(provider_display_label(ai_config));
                resp.used_fallback = false;
                Ok(resp)
            }
            Err(primary_err) => {
                if !should_fallback_to_gtx(ai_config, &primary_err) {
                    return Err(primary_err);
                }
                tracing::warn!(
                    provider = %provider_display_label(ai_config),
                    error_code = ?primary_err.code,
                    error = %primary_err.message,
                    "Primary translation provider failed; falling back to Google GTX"
                );
                let gtx_cfg = AiProviderConfig {
                    provider: TranslationProvider::Gtx,
                    ..AiProviderConfig::default()
                };
                let mut fallback_resp = self
                    .translate_with_langs_and_glossary_runner(
                        req,
                        &gtx_cfg,
                        direction_locked_by_user,
                        secondary_target_lang,
                        custom_glossary,
                        gtx_fallback_runner,
                    )
                    .await?;
                fallback_resp.provider_used = Some("Google GTX".to_owned());
                fallback_resp.used_fallback = true;
                Ok(fallback_resp)
            }
        }
    }

    /// Executes the full multi-language pipeline with custom glossary protection.
    pub async fn translate_with_langs_and_glossary_runner<F, Fut>(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
        secondary_target_lang: &str,
        custom_glossary: &[GlossaryRule],
        runner: F,
    ) -> Result<TranslateResponse, GlissError>
    where
        F: Fn(String, String, String, ReplyTone) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
    {
        if req.text.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }
        validate_text_length(&req.text)?;

        let cleaned = sanitizer::clean_source_text(&req.text);
        if cleaned.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }

        let protected = if req.tech_safe {
            Some(tech_shield::protect_tokens_with_glossary(
                &cleaned,
                custom_glossary,
            ))
        } else {
            None
        };
        let outbound_text = protected
            .as_ref()
            .map(|shield| shield.masked_text.clone())
            .unwrap_or_else(|| cleaned.clone());

        let (token, _guard) = self.registry.register(req.req_id);

        let is_legacy_binary = req.source_lang.is_none() && req.target_lang.is_none();
        if is_legacy_binary {
            let mut detected_direction =
                lang_detect::suggest_direction(&cleaned, direction_locked_by_user);
            let mut effective_direction = detected_direction.unwrap_or(req.direction);
            let (src_code, tgt_code) = direction_to_pair(effective_direction);

            let first_key = TranslationCacheKey::for_langs(
                ai_config,
                src_code,
                tgt_code,
                req.tech_safe,
                &outbound_text,
                req.tone,
            );
            let mut raw_output = match self.cache_get(&first_key) {
                Some(cached) => cached,
                None => {
                    let fetched = run_cancellable(
                        &token,
                        req.req_id,
                        runner(
                            outbound_text.clone(),
                            src_code.to_owned(),
                            tgt_code.to_owned(),
                            req.tone,
                        ),
                    )
                    .await?;
                    self.cache_insert(first_key, fetched.clone());
                    fetched
                }
            };

            let raw_restored = restore_if_needed(&raw_output.translated_text, protected.as_ref());

            if !direction_locked_by_user
                && has_alphabetic_natural_words(&cleaned)
                && raw_restored.trim().eq_ignore_ascii_case(cleaned.trim())
            {
                let flipped_direction = flip_direction(effective_direction);
                let (flip_src, flip_tgt) = direction_to_pair(flipped_direction);
                let retry_key = TranslationCacheKey::for_langs(
                    ai_config,
                    flip_src,
                    flip_tgt,
                    req.tech_safe,
                    &outbound_text,
                    req.tone,
                );
                let retry_raw = match self.cache_get(&retry_key) {
                    Some(cached) => cached,
                    None => {
                        let fetched = run_cancellable(
                            &token,
                            req.req_id,
                            runner(
                                outbound_text,
                                flip_src.to_owned(),
                                flip_tgt.to_owned(),
                                req.tone,
                            ),
                        )
                        .await?;
                        self.cache_insert(retry_key, fetched.clone());
                        fetched
                    }
                };
                let retry_restored =
                    restore_if_needed(&retry_raw.translated_text, protected.as_ref());
                if !retry_restored.trim().eq_ignore_ascii_case(cleaned.trim()) {
                    effective_direction = flipped_direction;
                    detected_direction = Some(effective_direction);
                    raw_output = retry_raw;
                }
            }

            let (final_src, final_tgt) = direction_to_pair(effective_direction);
            let final_masked = if ai_config.provider == TranslationProvider::Gtx
                && effective_direction == Direction::IdEn
            {
                tone_style::apply_english_tone(&raw_output.translated_text, req.tone)
            } else {
                raw_output.translated_text
            };
            let translated_text = restore_if_needed(&final_masked, protected.as_ref());

            return Ok(TranslateResponse {
                req_id: req.req_id,
                translated_text,
                detected_direction,
                detected_source_lang: Some(
                    raw_output
                        .detected_source_lang
                        .unwrap_or_else(|| final_src.to_owned()),
                ),
                effective_target_lang: Some(final_tgt.to_owned()),
                phonetic: raw_output.phonetic,
                part_of_speech: raw_output.part_of_speech,
                lexicon: raw_output.lexicon,
                provider_used: Some(provider_display_label(ai_config)),
                used_fallback: false,
            });
        }

        let (fallback_src, fallback_tgt) = direction_to_pair(req.direction);
        let req_source = req
            .source_lang
            .as_deref()
            .and_then(|s| normalize_language_code(s, true))
            .unwrap_or_else(|| fallback_src.to_owned());
        let mut effective_target = req
            .target_lang
            .as_deref()
            .and_then(|t| normalize_language_code(t, false))
            .unwrap_or_else(|| fallback_tgt.to_owned());

        let mut secondary = normalize_language_code(secondary_target_lang, false)
            .unwrap_or_else(|| DEFAULT_SECONDARY_TARGET_LANG.to_owned());
        if secondary == effective_target {
            secondary = if effective_target == "en" {
                "id".to_owned()
            } else {
                "en".to_owned()
            };
        }

        let mut query_source = req_source.clone();
        if req_source == "auto"
            && ai_config.provider != TranslationProvider::Gtx
            && (effective_target == "id" || effective_target == "en")
            && !direction_locked_by_user
        {
            if let Some(suggested) = lang_detect::suggest_direction(&cleaned, false) {
                let (detected_src, _) = direction_to_pair(suggested);
                if detected_src == effective_target {
                    query_source = detected_src.to_owned();
                    effective_target = secondary.clone();
                } else if suggested == Direction::EnId || suggested == Direction::IdEn {
                    query_source = detected_src.to_owned();
                }
            }
        }

        let first_key = TranslationCacheKey::for_langs(
            ai_config,
            &query_source,
            &effective_target,
            req.tech_safe,
            &outbound_text,
            req.tone,
        );
        let mut raw_output = match self.cache_get(&first_key) {
            Some(cached) => cached,
            None => {
                let fetched = run_cancellable(
                    &token,
                    req.req_id,
                    runner(
                        outbound_text.clone(),
                        query_source.clone(),
                        effective_target.clone(),
                        req.tone,
                    ),
                )
                .await?;
                self.cache_insert(first_key, fetched.clone());
                fetched
            }
        };

        let mut detected_source = raw_output
            .detected_source_lang
            .clone()
            .or_else(|| (query_source != "auto").then(|| query_source.clone()));

        if req_source == "auto" {
            if let Some(ref det) = detected_source {
                if det.eq_ignore_ascii_case(&effective_target)
                    && !secondary.eq_ignore_ascii_case(&effective_target)
                {
                    let flip_source = det.clone();
                    let flip_target = secondary.clone();
                    let retry_key = TranslationCacheKey::for_langs(
                        ai_config,
                        &flip_source,
                        &flip_target,
                        req.tech_safe,
                        &outbound_text,
                        req.tone,
                    );
                    let retry_raw = match self.cache_get(&retry_key) {
                        Some(cached) => cached,
                        None => {
                            let fetched = run_cancellable(
                                &token,
                                req.req_id,
                                runner(
                                    outbound_text,
                                    flip_source.clone(),
                                    flip_target.clone(),
                                    req.tone,
                                ),
                            )
                            .await?;
                            self.cache_insert(retry_key, fetched.clone());
                            fetched
                        }
                    };
                    effective_target = flip_target;
                    detected_source = retry_raw.detected_source_lang.clone().or(Some(flip_source));
                    raw_output = retry_raw;
                }
            }
        }

        let final_masked =
            if ai_config.provider == TranslationProvider::Gtx && effective_target == "en" {
                tone_style::apply_english_tone(&raw_output.translated_text, req.tone)
            } else {
                raw_output.translated_text
            };
        let translated_text = restore_if_needed(&final_masked, protected.as_ref());

        let resolved_src = detected_source.as_deref().unwrap_or(query_source.as_str());
        let detected_direction = pair_to_direction(resolved_src, &effective_target);

        Ok(TranslateResponse {
            req_id: req.req_id,
            translated_text,
            detected_direction,
            detected_source_lang: detected_source,
            effective_target_lang: Some(effective_target),
            phonetic: raw_output.phonetic,
            part_of_speech: raw_output.part_of_speech,
            lexicon: raw_output.lexicon,
            provider_used: Some(provider_display_label(ai_config)),
            used_fallback: false,
        })
    }

    /// Runs a background translation (e.g. from the Mini-Capsule `Save Word` button) without
    /// registering in [`CancellationRegistry`], so it never cancels or gets cancelled by `TranslateView`.
    #[allow(
        clippy::too_many_arguments,
        reason = "public multi-language background translation API used by src-tauri"
    )]
    pub async fn translate_background(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
        tech_safe: bool,
        ai_config: &AiProviderConfig,
        secondary_target_lang: &str,
        custom_glossary: &[GlossaryRule],
    ) -> Result<TranslateResponse, GlissError> {
        validate_text_length(text)?;
        let cleaned = sanitizer::clean_source_text(text);
        if cleaned.trim().is_empty() {
            return Err(GlissError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }

        let protected = if tech_safe {
            Some(tech_shield::protect_tokens_with_glossary(
                &cleaned,
                custom_glossary,
            ))
        } else {
            None
        };
        let outbound_text = protected
            .as_ref()
            .map(|shield| shield.masked_text.clone())
            .unwrap_or_else(|| cleaned.clone());

        let req_source =
            normalize_language_code(source_lang, true).unwrap_or_else(|| "auto".to_owned());
        let mut effective_target =
            normalize_language_code(target_lang, false).unwrap_or_else(|| "id".to_owned());
        let mut secondary = normalize_language_code(secondary_target_lang, false)
            .unwrap_or_else(|| DEFAULT_SECONDARY_TARGET_LANG.to_owned());
        if secondary == effective_target {
            secondary = if effective_target == "en" {
                "id".to_owned()
            } else {
                "en".to_owned()
            };
        }

        let query_source = req_source.clone();
        let cache_key = TranslationCacheKey::for_langs(
            ai_config,
            &query_source,
            &effective_target,
            tech_safe,
            &outbound_text,
            ReplyTone::Casual,
        );
        let mut used_fallback = false;
        let mut raw_output = match self.cache_get(&cache_key) {
            Some(cached) => cached,
            None => {
                let timeout_secs = llm_client::provider_timeout_secs(ai_config.provider).max(10);
                let (fetched, fell_back) = tokio::time::timeout(
                    Duration::from_secs(timeout_secs),
                    self.run_provider_with_optional_fallback(
                        &outbound_text,
                        &query_source,
                        &effective_target,
                        ReplyTone::Casual,
                        tech_safe,
                        ai_config,
                        custom_glossary,
                    ),
                )
                .await
                .map_err(|_| {
                    GlissError::new(
                        ErrorCode::Network,
                        "Background translation timed out. Please try again.",
                    )
                })??;
                used_fallback = fell_back;
                if !fell_back {
                    self.cache_insert(cache_key, fetched.clone());
                }
                fetched
            }
        };

        let mut detected_source = raw_output
            .detected_source_lang
            .clone()
            .or_else(|| (query_source != "auto").then(|| query_source.clone()));

        if req_source == "auto" {
            if let Some(ref det) = detected_source {
                if det.eq_ignore_ascii_case(&effective_target)
                    && !secondary.eq_ignore_ascii_case(&effective_target)
                {
                    let flip_source = det.clone();
                    let flip_target = secondary.clone();
                    let retry_key = TranslationCacheKey::for_langs(
                        ai_config,
                        &flip_source,
                        &flip_target,
                        tech_safe,
                        &outbound_text,
                        ReplyTone::Casual,
                    );
                    let retry_raw = match self.cache_get(&retry_key) {
                        Some(cached) => cached,
                        None => {
                            let timeout_secs =
                                llm_client::provider_timeout_secs(ai_config.provider).max(10);
                            let (fetched, fell_back) = tokio::time::timeout(
                                Duration::from_secs(timeout_secs),
                                self.run_provider_with_optional_fallback(
                                    &outbound_text,
                                    &flip_source,
                                    &flip_target,
                                    ReplyTone::Casual,
                                    tech_safe,
                                    ai_config,
                                    custom_glossary,
                                ),
                            )
                            .await
                            .map_err(|_| {
                                GlissError::new(
                                    ErrorCode::Network,
                                    "Background translation timed out. Please try again.",
                                )
                            })??;
                            used_fallback |= fell_back;
                            if !fell_back {
                                self.cache_insert(retry_key, fetched.clone());
                            }
                            fetched
                        }
                    };
                    effective_target = flip_target;
                    detected_source = retry_raw.detected_source_lang.clone().or(Some(flip_source));
                    raw_output = retry_raw;
                }
            }
        }

        let translated_text = restore_if_needed(&raw_output.translated_text, protected.as_ref());
        let resolved_src = detected_source.as_deref().unwrap_or(query_source.as_str());
        let detected_direction = pair_to_direction(resolved_src, &effective_target);
        let provider_used = if used_fallback {
            "Google GTX".to_owned()
        } else {
            provider_display_label(ai_config)
        };

        Ok(TranslateResponse {
            req_id: 0,
            translated_text,
            detected_direction,
            detected_source_lang: detected_source,
            effective_target_lang: Some(effective_target),
            phonetic: raw_output.phonetic,
            part_of_speech: raw_output.part_of_speech,
            lexicon: raw_output.lexicon,
            provider_used: Some(provider_used),
            used_fallback,
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal helper dispatching across GTX/DeepL/LLM with optional fallback"
    )]
    async fn run_provider_with_optional_fallback(
        &self,
        payload: &str,
        src: &str,
        tgt: &str,
        tone: ReplyTone,
        preserve_placeholders: bool,
        ai_config: &AiProviderConfig,
        custom_glossary: &[GlossaryRule],
    ) -> Result<(ProviderTranslation, bool), GlissError> {
        match self
            .run_provider_direct(
                payload,
                src,
                tgt,
                tone,
                preserve_placeholders,
                ai_config,
                custom_glossary,
            )
            .await
        {
            Ok(output) => Ok((output, false)),
            Err(primary_err) if should_fallback_to_gtx(ai_config, &primary_err) => {
                tracing::warn!(
                    provider = %provider_display_label(ai_config),
                    error_code = ?primary_err.code,
                    error = %primary_err.message,
                    "Primary translation provider failed; falling back to Google GTX"
                );
                let fallback = self.gtx.translate_langs(payload, src, tgt).await?.into();
                Ok((fallback, true))
            }
            Err(err) => Err(err),
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal provider dispatch forwarding distinct translation request fields"
    )]
    async fn run_provider_direct(
        &self,
        payload: &str,
        src: &str,
        tgt: &str,
        tone: ReplyTone,
        preserve_placeholders: bool,
        ai_config: &AiProviderConfig,
        custom_glossary: &[GlossaryRule],
    ) -> Result<ProviderTranslation, GlissError> {
        match ai_config.provider {
            TranslationProvider::Gtx => {
                Ok(self.gtx.translate_langs(payload, src, tgt).await?.into())
            }
            TranslationProvider::Deepl => {
                let runtime_secret = self.resolve_runtime_api_key(ai_config)?;
                self.deepl
                    .translate_langs_with_secret(
                        payload,
                        src,
                        tgt,
                        tone,
                        ai_config,
                        runtime_secret.as_ref(),
                    )
                    .await
            }
            TranslationProvider::OpenaiCompatible
            | TranslationProvider::Gemini
            | TranslationProvider::Ollama => {
                let runtime_secret = self.resolve_runtime_api_key(ai_config)?;
                self.llm
                    .translate_rich(LlmTranslateParams {
                        text: payload,
                        source_lang: src,
                        target_lang: tgt,
                        tone,
                        config: ai_config,
                        api_key_override: runtime_secret.as_ref(),
                        preserve_placeholders,
                        custom_glossary,
                    })
                    .await
            }
        }
    }
}

fn should_fallback_to_gtx(ai_config: &AiProviderConfig, err: &GlissError) -> bool {
    ai_config.provider != TranslationProvider::Gtx
        && ai_config.fallback_to_gtx
        && !matches!(
            err.code,
            ErrorCode::Cancelled | ErrorCode::EmptyInput | ErrorCode::InvalidInput
        )
}

fn flip_direction(direction: Direction) -> Direction {
    match direction {
        Direction::EnId => Direction::IdEn,
        Direction::IdEn => Direction::EnId,
    }
}

fn has_alphabetic_natural_words(cleaned: &str) -> bool {
    let stripped = tech_shield::strip_tech_tokens(cleaned);
    stripped
        .split(|ch: char| !ch.is_alphabetic())
        .any(|word| !word.is_empty())
}

fn restore_if_needed(raw_text: &str, protected: Option<&tech_shield::ProtectedText>) -> String {
    match protected {
        Some(shield) => tech_shield::restore_tokens(raw_text, shield),
        None => raw_text.to_owned(),
    }
}

async fn run_cancellable<Fut>(
    token: &CancellationToken,
    req_id: u64,
    provider_fut: Fut,
) -> Result<ProviderTranslation, GlissError>
where
    Fut: Future<Output = Result<ProviderTranslation, GlissError>>,
{
    let raw_output = tokio::select! {
        biased;
        () = token.cancelled() => {
            return Err(GlissError::new(
                ErrorCode::Cancelled,
                format!("Translation request {req_id} was cancelled."),
            ));
        }
        result = provider_fut => result?,
    };

    if token.is_cancelled() {
        return Err(GlissError::new(
            ErrorCode::Cancelled,
            format!("Translation request {req_id} was cancelled."),
        ));
    }

    Ok(raw_output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::time::Duration;

    fn sample_req(req_id: u64, text: &str) -> TranslateRequest {
        TranslateRequest {
            req_id,
            text: text.to_owned(),
            direction: Direction::EnId,
            tech_safe: true,
            tone: ReplyTone::Casual,
            direction_locked: false,
            source_lang: None,
            target_lang: None,
        }
    }

    #[tokio::test]
    async fn empty_or_whitespace_input_returns_empty_input_without_calling_provider() {
        let service = TranslatorService::new().expect("service");
        let calls = Arc::new(AtomicUsize::new(0));

        for text in ["", "   \n\t  "] {
            let calls_clone = Arc::clone(&calls);
            let err = service
                .translate_with_runner(sample_req(1, text), false, move |_, _, _| {
                    let calls_inner = Arc::clone(&calls_clone);
                    async move {
                        calls_inner.fetch_add(1, AtomicOrdering::SeqCst);
                        Ok(ProviderTranslation {
                            translated_text: "never".to_owned(),
                            phonetic: None,
                            part_of_speech: None,
                            ..Default::default()
                        })
                    }
                })
                .await
                .expect_err("must reject empty input");

            assert_eq!(err.code, ErrorCode::EmptyInput);
        }

        assert_eq!(calls.load(AtomicOrdering::SeqCst), 0);
    }

    #[tokio::test]
    async fn pipeline_sanitizes_protects_and_restores_tokens_with_drift() {
        let service = TranslatorService::new().expect("service");
        let req = sample_req(
            10,
            "Ensure the re-\ntry handler is idempotent\nwith --workspace-status.",
        );

        let resp = service
            .translate_with_runner(req, false, |masked, dir, tone| async move {
                assert_eq!(dir, Direction::EnId);
                assert_eq!(tone, ReplyTone::Casual);
                assert_eq!(
                    masked,
                    "Ensure the <__GL_0__> is <__GL_1__> with <__GL_2__>."
                );
                Ok(ProviderTranslation {
                    translated_text:
                        "Pastikan <__gl_0__> bersifat < __GL_1__ > dengan <__GL_ 2 __>.".to_owned(),
                    phonetic: None,
                    part_of_speech: None,
                    ..Default::default()
                })
            })
            .await
            .expect("pipeline ok");

        assert_eq!(resp.req_id, 10);
        assert_eq!(
            resp.translated_text,
            "Pastikan retry handler bersifat idempotent dengan --workspace-status."
        );
        assert_eq!(resp.detected_direction, Some(Direction::EnId));
    }

    #[tokio::test]
    async fn explicit_cancel_aborts_in_flight_request_cleanly() {
        let service = TranslatorService::new().expect("service");
        let service_for_task = service.clone();
        let started = Arc::new(tokio::sync::Notify::new());
        let started_signal = Arc::clone(&started);

        let handle = tokio::spawn(async move {
            service_for_task
                .translate_with_runner(
                    sample_req(42, "Please translate this sentence."),
                    false,
                    move |_, _, _| {
                        let sig = Arc::clone(&started_signal);
                        async move {
                            sig.notify_one();
                            tokio::time::sleep(Duration::from_secs(10)).await;
                            Ok(ProviderTranslation {
                                translated_text: "too late".to_owned(),
                                phonetic: None,
                                part_of_speech: None,
                                detected_source_lang: None,
                                lexicon: None,
                            })
                        }
                    },
                )
                .await
        });

        started.notified().await;
        assert!(service.cancel(42));

        let err = handle
            .await
            .expect("join")
            .expect_err("must cancel cleanly");
        assert_eq!(err.code, ErrorCode::Cancelled);
        assert_eq!(service.registry().active_req_id(), None);
    }

    #[tokio::test]
    async fn newer_request_cancels_prior_in_flight_request() {
        let service = TranslatorService::new().expect("service");
        let first_started = Arc::new(tokio::sync::Notify::new());
        let first_signal = Arc::clone(&first_started);
        let svc_one = service.clone();

        let first = tokio::spawn(async move {
            svc_one
                .translate_with_runner(
                    sample_req(100, "First request in flight."),
                    true,
                    move |_, _, _| {
                        let sig = Arc::clone(&first_signal);
                        async move {
                            sig.notify_one();
                            tokio::time::sleep(Duration::from_secs(10)).await;
                            Ok(ProviderTranslation {
                                translated_text: "stale".to_owned(),
                                phonetic: None,
                                part_of_speech: None,
                                detected_source_lang: None,
                                lexicon: None,
                            })
                        }
                    },
                )
                .await
        });

        first_started.notified().await;
        assert_eq!(service.registry().active_req_id(), Some(100));

        let second = service
            .translate_with_runner(
                sample_req(101, "Second newer request."),
                true,
                |_, _, _| async move {
                    Ok(ProviderTranslation {
                        translated_text: "Permintaan kedua yang lebih baru.".to_owned(),
                        phonetic: None,
                        part_of_speech: None,
                        detected_source_lang: None,
                        lexicon: None,
                    })
                },
            )
            .await
            .expect("second must succeed");

        assert_eq!(second.req_id, 101);
        assert_eq!(second.detected_direction, None);

        let first_err = first
            .await
            .expect("join first")
            .expect_err("first must be cancelled");
        assert_eq!(first_err.code, ErrorCode::Cancelled);
        assert_eq!(service.registry().active_req_id(), None);
    }

    #[tokio::test]
    async fn auto_overrides_stale_request_direction_when_unlocked() {
        let service = TranslatorService::new().expect("service");
        let mut req = sample_req(
            200,
            "None. Existing layout and schema contracts remain fully backwards compatible.",
        );
        // Stale direction from previous session (IdEn) should be overridden to EnId.
        req.direction = Direction::IdEn;

        let seen_dirs = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_dirs);

        let resp = service
            .translate_with_runner(req, false, move |_, dir, _| {
                let seen = Arc::clone(&seen_clone);
                async move {
                    seen.lock().expect("lock").push(dir);
                    Ok(ProviderTranslation {
                        translated_text:
                            "Tidak ada. Kontrak tata letak dan skema yang ada tetap sepenuhnya kompatibel mundur."
                                .to_owned(),
                        phonetic: None,
                        part_of_speech: None,
                        detected_source_lang: None,
                        lexicon: None,
                    })
                }
            })
            .await
            .expect("ok");

        assert_eq!(
            seen_dirs.lock().expect("lock").as_slice(),
            &[Direction::EnId]
        );
        assert_eq!(resp.detected_direction, Some(Direction::EnId));
    }

    #[tokio::test]
    async fn identical_output_safety_net_flips_direction_once_and_restores_tokens() {
        let service = TranslatorService::new().expect("service");
        let mut req = sample_req(201, "Compatible `schema_v2`");
        // Ambiguous short text (< 2 natural words after stripping `schema_v2`) sent with wrong IdEn direction.
        req.direction = Direction::IdEn;

        let seen_dirs = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_dirs);

        let resp = service
            .translate_with_runner(req, false, move |masked, dir, _| {
                let seen = Arc::clone(&seen_clone);
                async move {
                    seen.lock().expect("lock").push(dir);
                    let out = match dir {
                        // Wrong direction echoes input verbatim.
                        Direction::IdEn => masked,
                        // Flipped direction produces real translation while preserving placeholder.
                        Direction::EnId => masked.replace("Compatible", "Kompatibel"),
                    };
                    Ok(ProviderTranslation {
                        translated_text: out,
                        phonetic: None,
                        part_of_speech: None,
                        detected_source_lang: None,
                        lexicon: None,
                    })
                }
            })
            .await
            .expect("ok");

        assert_eq!(
            seen_dirs.lock().expect("lock").as_slice(),
            &[Direction::IdEn, Direction::EnId]
        );
        assert_eq!(resp.translated_text, "Kompatibel `schema_v2`");
        assert_eq!(resp.detected_direction, Some(Direction::EnId));
    }

    #[tokio::test]
    async fn direction_locked_true_prevents_auto_override_and_identical_flip_retry() {
        let service = TranslatorService::new().expect("service");
        let mut req = sample_req(202, "Existing contracts remain fully compatible.");
        req.direction = Direction::IdEn;
        req.direction_locked = true;

        let seen_dirs = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen_dirs);

        let resp = service
            .translate_with_runner(req, true, move |masked, dir, _| {
                let seen = Arc::clone(&seen_clone);
                async move {
                    seen.lock().expect("lock").push(dir);
                    Ok(ProviderTranslation {
                        translated_text: masked,
                        phonetic: None,
                        part_of_speech: None,
                        detected_source_lang: None,
                        lexicon: None,
                    })
                }
            })
            .await
            .expect("ok");

        assert_eq!(
            seen_dirs.lock().expect("lock").as_slice(),
            &[Direction::IdEn]
        );
        assert_eq!(resp.detected_direction, None);
        assert_eq!(
            resp.translated_text,
            "Existing contracts remain fully compatible."
        );
    }

    #[tokio::test]
    async fn repeated_translation_hits_ram_cache_without_calling_runner_twice() {
        let service = TranslatorService::new().expect("service");
        let calls = Arc::new(AtomicUsize::new(0));

        for req_id in [301, 302] {
            let calls_clone = Arc::clone(&calls);
            let resp = service
                .translate_with_runner(
                    sample_req(req_id, "Check the connection settings."),
                    true,
                    move |_, _, _| {
                        let calls_inner = Arc::clone(&calls_clone);
                        async move {
                            calls_inner.fetch_add(1, AtomicOrdering::SeqCst);
                            Ok(ProviderTranslation {
                                translated_text: "Periksa pengaturan koneksi.".to_owned(),
                                phonetic: None,
                                part_of_speech: None,
                                detected_source_lang: None,
                                lexicon: None,
                            })
                        }
                    },
                )
                .await
                .expect("cached translation ok");
            assert_eq!(resp.req_id, req_id);
            assert_eq!(resp.translated_text, "Periksa pengaturan koneksi.");
        }

        assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
    }

    #[tokio::test]
    async fn gtx_cache_reuses_raw_output_across_casual_and_formal_tone_switches() {
        let service = TranslatorService::new().expect("service");
        let calls = Arc::new(AtomicUsize::new(0));

        let mut casual_req = sample_req(401, "Halo, saya tidak bisa memeriksa masalah ini.");
        casual_req.direction = Direction::IdEn;
        casual_req.tone = ReplyTone::Casual;
        casual_req.direction_locked = true;

        let calls_casual = Arc::clone(&calls);
        let casual_resp = service
            .translate_with_runner(casual_req, true, move |_, _, _| {
                let calls_inner = Arc::clone(&calls_casual);
                async move {
                    calls_inner.fetch_add(1, AtomicOrdering::SeqCst);
                    Ok(ProviderTranslation {
                        translated_text: "Hello, I cannot review this issue.".to_owned(),
                        phonetic: None,
                        part_of_speech: None,
                        detected_source_lang: None,
                        lexicon: None,
                    })
                }
            })
            .await
            .expect("casual ok");

        let mut formal_req = sample_req(402, "Halo, saya tidak bisa memeriksa masalah ini.");
        formal_req.direction = Direction::IdEn;
        formal_req.tone = ReplyTone::Formal;
        formal_req.direction_locked = true;

        let calls_formal = Arc::clone(&calls);
        let formal_resp = service
            .translate_with_runner(formal_req, true, move |_, _, _| {
                let calls_inner = Arc::clone(&calls_formal);
                async move {
                    calls_inner.fetch_add(1, AtomicOrdering::SeqCst);
                    Ok(ProviderTranslation {
                        translated_text: "SHOULD_NOT_BE_CALLED".to_owned(),
                        phonetic: None,
                        part_of_speech: None,
                        detected_source_lang: None,
                        lexicon: None,
                    })
                }
            })
            .await
            .expect("formal ok");

        assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(
            casual_resp.translated_text,
            "Hey, I can't check this issue."
        );
        assert_eq!(
            formal_resp.translated_text,
            "Hello, I cannot review this issue."
        );
        assert_ne!(casual_resp.translated_text, formal_resp.translated_text);
    }

    #[test]
    fn translation_cache_evicts_oldest_entry_beyond_max_capacity() {
        let mut cache = TranslationCache::default();
        let cfg = AiProviderConfig::default();

        for idx in 0..=MAX_TRANSLATION_CACHE_ENTRIES {
            let key = TranslationCacheKey::new(
                &cfg,
                Direction::EnId,
                true,
                &format!("phrase-{idx}"),
                ReplyTone::Casual,
            );
            cache.insert(
                key,
                ProviderTranslation {
                    translated_text: format!("translated-{idx}"),
                    phonetic: None,
                    part_of_speech: None,
                    ..Default::default()
                },
            );
        }

        assert_eq!(cache.len(), MAX_TRANSLATION_CACHE_ENTRIES);

        let oldest_key =
            TranslationCacheKey::new(&cfg, Direction::EnId, true, "phrase-0", ReplyTone::Casual);
        let second_key =
            TranslationCacheKey::new(&cfg, Direction::EnId, true, "phrase-1", ReplyTone::Casual);
        let newest_key = TranslationCacheKey::new(
            &cfg,
            Direction::EnId,
            true,
            &format!("phrase-{MAX_TRANSLATION_CACHE_ENTRIES}"),
            ReplyTone::Casual,
        );

        assert_eq!(cache.get(&oldest_key), None);
        assert_eq!(
            cache.get(&second_key).map(|v| v.translated_text),
            Some("translated-1".to_owned())
        );
        assert_eq!(
            cache.get(&newest_key).map(|v| v.translated_text),
            Some(format!("translated-{MAX_TRANSLATION_CACHE_ENTRIES}"))
        );
    }

    #[test]
    fn cache_key_separates_llm_tone_model_and_endpoint_while_sharing_gtx_tone() {
        let gtx_cfg = AiProviderConfig::default();
        let gtx_casual =
            TranslationCacheKey::new(&gtx_cfg, Direction::IdEn, true, "halo", ReplyTone::Casual);
        let gtx_formal =
            TranslationCacheKey::new(&gtx_cfg, Direction::IdEn, true, "halo", ReplyTone::Formal);
        assert_eq!(gtx_casual, gtx_formal);

        let gemini_cfg = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            model: "gemini-2.5-flash".to_owned(),
            ..Default::default()
        };
        let llm_casual = TranslationCacheKey::new(
            &gemini_cfg,
            Direction::IdEn,
            true,
            "halo",
            ReplyTone::Casual,
        );
        let llm_formal = TranslationCacheKey::new(
            &gemini_cfg,
            Direction::IdEn,
            true,
            "halo",
            ReplyTone::Formal,
        );
        assert_ne!(llm_casual, llm_formal);
        assert_ne!(gtx_casual, llm_casual);
    }

    #[tokio::test]
    async fn multi_language_auto_detect_and_smart_secondary_flip_work() {
        let service = TranslatorService::new().expect("service");
        let cfg = AiProviderConfig::default();

        // 1. Auto-detect Japanese -> Indonesian
        let mut req_ja = sample_req(501, "こんにちは世界");
        req_ja.source_lang = Some("auto".to_owned());
        req_ja.target_lang = Some("id".to_owned());

        let resp_ja = service
            .translate_with_langs_runner(req_ja, &cfg, false, "en", |_, src, tgt, _| async move {
                assert_eq!(src, "auto");
                assert_eq!(tgt, "id");
                Ok(ProviderTranslation {
                    translated_text: "Halo dunia".to_owned(),
                    detected_source_lang: Some("ja".to_owned()),
                    ..Default::default()
                })
            })
            .await
            .expect("ja -> id");
        assert_eq!(resp_ja.detected_source_lang.as_deref(), Some("ja"));
        assert_eq!(resp_ja.effective_target_lang.as_deref(), Some("id"));
        assert_eq!(resp_ja.detected_direction, None);

        // 2. Smart Auto-Target Flip: user typed Indonesian while target was `id` -> flips once to `en` + Casual tone!
        let mut req_id = sample_req(502, "Halo, saya tidak bisa cek log sekarang.");
        req_id.source_lang = Some("auto".to_owned());
        req_id.target_lang = Some("id".to_owned());

        let pairs = Arc::new(Mutex::new(Vec::new()));
        let pairs_clone = Arc::clone(&pairs);
        let resp_id = service
            .translate_with_langs_runner(req_id, &cfg, false, "en", move |_, src, tgt, _| {
                let p = Arc::clone(&pairs_clone);
                async move {
                    p.lock().unwrap().push((src.clone(), tgt.clone()));
                    if tgt == "id" {
                        Ok(ProviderTranslation {
                            translated_text: "Halo, saya tidak bisa cek log sekarang.".to_owned(),
                            detected_source_lang: Some("id".to_owned()),
                            ..Default::default()
                        })
                    } else {
                        Ok(ProviderTranslation {
                            translated_text: "Hello, I cannot review the logs now.".to_owned(),
                            detected_source_lang: Some("id".to_owned()),
                            ..Default::default()
                        })
                    }
                }
            })
            .await
            .expect("smart flip");

        assert_eq!(
            pairs.lock().unwrap().as_slice(),
            &[
                ("auto".to_owned(), "id".to_owned()),
                ("id".to_owned(), "en".to_owned())
            ]
        );
        assert_eq!(resp_id.detected_source_lang.as_deref(), Some("id"));
        assert_eq!(resp_id.effective_target_lang.as_deref(), Some("en"));
        assert_eq!(resp_id.detected_direction, Some(Direction::IdEn));
        assert_eq!(resp_id.translated_text, "Hey, I can't check the logs now.");
    }

    #[tokio::test]
    async fn inspect_single_word_does_not_cancel_inflight_translation_and_custom_glossary_applies()
    {
        let service = TranslatorService::new().expect("service");
        let cfg = AiProviderConfig::default();

        let started = Arc::new(tokio::sync::Notify::new());
        let started_signal = Arc::clone(&started);
        let release = Arc::new(tokio::sync::Notify::new());
        let release_signal = Arc::clone(&release);

        let rules = vec![GlossaryRule {
            term: "retry handler".to_owned(),
            replacement: "Handler Ulang".to_owned(),
        }];
        let service_clone = service.clone();
        let cfg_clone = cfg.clone();
        let main_task = tokio::spawn(async move {
            service_clone
                .translate_with_langs_and_glossary_runner(
                    sample_req(700, "Check the retry handler first."),
                    &cfg_clone,
                    true,
                    "en",
                    &rules,
                    move |masked, _, _, _| {
                        let s = Arc::clone(&started_signal);
                        let r = Arc::clone(&release_signal);
                        async move {
                            s.notify_one();
                            r.notified().await;
                            Ok(ProviderTranslation {
                                translated_text: masked.replace("Check the", "Periksa"),
                                ..Default::default()
                            })
                        }
                    },
                )
                .await
        });

        started.notified().await;
        assert_eq!(service.registry().active_req_id(), Some(700));

        // Inspecting a clicked word concurrently MUST NOT cancel active_req_id 700.
        let inspected = service
            .inspect_single_word_with_runner("Periksa", "id", "en", &cfg, |word, _, _| async move {
                Ok(ProviderTranslation {
                    translated_text: format!("Check ({word})"),
                    phonetic: Some("/pə.rik.sa/".to_owned()),
                    part_of_speech: Some("verb".to_owned()),
                    detected_source_lang: Some("id".to_owned()),
                    ..Default::default()
                })
            })
            .await
            .expect("inspect succeeds");
        assert_eq!(inspected.word, "Periksa");
        assert_eq!(inspected.translated_text, "Check (Periksa)");
        assert_eq!(service.registry().active_req_id(), Some(700));

        release.notify_one();
        let main_resp = main_task.await.expect("join").expect("main succeeds");
        assert!(main_resp.translated_text.contains("Handler Ulang"));
    }

    #[tokio::test]
    async fn rejects_input_over_max_translate_chars_without_calling_provider() {
        let service = TranslatorService::new().expect("service");
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_inner = Arc::clone(&calls);

        let too_long = "a".repeat(MAX_TRANSLATE_CHARS + 1);
        let err = service
            .translate_with_runner(sample_req(900, &too_long), true, move |_, _, _| {
                let c = Arc::clone(&calls_inner);
                async move {
                    c.fetch_add(1, AtomicOrdering::SeqCst);
                    Ok(ProviderTranslation::default())
                }
            })
            .await
            .expect_err("over-limit input must fail");
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(calls.load(AtomicOrdering::SeqCst), 0);

        let exact = "b".repeat(MAX_TRANSLATE_CHARS);
        assert!(validate_text_length(&exact).is_ok());
    }

    #[tokio::test]
    async fn translator_service_resolves_api_key_from_secret_store() {
        use crate::secrets::MemorySecretStore;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let store = Arc::new(MemorySecretStore::new());
        store
            .set_secret(
                AI_API_KEY_ACCOUNT,
                &SecretString::from("sk-from-memory-store"),
            )
            .expect("store secret");

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let mut raw = Vec::new();
            loop {
                match s.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let header = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                            let len = header
                                .lines()
                                .find_map(|line| line.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            if raw.len() >= pos + 4 + len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let req_text = String::from_utf8_lossy(&raw).into_owned();
            let body = r#"{"choices":[{"message":{"content":"Halo dari secret store"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
            req_text
        });

        let service = TranslatorService::with_secret_store(store).expect("service");
        let redacted_cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: format!("http://{addr}/v1"),
            model: "gpt-4o-mini".to_owned(),
            api_key: String::new(),
            has_api_key: true,
            fallback_to_gtx: true,
        };
        let resp = service
            .translate_background("Hello world", "en", "id", false, &redacted_cfg, "en", &[])
            .await
            .expect("translate_background should succeed using secret store");
        assert_eq!(resp.translated_text, "Halo dari secret store");
        assert_eq!(resp.provider_used.as_deref(), Some("OpenAI-Compatible"));
        assert!(!resp.used_fallback);

        let received = server.await.unwrap();
        assert!(
            received
                .to_ascii_lowercase()
                .contains("authorization: bearer sk-from-memory-store"),
            "missing bearer token from secret store: {received}"
        );
    }

    #[tokio::test]
    async fn smart_fallback_runs_when_enabled_skips_when_disabled_and_never_on_cancel() {
        let service = TranslatorService::new().expect("service");
        let deepl_on = AiProviderConfig {
            provider: TranslationProvider::Deepl,
            fallback_to_gtx: true,
            ..AiProviderConfig::default()
        };

        // 1. Primary fails with Network error + fallback_to_gtx = true -> falls back to Google GTX.
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let fc = Arc::clone(&fallback_calls);
        let resp = service
            .translate_with_fallback_runners(
                sample_req(1001, "Hello"),
                &deepl_on,
                true,
                "en",
                &[],
                |_, _, _, _| async move {
                    Err(GlissError::new(ErrorCode::Network, "DeepL 429 rate limit"))
                },
                move |_, _, _, _| {
                    let c = Arc::clone(&fc);
                    async move {
                        c.fetch_add(1, AtomicOrdering::SeqCst);
                        Ok(ProviderTranslation {
                            translated_text: "Halo".to_owned(),
                            detected_source_lang: Some("en".to_owned()),
                            ..Default::default()
                        })
                    }
                },
            )
            .await
            .expect("fallback should succeed");
        assert_eq!(resp.translated_text, "Halo");
        assert_eq!(resp.provider_used.as_deref(), Some("Google GTX"));
        assert!(resp.used_fallback);
        assert_eq!(fallback_calls.load(AtomicOrdering::SeqCst), 1);

        // Primary cache key must NOT have been polluted by GTX fallback result.
        let primary_key =
            TranslationCacheKey::new(&deepl_on, Direction::EnId, true, "Hello", ReplyTone::Casual);
        assert!(service.cache_get(&primary_key).is_none());

        // 2. Primary succeeds -> provider_used = "DeepL", used_fallback = false.
        let ok_resp = service
            .translate_with_fallback_runners(
                sample_req(1002, "Hello"),
                &deepl_on,
                true,
                "en",
                &[],
                |_, _, _, _| async move {
                    Ok(ProviderTranslation {
                        translated_text: "Hai".to_owned(),
                        detected_source_lang: Some("en".to_owned()),
                        ..Default::default()
                    })
                },
                |_, _, _, _| async move { panic!("GTX fallback must not be called on success") },
            )
            .await
            .expect("primary should succeed");
        assert_eq!(ok_resp.translated_text, "Hai");
        assert_eq!(ok_resp.provider_used.as_deref(), Some("DeepL"));
        assert!(!ok_resp.used_fallback);

        // 3. fallback_to_gtx = false -> returns primary error without invoking GTX.
        let deepl_off = AiProviderConfig {
            provider: TranslationProvider::Deepl,
            fallback_to_gtx: false,
            ..AiProviderConfig::default()
        };
        let err_off = service
            .translate_with_fallback_runners(
                sample_req(1003, "World"),
                &deepl_off,
                true,
                "en",
                &[],
                |_, _, _, _| async move {
                    Err(GlissError::new(ErrorCode::Config, "API key is required"))
                },
                |_, _, _, _| async move { panic!("GTX fallback must not run when disabled") },
            )
            .await
            .expect_err("must propagate primary error when fallback disabled");
        assert_eq!(err_off.code, ErrorCode::Config);

        // 4. ErrorCode::Cancelled MUST NEVER trigger GTX fallback even when fallback_to_gtx = true.
        let cancel_err = service
            .translate_with_fallback_runners(
                sample_req(1004, "Cancel me"),
                &deepl_on,
                true,
                "en",
                &[],
                |_, _, _, _| async move { Err(GlissError::new(ErrorCode::Cancelled, "cancelled")) },
                |_, _, _, _| async move { panic!("GTX fallback must not run on Cancelled") },
            )
            .await
            .expect_err("cancelled must never fallback");
        assert_eq!(cancel_err.code, ErrorCode::Cancelled);
    }

    #[tokio::test]
    async fn test_provider_never_falls_back_and_measures_latency() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let service = TranslatorService::new().expect("service");
        let missing_deepl = AiProviderConfig {
            provider: TranslationProvider::Deepl,
            endpoint: String::new(),
            model: String::new(),
            api_key: String::new(),
            has_api_key: false,
            fallback_to_gtx: true,
        };
        let err = service
            .test_provider(&missing_deepl)
            .await
            .expect_err("empty DeepL key must fail without GTX fallback");
        assert_eq!(err.code, ErrorCode::Config);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let mut raw = Vec::new();
            loop {
                match s.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let header = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                            let len = header
                                .lines()
                                .find_map(|line| line.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            if raw.len() >= pos + 4 + len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let body =
                r#"{"translations":[{"detected_source_language":"EN","text":"Halo, dunia!"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        });

        let deepl_ok = AiProviderConfig {
            provider: TranslationProvider::Deepl,
            endpoint: format!("http://{addr}"),
            model: String::new(),
            api_key: "secret-key:fx".to_owned(),
            has_api_key: true,
            fallback_to_gtx: false,
        };
        let res = service
            .test_provider(&deepl_ok)
            .await
            .expect("mock DeepL test_provider succeeds");
        assert_eq!(res.provider_label, "DeepL");
        assert_eq!(res.model, "deepl-free");
        assert_eq!(res.sample_output, "Halo, dunia!");
        server.await.unwrap();
    }

    #[test]
    fn resolve_runtime_api_key_prefers_provider_scoped_account_with_legacy_fallback() {
        use crate::secrets::MemorySecretStore;

        let store = Arc::new(MemorySecretStore::new());
        store
            .set_secret("ai-key-groq", &SecretString::from("gsk-scoped"))
            .expect("set groq");
        store
            .set_secret(AI_API_KEY_ACCOUNT, &SecretString::from("legacy-fallback"))
            .expect("set legacy");

        let service = TranslatorService::with_secret_store(store).expect("service");
        let groq_cfg = AiProviderConfig {
            provider: TranslationProvider::OpenaiCompatible,
            endpoint: "https://api.groq.com/openai/v1".to_owned(),
            ..AiProviderConfig::default()
        };
        assert_eq!(
            service
                .resolve_runtime_api_key(&groq_cfg)
                .expect("resolve groq")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("gsk-scoped")
        );

        let gemini_cfg = AiProviderConfig {
            provider: TranslationProvider::Gemini,
            ..AiProviderConfig::default()
        };
        assert_eq!(
            service
                .resolve_runtime_api_key(&gemini_cfg)
                .expect("resolve gemini falls back read-only to legacy")
                .as_ref()
                .map(ExposeSecret::expose_secret),
            Some("legacy-fallback")
        );

        assert!(service
            .resolve_runtime_api_key(&AiProviderConfig::default())
            .expect("gtx returns none")
            .is_none());
    }

    #[tokio::test]
    async fn list_provider_models_returns_empty_for_gtx_and_deepl() {
        let service = TranslatorService::new().expect("service");
        let gtx = service
            .list_provider_models(&AiProviderConfig::default())
            .await
            .expect("gtx list_provider_models");
        assert_eq!(gtx.provider_label, "Google GTX");
        assert!(gtx.models.is_empty());

        let deepl = service
            .list_provider_models(&AiProviderConfig {
                provider: TranslationProvider::Deepl,
                ..AiProviderConfig::default()
            })
            .await
            .expect("deepl list_provider_models");
        assert_eq!(deepl.provider_label, "DeepL");
        assert!(deepl.models.is_empty());
    }
}
