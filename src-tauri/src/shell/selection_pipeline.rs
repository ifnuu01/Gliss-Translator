//! Selection hook router, Mini-Capsule lifecycle, and silent background word saving.

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use tauri::{Emitter, Manager};

use gliss_core::config::Direction;
use gliss_core::ipc::{AppState, ErrorCode, WordEntry};
use gliss_core::platform::extractor::extract_selected_text;
use gliss_core::platform::mini_capsule::{CapsuleAction, DismissReason, MiniCapsuleHandle};
use gliss_core::platform::selection_hook::{SelectionHookEvent, SelectionHookHandle};
use gliss_core::platform::window_shell::{AnchorTrigger, RectPx};

use super::runtime::ShellRuntime;
use super::EVENT_WORD_SAVED;

/// Starts the selection hook, Mini-Capsule window, and event-routing threads.
///
/// `ShellRuntime` holds the sole strong `Arc<MiniCapsuleHandle>`; the selection router thread
/// borrows it via `Weak<MiniCapsuleHandle>` so `ShellRuntime::shutdown()` always drops the handle
/// cleanly and joins the capsule thread instead of failing `Arc::try_unwrap`.
pub(crate) fn start_selection_and_capsule_pipeline(runtime: &Arc<ShellRuntime>) {
    let (sel_tx, sel_rx) = mpsc::channel::<SelectionHookEvent>();
    let (cap_tx, cap_rx) = mpsc::channel::<CapsuleAction>();

    let capsule = match MiniCapsuleHandle::spawn(cap_tx) {
        Ok(handle) => Arc::new(handle),
        Err(err) => {
            runtime.emit_status_warning(format!("Selection Mini-Capsule could not start: {err}"));
            return;
        }
    };

    let hook = match SelectionHookHandle::start(sel_tx) {
        Ok(handle) => handle,
        Err(err) => {
            runtime.emit_status_warning(format!("Selection hook could not start: {err}"));
            return;
        }
    };

    runtime.set_selection_hook(hook);
    runtime.set_mini_capsule(Arc::clone(&capsule));

    let capsule_weak = Arc::downgrade(&capsule);
    // Release local strong ref now that `ShellRuntime` owns the sole strong handle.
    drop(capsule);

    let runtime_for_sel = Arc::clone(runtime);
    if let Ok(sel_thread) = thread::Builder::new()
        .name("gliss-selection-router".to_owned())
        .spawn(move || {
            while let Ok(event) = sel_rx.recv() {
                if runtime_for_sel.is_shutting_down() {
                    break;
                }
                let Some(cap) = capsule_weak.upgrade() else {
                    break;
                };
                match event {
                    SelectionHookEvent::SelectionReady {
                        anchor,
                        preview_text,
                    } => {
                        let enabled = runtime_for_sel
                            .app()
                            .state::<AppState>()
                            .config_snapshot()
                            .selection_pill_enabled;
                        if enabled {
                            cap.show(anchor, preview_text);
                        }
                    }
                    SelectionHookEvent::ScrollDismiss => {
                        cap.dismiss(DismissReason::Scroll);
                    }
                }
            }
        })
    {
        runtime.push_thread(sel_thread);
    }

    let runtime_for_cap = Arc::clone(runtime);
    if let Ok(cap_thread) = thread::Builder::new()
        .name("gliss-capsule-router".to_owned())
        .spawn(move || {
            while let Ok(action) = cap_rx.recv() {
                if runtime_for_cap.is_shutting_down() {
                    break;
                }
                match action {
                    CapsuleAction::Translate {
                        anchor,
                        preview_text,
                    } => {
                        let selection_rect =
                            RectPx::new(anchor.left, anchor.top, anchor.right, anchor.bottom);
                        let trigger = AnchorTrigger::Selection { selection_rect };
                        let rt = Arc::clone(&runtime_for_cap);
                        tauri::async_runtime::spawn(async move {
                            let extracted = match preview_text.filter(|t| !t.trim().is_empty()) {
                                Some(text) => Ok(text),
                                None => match tauri::async_runtime::spawn_blocking(|| {
                                    extract_selected_text(false)
                                })
                                .await
                                {
                                    Ok(res) => res,
                                    Err(err) => {
                                        tracing::error!(
                                            error = %err,
                                            "extract_selected_text task failed to join"
                                        );
                                        return;
                                    }
                                },
                            };
                            match extracted {
                                Ok(text) => rt.open_translate_view(trigger, Some(text), false),
                                Err(err) if err.code == ErrorCode::ElevatedWindowRestricted => {
                                    rt.open_elevated_notice(trigger);
                                }
                                Err(_) => rt.open_translate_view(trigger, None, true),
                            }
                        });
                    }
                    CapsuleAction::SaveWord { preview_text, .. } => {
                        save_selection_silently(&runtime_for_cap, preview_text);
                    }
                    CapsuleAction::Dismissed(_) => {}
                }
            }
        })
    {
        runtime.push_thread(cap_thread);
    }
}

/// Extracts, optimistically inserts, translates, and commits a selected word in the background.
///
/// Every blocking Win32 extraction and `rusqlite` call runs via `spawn_blocking` so Tokio async
/// worker threads are never stalled.
pub(crate) fn save_selection_silently(runtime: &Arc<ShellRuntime>, preview_text: Option<String>) {
    let app_handle = runtime.app().clone();
    let runtime_bg = Arc::clone(runtime);

    tauri::async_runtime::spawn(async move {
        let term = match preview_text.filter(|t| !t.trim().is_empty()) {
            Some(text) => text,
            None => {
                match tauri::async_runtime::spawn_blocking(|| extract_selected_text(false)).await {
                    Ok(Ok(text)) => text,
                    Ok(Err(_)) => return,
                    Err(err) => {
                        tracing::error!(
                            error = %err,
                            "save_selection_silently extract_selected_text task failed to join"
                        );
                        return;
                    }
                }
            }
        };

        let cfg = app_handle.state::<AppState>().config_snapshot();
        let (tentative_src, tentative_tgt) = if cfg.source_lang == "auto" {
            match gliss_core::translator::lang_detect::suggest_direction(&term, false) {
                Some(Direction::IdEn) => ("id".to_owned(), cfg.secondary_target_lang.clone()),
                _ => ("en".to_owned(), cfg.target_lang.clone()),
            }
        } else {
            (cfg.source_lang.clone(), cfg.target_lang.clone())
        };

        let optimistic_entry: Option<WordEntry> = {
            let app_for_db = app_handle.clone();
            let term_for_db = term.clone();
            let src_for_db = tentative_src.clone();
            let tgt_for_db = tentative_tgt.clone();
            match tauri::async_runtime::spawn_blocking(move || {
                let state = app_for_db.state::<AppState>();
                if state
                    .wordbook()
                    .has_word_entry(&term_for_db, &src_for_db, &tgt_for_db)
                {
                    return None;
                }
                state
                    .save_word_full(
                        &term_for_db,
                        "...",
                        None,
                        None,
                        Some(&src_for_db),
                        Some(&tgt_for_db),
                        None,
                    )
                    .ok()
            })
            .await
            {
                Ok(entry) => entry,
                Err(err) => {
                    tracing::error!(
                        error = %err,
                        "save_selection_silently optimistic DB write task failed to join"
                    );
                    None
                }
            }
        };

        let optimistic_id = if let Some(ref entry) = optimistic_entry {
            let _ = app_handle.emit(EVENT_WORD_SAVED, entry);
            Some(entry.id)
        } else {
            None
        };

        let translated = app_handle
            .state::<AppState>()
            .translator()
            .translate_background(
                &term,
                &cfg.source_lang,
                &cfg.target_lang,
                cfg.tech_safe,
                &cfg.ai_provider,
                &cfg.secondary_target_lang,
                &cfg.custom_glossary,
            )
            .await;

        match translated {
            Ok(resp) => {
                let resolved_src = resp
                    .detected_source_lang
                    .as_deref()
                    .filter(|s| *s != "auto")
                    .unwrap_or(&tentative_src)
                    .to_owned();
                let resolved_tgt = resp
                    .effective_target_lang
                    .as_deref()
                    .unwrap_or(&tentative_tgt)
                    .to_owned();
                let should_delete_optimistic = !resolved_src.eq_ignore_ascii_case(&tentative_src)
                    || !resolved_tgt.eq_ignore_ascii_case(&tentative_tgt);

                let app_for_db = app_handle.clone();
                let term_for_db = term.clone();
                let meaning = resp.translated_text;
                let phonetic = resp.phonetic;
                let pos = resp.part_of_speech;
                let example = resp.lexicon.and_then(|l| l.example);

                match tauri::async_runtime::spawn_blocking(move || {
                    let state = app_for_db.state::<AppState>();
                    if should_delete_optimistic {
                        if let Some(opt_id) = optimistic_id {
                            let _ = state.delete_word_checked(opt_id);
                        }
                    }
                    state
                        .save_word_full(
                            &term_for_db,
                            &meaning,
                            phonetic.as_deref(),
                            pos.as_deref(),
                            Some(&resolved_src),
                            Some(&resolved_tgt),
                            example.as_deref(),
                        )
                        .ok()
                })
                .await
                {
                    Ok(Some(entry)) => {
                        let _ = app_handle.emit(EVENT_WORD_SAVED, entry);
                    }
                    Ok(None) => {}
                    Err(err) => {
                        tracing::error!(
                            error = %err,
                            "save_selection_silently final DB commit task failed to join"
                        );
                    }
                }
            }
            Err(err) => {
                if let Some(opt_id) = optimistic_id {
                    let app_for_db = app_handle.clone();
                    match tauri::async_runtime::spawn_blocking(move || {
                        let _ = app_for_db.state::<AppState>().delete_word_checked(opt_id);
                    })
                    .await
                    {
                        Ok(()) => {
                            let _ = app_handle.emit(EVENT_WORD_SAVED, ());
                        }
                        Err(join_err) => {
                            tracing::error!(
                                error = %join_err,
                                "save_selection_silently rollback task failed to join"
                            );
                        }
                    }
                }
                runtime_bg
                    .emit_status_warning(format!("Could not save selected word: {}", err.message));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    struct DropProbe(Arc<AtomicBool>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[test]
    fn weak_router_handle_allows_immediate_drop_on_shutdown() {
        let dropped = Arc::new(AtomicBool::new(false));
        let slot: Mutex<Option<Arc<DropProbe>>> = Mutex::new(None);

        let handle = Arc::new(DropProbe(Arc::clone(&dropped)));
        let router_weak = Arc::downgrade(&handle);
        *slot.lock().expect("lock") = Some(Arc::clone(&handle));
        drop(handle);

        assert!(router_weak.upgrade().is_some());
        assert!(!dropped.load(Ordering::Acquire));

        let taken = slot.lock().expect("lock").take();
        drop(taken);

        assert!(dropped.load(Ordering::Acquire));
        assert!(router_weak.upgrade().is_none());
    }
}
