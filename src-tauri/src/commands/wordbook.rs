//! Personal wordbook and spaced-repetition review commands.

use tauri::{AppHandle, Manager};

use gliss_core::ipc::{
    AppState, DueReviewPayload, EntryKindFilter, GlissError, ImportWordbookResult, MasteryFilter,
    ReviewRating, StudyPulse, WordEntry, WordbookFilter, WordbookPayload,
};

use super::run_blocking;

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_word(
    app: AppHandle,
    term: String,
    meaning: String,
    phonetic: Option<String>,
    pos: Option<String>,
    source_lang: Option<String>,
    target_lang: Option<String>,
    example_sentence: Option<String>,
) -> Result<WordEntry, GlissError> {
    run_blocking("save_word", move || {
        app.state::<AppState>().save_word_full(
            &term,
            &meaning,
            phonetic.as_deref(),
            pos.as_deref(),
            source_lang.as_deref(),
            target_lang.as_deref(),
            example_sentence.as_deref(),
        )
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn query_wordbook(
    app: AppHandle,
    query: String,
    filter: WordbookFilter,
    limit: Option<usize>,
    offset: Option<usize>,
    lang_filter: Option<String>,
    mastery_filter: Option<MasteryFilter>,
    kind_filter: Option<EntryKindFilter>,
) -> Result<WordbookPayload, GlissError> {
    run_blocking("query_wordbook", move || {
        app.state::<AppState>().query_wordbook_with_kind(
            &query,
            filter,
            limit,
            offset,
            lang_filter.as_deref(),
            mastery_filter.unwrap_or_default(),
            kind_filter.unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn list_wordbook_languages(app: AppHandle) -> Result<Vec<String>, GlissError> {
    run_blocking("list_wordbook_languages", move || {
        app.state::<AppState>().list_wordbook_languages()
    })
    .await
}

#[tauri::command]
pub async fn update_word_notes(
    app: AppHandle,
    id: i64,
    notes: String,
    tags: String,
) -> Result<WordEntry, GlissError> {
    run_blocking("update_word_notes", move || {
        app.state::<AppState>().update_word_notes(id, &notes, &tags)
    })
    .await
}

#[tauri::command]
pub async fn get_study_pulse(app: AppHandle) -> Result<StudyPulse, GlissError> {
    run_blocking("get_study_pulse", move || {
        app.state::<AppState>().query_study_pulse()
    })
    .await
}

#[tauri::command]
pub async fn export_wordbook_tsv(app: AppHandle) -> Result<String, GlissError> {
    run_blocking("export_wordbook_tsv", move || {
        app.state::<AppState>().export_anki_tsv()
    })
    .await
}

#[tauri::command]
pub async fn export_wordbook_json(app: AppHandle) -> Result<String, GlissError> {
    run_blocking("export_wordbook_json", move || {
        app.state::<AppState>().export_wordbook_json()
    })
    .await
}

#[tauri::command]
pub async fn import_wordbook_json(
    app: AppHandle,
    json: String,
) -> Result<ImportWordbookResult, GlissError> {
    run_blocking("import_wordbook_json", move || {
        app.state::<AppState>().import_wordbook_json(&json)
    })
    .await
}

#[tauri::command]
pub async fn delete_word(app: AppHandle, id: i64) -> Result<(), GlissError> {
    run_blocking("delete_word", move || {
        app.state::<AppState>().delete_word_checked(id)
    })
    .await
}

#[tauri::command]
pub async fn bulk_delete_words(app: AppHandle, ids: Vec<i64>) -> Result<u64, GlissError> {
    run_blocking("bulk_delete_words", move || {
        app.state::<AppState>().wordbook().delete_words(&ids)
    })
    .await
}

#[tauri::command]
pub async fn get_due_review_cards(
    app: AppHandle,
    limit: Option<usize>,
) -> Result<DueReviewPayload, GlissError> {
    run_blocking("get_due_review_cards", move || {
        app.state::<AppState>().get_due_review_cards(limit)
    })
    .await
}

#[tauri::command]
pub async fn submit_word_review(
    app: AppHandle,
    id: i64,
    rating: ReviewRating,
) -> Result<WordEntry, GlissError> {
    run_blocking("submit_word_review", move || {
        app.state::<AppState>().submit_word_review(id, rating)
    })
    .await
}
