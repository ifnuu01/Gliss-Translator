//! Translation, word inspection, clipboard, and Snap OCR commands.

use tauri::{AppHandle, Manager, State};

use gliss_core::ipc::{
    AppState, GlissError, InspectWordResponse, OcrLanguageInfo, TranslateRequest, TranslateResponse,
};

use super::run_blocking;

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
pub async fn copy_clean_text(text: String) -> Result<(), GlissError> {
    run_blocking("copy_clean_text", move || {
        gliss_core::platform::extractor::copy_clean_text(&text)
    })
    .await
}

#[tauri::command]
pub async fn trigger_snap_ocr(app: AppHandle) -> Result<String, GlissError> {
    let ocr_lang = app.state::<AppState>().config_snapshot().ocr_language;
    run_blocking("trigger_snap_ocr", move || {
        gliss_core::platform::ocr_win::trigger_snap_ocr_with_lang(Some(&ocr_lang))
    })
    .await
}

#[tauri::command]
pub async fn list_ocr_languages() -> Result<Vec<OcrLanguageInfo>, GlissError> {
    run_blocking("list_ocr_languages", || {
        Ok(gliss_core::platform::ocr_win::list_available_ocr_languages())
    })
    .await
}
