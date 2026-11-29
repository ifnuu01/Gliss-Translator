//! Typed Tauri IPC command surface backed by `gliss_core::ipc`.

pub use gliss_core::ipc::*;

use tauri::State;

use gliss_core::config::{AppConfig, Direction, EdgeDockConfig, ReplyTone};

#[tauri::command]
pub async fn translate_text(
    state: State<'_, AppState>,
    req: TranslateRequest,
) -> Result<TranslateResponse, GlissError> {
    state.translate_request(req).await
}

#[tauri::command]
pub async fn inspect_word(
    state: State<'_, AppState>,
    word: String,
    source_lang: Option<String>,
    target_lang: Option<String>,
) -> Result<InspectWordResponse, GlissError> {
    state
        .inspect_word(&word, source_lang.as_deref(), target_lang.as_deref())
        .await
}

#[tauri::command]
pub fn cancel_translation(state: State<'_, AppState>, req_id: u64) {
    let _ = state.translator().cancel(req_id);
}

#[tauri::command]
pub fn copy_clean_text(text: String) -> Result<(), GlissError> {
    gliss_core::platform::extractor::copy_clean_text(&text)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn save_word(
    state: State<'_, AppState>,
    term: String,
    meaning: String,
    phonetic: Option<String>,
    pos: Option<String>,
    source_lang: Option<String>,
    target_lang: Option<String>,
    example_sentence: Option<String>,
) -> Result<WordEntry, GlissError> {
    state.save_word_full(
        &term,
        &meaning,
        phonetic.as_deref(),
        pos.as_deref(),
        source_lang.as_deref(),
        target_lang.as_deref(),
        example_sentence.as_deref(),
    )
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn query_wordbook(
    state: State<'_, AppState>,
    query: String,
    filter: WordbookFilter,
    limit: Option<usize>,
    offset: Option<usize>,
    lang_filter: Option<String>,
    mastery_filter: Option<MasteryFilter>,
    kind_filter: Option<EntryKindFilter>,
) -> Result<WordbookPayload, GlissError> {
    state.query_wordbook_with_kind(
        &query,
        filter,
        limit,
        offset,
        lang_filter.as_deref(),
        mastery_filter.unwrap_or_default(),
        kind_filter.unwrap_or_default(),
    )
}

#[tauri::command]
pub fn list_wordbook_languages(state: State<'_, AppState>) -> Result<Vec<String>, GlissError> {
    state.list_wordbook_languages()
}

#[tauri::command]
pub fn update_word_notes(
    state: State<'_, AppState>,
    id: i64,
    notes: String,
    tags: String,
) -> Result<WordEntry, GlissError> {
    state.update_word_notes(id, &notes, &tags)
}

#[tauri::command]
pub fn get_study_pulse(state: State<'_, AppState>) -> Result<StudyPulse, GlissError> {
    state.query_study_pulse()
}

#[tauri::command]
pub fn export_wordbook_tsv(state: State<'_, AppState>) -> Result<String, GlissError> {
    state.export_anki_tsv()
}

#[tauri::command]
pub fn export_wordbook_json(state: State<'_, AppState>) -> Result<String, GlissError> {
    state.export_wordbook_json()
}

#[tauri::command]
pub fn import_wordbook_json(
    state: State<'_, AppState>,
    json: String,
) -> Result<ImportWordbookResult, GlissError> {
    state.import_wordbook_json(&json)
}

#[tauri::command]
pub fn delete_word(state: State<'_, AppState>, id: i64) -> Result<(), GlissError> {
    state.delete_word_checked(id)
}

#[tauri::command]
pub fn bulk_delete_words(state: State<'_, AppState>, ids: Vec<i64>) -> Result<u64, GlissError> {
    state.wordbook().delete_words(&ids)
}

#[tauri::command]
pub fn get_due_review_cards(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<DueReviewPayload, GlissError> {
    state.get_due_review_cards(limit)
}

#[tauri::command]
pub fn submit_word_review(
    state: State<'_, AppState>,
    id: i64,
    rating: ReviewRating,
) -> Result<WordEntry, GlissError> {
    state.submit_word_review(id, rating)
}

#[tauri::command]
pub fn get_edge_dock_state(state: State<'_, AppState>) -> EdgeDockConfig {
    state.config_snapshot().edge_dock
}

#[tauri::command]
pub fn set_edge_dock_state(
    state: State<'_, AppState>,
    cfg: EdgeDockConfig,
) -> Result<(), GlissError> {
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
pub async fn trigger_snap_ocr(state: State<'_, AppState>) -> Result<String, GlissError> {
    let ocr_lang = state.config_snapshot().ocr_language;
    tokio::task::spawn_blocking(move || {
        gliss_core::platform::ocr_win::trigger_snap_ocr_with_lang(Some(&ocr_lang))
    })
    .await
    .map_err(|err| {
        GlissError::new(
            ErrorCode::Internal,
            format!("Snap OCR task failed to join: {err}"),
        )
    })?
}

#[tauri::command]
pub async fn list_ocr_languages() -> Result<Vec<OcrLanguageInfo>, GlissError> {
    tokio::task::spawn_blocking(gliss_core::platform::ocr_win::list_available_ocr_languages)
        .await
        .map_err(|err| {
            GlissError::new(
                ErrorCode::Internal,
                format!("Failed to list installed Windows OCR languages: {err}"),
            )
        })
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppConfig {
    state.config_snapshot()
}

#[tauri::command]
pub fn save_config(
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<AppConfig, GlissError> {
    state.save_config_with_sync(&config)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn patch_translate_preferences(
    state: State<'_, AppState>,
    tech_safe: Option<bool>,
    default_direction: Option<Direction>,
    default_tone: Option<ReplyTone>,
    source_lang: Option<String>,
    target_lang: Option<String>,
    secondary_target_lang: Option<String>,
    recent_languages: Option<Vec<String>>,
) -> Result<AppConfig, GlissError> {
    state.patch_translate_preferences_ext(
        tech_safe,
        default_direction,
        default_tone,
        source_lang,
        target_lang,
        secondary_target_lang,
        recent_languages,
    )
}
