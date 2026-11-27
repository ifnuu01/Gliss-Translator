//! Async translation pipeline, Tech-Safe token shield, language detection, and request
//! cancellation registry.

#[allow(dead_code)]
pub mod gtx_client;
pub mod lang_detect;
#[allow(dead_code)]
pub mod llm_client;
#[allow(dead_code)]
pub mod sanitizer;
#[allow(dead_code)]
pub mod tech_shield;

use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tokio_util::sync::CancellationToken;

use crate::config::{AiProviderConfig, Direction, ReplyTone, TranslationProvider};
use crate::ipc::{ErrorCode, GlossaError, TranslateRequest, TranslateResponse};
use crate::translator::gtx_client::{GtxClient, GtxOutput};
use crate::translator::llm_client::LlmClient;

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
    #[allow(dead_code)]
    pub fn cancel_active(&self) -> Option<u64> {
        let mut guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        let active = guard.take()?;
        active.token.cancel();
        Some(active.req_id)
    }

    /// Returns the currently active `req_id`, if any.
    #[allow(dead_code)]
    pub fn active_req_id(&self) -> Option<u64> {
        let guard = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().map(|entry| entry.req_id)
    }
}

/// Provider output normalized before Tech-Safe restoration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTranslation {
    pub translated_text: String,
    pub phonetic: Option<String>,
    pub part_of_speech: Option<String>,
}

impl From<GtxOutput> for ProviderTranslation {
    fn from(value: GtxOutput) -> Self {
        Self {
            translated_text: value.translated_text,
            phonetic: value.phonetic,
            part_of_speech: value.part_of_speech,
        }
    }
}

/// High-level async translation service coordinating sanitization, Tech-Safe masking,
/// language detection, cancellation, and GTX/LLM execution.
#[derive(Debug, Clone)]
pub struct TranslatorService {
    gtx: GtxClient,
    llm: LlmClient,
    registry: CancellationRegistry,
}

impl TranslatorService {
    pub fn new() -> Result<Self, GlossaError> {
        Ok(Self {
            gtx: GtxClient::new()?,
            llm: LlmClient::new()?,
            registry: CancellationRegistry::new(),
        })
    }

    #[allow(dead_code)]
    pub fn registry(&self) -> &CancellationRegistry {
        &self.registry
    }

    pub fn cancel(&self, req_id: u64) -> bool {
        self.registry.cancel(req_id)
    }

    /// Runs the full translation pipeline for `req` against the configured provider.
    pub async fn translate(
        &self,
        req: TranslateRequest,
        ai_config: &AiProviderConfig,
        direction_locked_by_user: bool,
    ) -> Result<TranslateResponse, GlossaError> {
        let gtx = self.gtx.clone();
        let llm = self.llm.clone();
        let cfg = ai_config.clone();
        let preserve_placeholders = req.tech_safe;

        self.translate_with_runner(
            req,
            direction_locked_by_user,
            move |payload, direction, tone| async move {
                match cfg.provider {
                    TranslationProvider::Gtx => {
                        gtx.translate(&payload, direction).await.map(Into::into)
                    }
                    TranslationProvider::OpenaiCompatible
                    | TranslationProvider::Gemini
                    | TranslationProvider::Ollama => {
                        let translated_text = llm
                            .translate_with_tone(
                                &payload,
                                direction,
                                tone,
                                &cfg,
                                preserve_placeholders,
                            )
                            .await?;
                        Ok(ProviderTranslation {
                            translated_text,
                            phonetic: None,
                            part_of_speech: None,
                        })
                    }
                }
            },
        )
        .await
    }

    /// Executes the deterministic pipeline with an injected async provider runner.
    pub async fn translate_with_runner<F, Fut>(
        &self,
        req: TranslateRequest,
        direction_locked_by_user: bool,
        runner: F,
    ) -> Result<TranslateResponse, GlossaError>
    where
        F: FnOnce(String, Direction, ReplyTone) -> Fut,
        Fut: Future<Output = Result<ProviderTranslation, GlossaError>>,
    {
        if req.text.trim().is_empty() {
            return Err(GlossaError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }

        let cleaned = sanitizer::clean_source_text(&req.text);
        if cleaned.trim().is_empty() {
            return Err(GlossaError::new(
                ErrorCode::EmptyInput,
                "Text to translate cannot be empty.",
            ));
        }

        let detected_direction =
            lang_detect::suggest_direction(&cleaned, direction_locked_by_user);

        let protected = if req.tech_safe {
            Some(tech_shield::protect_tokens(&cleaned))
        } else {
            None
        };
        let outbound_text = protected
            .as_ref()
            .map(|shield| shield.masked_text.clone())
            .unwrap_or(cleaned);

        let (token, _guard) = self.registry.register(req.req_id);
        let provider_fut = runner(outbound_text, req.direction, req.tone);

        let raw_output = tokio::select! {
            biased;
            () = token.cancelled() => {
                return Err(GlossaError::new(
                    ErrorCode::Cancelled,
                    format!("Translation request {} was cancelled.", req.req_id),
                ));
            }
            result = provider_fut => result?,
        };

        if token.is_cancelled() {
            return Err(GlossaError::new(
                ErrorCode::Cancelled,
                format!("Translation request {} was cancelled.", req.req_id),
            ));
        }

        let translated_text = match protected {
            Some(ref shield) => tech_shield::restore_tokens(&raw_output.translated_text, shield),
            None => raw_output.translated_text,
        };

        Ok(TranslateResponse {
            req_id: req.req_id,
            translated_text,
            detected_direction,
            phonetic: raw_output.phonetic,
            part_of_speech: raw_output.part_of_speech,
        })
    }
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
        }
    }

    #[tokio::test]
    async fn empty_or_whitespace_input_returns_empty_input_without_calling_provider() {
        let service = TranslatorService::new().expect("service");
        let calls = Arc::new(AtomicUsize::new(0));

        for text in ["", "   \n\t  "] {
            let calls_clone = Arc::clone(&calls);
            let err = service
                .translate_with_runner(sample_req(1, text), false, move |_, _, _| async move {
                    calls_clone.fetch_add(1, AtomicOrdering::SeqCst);
                    Ok(ProviderTranslation {
                        translated_text: "never".to_owned(),
                        phonetic: None,
                        part_of_speech: None,
                    })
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
                    move |_, _, _| async move {
                        started_signal.notify_one();
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        Ok(ProviderTranslation {
                            translated_text: "too late".to_owned(),
                            phonetic: None,
                            part_of_speech: None,
                        })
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
                    move |_, _, _| async move {
                        first_signal.notify_one();
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        Ok(ProviderTranslation {
                            translated_text: "stale".to_owned(),
                            phonetic: None,
                            part_of_speech: None,
                        })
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
}
