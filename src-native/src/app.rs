//! Main Iced application shell (`glossa-native.exe`) with Raycast Monochrome Dark/Light UI,
//! Win32 HWND DWM styling, deterministic `WindowCoordinator` anchoring, and `AppState` wiring.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use iced::alignment::Vertical;
use iced::keyboard;
use iced::widget::{
    button, column, container, horizontal_space, pick_list, row, scrollable, text, text_editor,
    text_input, vertical_space, Column, Row,
};
use iced::window::{self, raw_window_handle::RawWindowHandle};
use iced::{Element, Length, Size, Subscription, Task, Theme};
use tokio::runtime::Handle as TokioHandle;
use tokio::sync::mpsc::UnboundedReceiver;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

use glossa_core::config::{
    AppConfig, Direction, DockSide, ReplyTone, ThemeMode, TranslationProvider,
};
use glossa_core::ipc::{
    AppState, DateBucket, ErrorCode, GlossaError, TranslateRequest, TranslateResponse, WordEntry,
    WordbookFilter,
};
use glossa_core::platform::window_shell::{
    apply_dwm_window_shell, compute_popup_anchor, monitor_metrics_for_point, scale_dip_px,
    AnchorTrigger, BlurAction, DwmShellStyle, PointPx, PopupAnchorRequest, SizePx, ToggleAction,
    WindowCoordinator,
};

use crate::clipboard;
use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    capsule_bar_style, card_style, circle_icon_button_style, command_row_button_style,
    divider_style, editor_style, error_card_style, ghost_button_style, input_style, keycap_style,
    lang_pill_button_style, palette_for, pill_button_style, scrollable_style, split_pane_style,
    window_shell_style, RaycastPalette,
};
use crate::tts;
use crate::win32_bridge::{BridgeCommand, NativeShellEvent, Win32Bridge};

pub const INITIAL_WIDTH_PX: f32 = 680.0;
pub const COMPACT_HEIGHT_PX: f32 = 340.0;
pub const EXPANDED_HEIGHT_PX: f32 = 488.0;
pub const MIN_WIDTH_PX: f32 = 500.0;
pub const MIN_HEIGHT_PX: f32 = 320.0;
pub const MAX_WIDTH_PX: f32 = 1080.0;
pub const MAX_HEIGHT_PX: f32 = 820.0;

const DEBOUNCE_MS: u64 = 300;
const FEEDBACK_FLASH_MS: u64 = 1000;
const MAX_SAVE_TERM_CHARS: usize = 240;

static BRIDGE_EVENTS_RX: OnceLock<Mutex<Option<UnboundedReceiver<NativeShellEvent>>>> =
    OnceLock::new();

/// Stores the single-consumer bridge event stream before `iced::application` starts.
pub fn install_bridge_receiver(rx: UnboundedReceiver<NativeShellEvent>) {
    let cell = BRIDGE_EVENTS_RX.get_or_init(|| Mutex::new(None));
    *cell.lock().unwrap_or_else(PoisonError::into_inner) = Some(rx);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeMode {
    Ready,
    Elevated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveView {
    Translate,
    Wordbook,
    Settings,
    StatusNotice(NoticeMode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderChoice(pub TranslationProvider);

impl std::fmt::Display for ProviderChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            TranslationProvider::Gtx => write!(f, "Google GTX Default"),
            TranslationProvider::OpenaiCompatible => write!(f, "OpenAI-Compatible"),
            TranslationProvider::Gemini => write!(f, "Google Gemini"),
            TranslationProvider::Ollama => write!(f, "Local Ollama"),
        }
    }
}

const PROVIDER_CHOICES: [ProviderChoice; 4] = [
    ProviderChoice(TranslationProvider::Gtx),
    ProviderChoice(TranslationProvider::OpenaiCompatible),
    ProviderChoice(TranslationProvider::Gemini),
    ProviderChoice(TranslationProvider::Ollama),
];

#[derive(Debug, Clone)]
pub enum Message {
    WindowDiscovered(Option<window::Id>),
    WindowHandleAcquired(isize),
    WindowEventOccurred(window::Event),
    BridgeEvent(NativeShellEvent),
    StartHeaderDrag,
    HideWindow,
    OpenView(ActiveView),
    ToggleTechSafe,
    TogglePinned,
    ToggleCompactMode,
    SourceEdited(text_editor::Action),
    ClearSource,
    SwapLanguages,
    SetTone(ReplyTone),
    DebounceTick(u64),
    TranslationFinished(u64, Result<TranslateResponse, GlossaError>),
    CancelTranslation,
    RetryTranslation,
    CopyTranslation,
    SaveCurrentWord,
    SpeakSource,
    SpeakTarget,
    ClearFlash(FlashKind),
    WordbookSearchChanged(String),
    WordbookFilterChanged(WordbookFilter),
    WordbookLoaded(Result<(Vec<WordEntry>, u64), GlossaError>),
    DeleteWord(i64),
    WordDeleted(Result<(), GlossaError>),
    TriggerSnapOcr,
    StartTypingFromNotice,
    SettingsToggleOpenAtLogin,
    SettingsSetTheme(ThemeMode),
    SettingsToggleSelectionPill,
    SettingsToggleEdgeDockEnabled,
    SettingsSetDockSide(DockSide),
    SettingsToggleIdlePeek,
    SettingsSetProvider(ProviderChoice),
    SettingsEndpointChanged(String),
    SettingsModelChanged(String),
    SettingsApiKeyChanged(String),
    KeyPressed(keyboard::Key, keyboard::Modifiers),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashKind {
    Copied,
    Saved,
}

pub struct GlossaNativeApp {
    state: Arc<AppState>,
    bridge: Arc<Win32Bridge>,
    clock_start: Instant,
    coordinator: WindowCoordinator,
    main_window_id: Option<window::Id>,
    main_hwnd: isize,
    window_size: Size,
    config: AppConfig,
    view: ActiveView,
    compact_mode: bool,
    direction: Direction,
    direction_locked: bool,
    tone: ReplyTone,
    source_content: text_editor::Content,
    source_text: String,
    translated_text: String,
    phonetic: Option<String>,
    part_of_speech: Option<String>,
    is_loading: bool,
    error_message: Option<String>,
    warning_notice: Option<String>,
    active_req_id: u64,
    debounce_seq: u64,
    copied_flash: bool,
    saved_flash: bool,
    wordbook_query: String,
    wordbook_filter: WordbookFilter,
    wordbook_items: Vec<WordEntry>,
    wordbook_total: u64,
    wordbook_error: Option<String>,
    settings_status: Option<String>,
}

fn shared_tokio_handle() -> TokioHandle {
    if let Ok(handle) = TokioHandle::try_current() {
        return handle;
    }
    static FALLBACK_RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    FALLBACK_RT
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime")
        })
        .handle()
        .clone()
}

impl GlossaNativeApp {
    pub fn bootstrap() -> (Self, Task<Message>) {
        let tokio = shared_tokio_handle();
        let state = Arc::new(AppState::from_env());
        let (bridge, rx) = Win32Bridge::start(Arc::clone(&state), tokio);
        state.attach_bridge(Arc::clone(&bridge) as Arc<dyn glossa_core::ipc::PlatformBridge>);
        install_bridge_receiver(rx);

        let config = state.config_snapshot();
        let direction = config.default_direction;
        let tone = config.default_tone;

        let app = Self {
            state,
            bridge,
            clock_start: Instant::now(),
            coordinator: WindowCoordinator::new(0),
            main_window_id: None,
            main_hwnd: 0,
            window_size: Size::new(INITIAL_WIDTH_PX, COMPACT_HEIGHT_PX),
            config,
            view: ActiveView::Translate,
            compact_mode: true,
            direction,
            direction_locked: false,
            tone,
            source_content: text_editor::Content::new(),
            source_text: String::new(),
            translated_text: String::new(),
            phonetic: None,
            part_of_speech: None,
            is_loading: false,
            error_message: None,
            warning_notice: None,
            active_req_id: 0,
            debounce_seq: 0,
            copied_flash: false,
            saved_flash: false,
            wordbook_query: String::new(),
            wordbook_filter: WordbookFilter::All,
            wordbook_items: Vec::new(),
            wordbook_total: 0,
            wordbook_error: None,
            settings_status: None,
        };

        let init_task = Task::batch([
            window::get_oldest().map(Message::WindowDiscovered),
            app.load_wordbook_task(),
        ]);

        (app, init_task)
    }

    fn now_ms(&self) -> u64 {
        self.clock_start.elapsed().as_millis() as u64
    }

    pub fn title(&self) -> String {
        "Glossa".to_owned()
    }

    pub fn theme(&self) -> Theme {
        match self.config.theme {
            ThemeMode::Dark => Theme::Dark,
            ThemeMode::Light => Theme::Light,
        }
    }

    fn palette(&self) -> RaycastPalette {
        palette_for(self.config.theme)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let win_sub = window::events().map(|(_id, event)| Message::WindowEventOccurred(event));
        let key_sub = keyboard::on_key_press(|key, modifiers| {
            Some(Message::KeyPressed(key, modifiers))
        });
        let bridge_sub = Subscription::run(bridge_event_stream).map(Message::BridgeEvent);
        Subscription::batch([win_sub, key_sub, bridge_sub])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowDiscovered(Some(id)) => {
                self.main_window_id = Some(id);
                return window::run_with_handle(id, |handle| {
                    let raw = match handle.as_raw() {
                        RawWindowHandle::Win32(w) => w.hwnd.get(),
                        _ => 0,
                    };
                    Message::WindowHandleAcquired(raw)
                });
            }
            Message::WindowDiscovered(None) => {}
            Message::WindowHandleAcquired(raw_hwnd) => {
                self.main_hwnd = raw_hwnd;
                self.configure_win32_shell_hwnd();
                self.apply_native_hide();
            }
            Message::WindowEventOccurred(event) => match event {
                window::Event::Opened { .. } => {
                    if self.main_window_id.is_none() {
                        return window::get_oldest().map(Message::WindowDiscovered);
                    }
                }
                window::Event::Unfocused => {
                    if self.coordinator.on_blur(self.now_ms()) == BlurAction::Hide {
                        self.apply_native_hide();
                    }
                }
                window::Event::Moved(_) => {
                    if self.coordinator.is_pinned() {
                        if let Some(origin) = self.query_win32_origin() {
                            self.coordinator.record_user_origin(origin);
                        }
                    }
                }
                window::Event::Resized(size) => {
                    self.window_size = size;
                }
                window::Event::CloseRequested => {
                    self.coordinator.on_explicit_hide(self.now_ms());
                    self.apply_native_hide();
                }
                _ => {}
            },
            Message::BridgeEvent(event) => return self.handle_bridge_event(event),
            Message::StartHeaderDrag => {
                if let Some(id) = self.main_window_id {
                    return window::drag(id);
                }
            }
            Message::HideWindow => {
                self.coordinator.on_explicit_hide(self.now_ms());
                self.apply_native_hide();
            }
            Message::OpenView(target) => {
                self.view = target;
                self.warning_notice = None;
                if target == ActiveView::Wordbook {
                    return self.load_wordbook_task();
                }
            }
            Message::ToggleTechSafe => {
                self.config.tech_safe = !self.config.tech_safe;
                self.persist_config_quietly();
                if !self.source_text.trim().is_empty() {
                    return self.trigger_translation_now();
                }
            }
            Message::TogglePinned => {
                let next_pinned = !self.coordinator.is_pinned();
                let current_origin = self.query_win32_origin();
                self.coordinator.set_pinned(next_pinned, current_origin);
                self.state.set_pinned(next_pinned);
                self.apply_win32_topmost(next_pinned);
            }
            Message::ToggleCompactMode => {
                self.compact_mode = !self.compact_mode;
                let target_h = if self.compact_mode {
                    COMPACT_HEIGHT_PX
                } else {
                    EXPANDED_HEIGHT_PX
                };
                self.window_size.height = target_h;
                if let Some(id) = self.main_window_id {
                    return window::resize(id, Size::new(self.window_size.width, target_h));
                }
            }
            Message::SourceEdited(action) => {
                self.source_content.perform(action);
                let next_text = self.source_content.text();
                if next_text != self.source_text {
                    self.source_text = next_text;
                    self.error_message = None;
                    if self.source_text.trim().is_empty() {
                        self.cancel_in_flight();
                        self.translated_text.clear();
                        self.phonetic = None;
                        self.part_of_speech = None;
                        self.is_loading = false;
                        self.direction_locked = false;
                    } else {
                        self.debounce_seq = self.debounce_seq.wrapping_add(1);
                        let seq = self.debounce_seq;
                        return Task::perform(
                            async move {
                                tokio::time::sleep(Duration::from_millis(DEBOUNCE_MS)).await;
                                seq
                            },
                            Message::DebounceTick,
                        );
                    }
                }
            }
            Message::ClearSource => {
                self.cancel_in_flight();
                self.source_content = text_editor::Content::new();
                self.source_text.clear();
                self.translated_text.clear();
                self.phonetic = None;
                self.part_of_speech = None;
                self.error_message = None;
                self.is_loading = false;
                self.direction_locked = false;
            }
            Message::SwapLanguages => {
                self.direction = match self.direction {
                    Direction::EnId => Direction::IdEn,
                    Direction::IdEn => Direction::EnId,
                };
                self.direction_locked = true;
                if !self.source_text.trim().is_empty() {
                    return self.trigger_translation_now();
                }
            }
            Message::SetTone(tone) => {
                if self.tone != tone {
                    self.tone = tone;
                    if !self.source_text.trim().is_empty() {
                        return self.trigger_translation_now();
                    }
                }
            }
            Message::DebounceTick(seq) => {
                if seq == self.debounce_seq && !self.source_text.trim().is_empty() {
                    return self.trigger_translation_now();
                }
            }
            Message::TranslationFinished(req_id, result) => {
                if req_id != self.active_req_id {
                    return Task::none();
                }
                self.is_loading = false;
                match result {
                    Ok(resp) => {
                        self.translated_text = resp.translated_text;
                        self.phonetic = resp.phonetic;
                        self.part_of_speech = resp.part_of_speech;
                        if let Some(detected) = resp.detected_direction {
                            if !self.direction_locked {
                                self.direction = detected;
                            }
                        }
                        self.error_message = None;
                    }
                    Err(err) if err.code == ErrorCode::Cancelled => {}
                    Err(err) => {
                        self.error_message = Some(err.message);
                    }
                }
            }
            Message::CancelTranslation => {
                self.cancel_in_flight();
                self.is_loading = false;
            }
            Message::RetryTranslation => {
                if !self.source_text.trim().is_empty() {
                    return self.trigger_translation_now();
                }
            }
            Message::CopyTranslation => {
                if !self.translated_text.trim().is_empty() {
                    match clipboard::copy_text(&self.translated_text) {
                        Ok(()) => {
                            self.copied_flash = true;
                            return Self::flash_timer_task(FlashKind::Copied);
                        }
                        Err(err) => self.error_message = Some(err.message),
                    }
                }
            }
            Message::SaveCurrentWord => {
                if !self.source_text.trim().is_empty() && !self.translated_text.trim().is_empty() {
                    let term: String = self
                        .source_text
                        .trim()
                        .chars()
                        .take(MAX_SAVE_TERM_CHARS)
                        .collect();
                    match self.state.save_word_checked(
                        &term,
                        &self.translated_text,
                        self.phonetic.as_deref(),
                        self.part_of_speech.as_deref(),
                    ) {
                        Ok(_) => {
                            self.saved_flash = true;
                            return Task::batch([
                                Self::flash_timer_task(FlashKind::Saved),
                                self.load_wordbook_task(),
                            ]);
                        }
                        Err(err) => self.error_message = Some(err.message),
                    }
                }
            }
            Message::SpeakSource => {
                let lang = match self.direction {
                    Direction::EnId => "en-US",
                    Direction::IdEn => "id-ID",
                };
                let _ = tts::speak_text(&self.source_text, lang);
            }
            Message::SpeakTarget => {
                let lang = match self.direction {
                    Direction::EnId => "id-ID",
                    Direction::IdEn => "en-US",
                };
                let _ = tts::speak_text(&self.translated_text, lang);
            }
            Message::ClearFlash(kind) => match kind {
                FlashKind::Copied => self.copied_flash = false,
                FlashKind::Saved => self.saved_flash = false,
            },
            Message::WordbookSearchChanged(q) => {
                self.wordbook_query = q;
                return self.load_wordbook_task();
            }
            Message::WordbookFilterChanged(f) => {
                self.wordbook_filter = f;
                return self.load_wordbook_task();
            }
            Message::WordbookLoaded(res) => match res {
                Ok((items, total)) => {
                    self.wordbook_items = items;
                    self.wordbook_total = total;
                    self.wordbook_error = None;
                }
                Err(err) => self.wordbook_error = Some(err.message),
            },
            Message::DeleteWord(id) => {
                let state = Arc::clone(&self.state);
                return Task::perform(
                    async move { state.delete_word_checked(id) },
                    Message::WordDeleted,
                );
            }
            Message::WordDeleted(res) => match res {
                Ok(()) => return self.load_wordbook_task(),
                Err(err) => self.wordbook_error = Some(err.message),
            },
            Message::TriggerSnapOcr => {
                self.bridge.send(BridgeCommand::TriggerSnapOcr);
            }
            Message::StartTypingFromNotice => {
                self.direction = Direction::IdEn;
                self.direction_locked = true;
                self.view = ActiveView::Translate;
            }
            Message::SettingsToggleOpenAtLogin => {
                self.config.open_at_login = !self.config.open_at_login;
                self.persist_config_with_status("Updated Open at Login");
            }
            Message::SettingsSetTheme(mode) => {
                self.config.theme = mode;
                self.apply_dwm_theme();
                self.persist_config_with_status("Updated theme");
            }
            Message::SettingsToggleSelectionPill => {
                self.config.selection_pill_enabled = !self.config.selection_pill_enabled;
                self.persist_config_with_status("Updated Selection Mini-Capsule");
            }
            Message::SettingsToggleEdgeDockEnabled => {
                self.config.edge_dock.enabled = !self.config.edge_dock.enabled;
                self.persist_config_with_status("Updated Edge Dock visibility");
            }
            Message::SettingsSetDockSide(side) => {
                self.config.edge_dock.side = side;
                self.persist_config_with_status("Updated Edge Dock side");
            }
            Message::SettingsToggleIdlePeek => {
                self.config.edge_dock.idle_edge_peek = !self.config.edge_dock.idle_edge_peek;
                self.persist_config_with_status("Updated Idle Edge Peek");
            }
            Message::SettingsSetProvider(choice) => {
                self.config.ai_provider.provider = choice.0;
                self.persist_config_with_status("Updated translation provider");
            }
            Message::SettingsEndpointChanged(val) => {
                self.config.ai_provider.endpoint = val;
                self.persist_config_quietly();
            }
            Message::SettingsModelChanged(val) => {
                self.config.ai_provider.model = val;
                self.persist_config_quietly();
            }
            Message::SettingsApiKeyChanged(val) => {
                self.config.ai_provider.api_key = val;
                self.persist_config_quietly();
            }
            Message::KeyPressed(key, modifiers) => return self.handle_key_press(key, modifiers),
        }
        Task::none()
    }

    fn handle_bridge_event(&mut self, event: NativeShellEvent) -> Task<Message> {
        match event {
            NativeShellEvent::ToggleRequested(trigger) => {
                match self.coordinator.on_toggle(self.now_ms()) {
                    ToggleAction::Show { .. } => self.position_and_show(trigger),
                    ToggleAction::Hide => self.apply_native_hide(),
                    ToggleAction::SuppressRecentBlur => {}
                }
            }
            NativeShellEvent::OpenTranslate {
                trigger,
                text,
                open_empty_notice,
            } => {
                let _ = self.coordinator.on_explicit_show();
                self.position_and_show(trigger);
                if open_empty_notice {
                    self.view = ActiveView::StatusNotice(NoticeMode::Ready);
                } else {
                    self.view = ActiveView::Translate;
                    if let Some(incoming) = text {
                        self.source_content = text_editor::Content::with_text(&incoming);
                        self.source_text = incoming;
                        self.direction_locked = false;
                        return self.trigger_translation_now();
                    }
                }
            }
            NativeShellEvent::OpenWordbook(trigger) => {
                let _ = self.coordinator.on_explicit_show();
                self.position_and_show(trigger);
                self.view = ActiveView::Wordbook;
                return self.load_wordbook_task();
            }
            NativeShellEvent::OpenSettings(trigger) => {
                let _ = self.coordinator.on_explicit_show();
                self.position_and_show(trigger);
                self.view = ActiveView::Settings;
            }
            NativeShellEvent::OpenElevatedNotice(trigger) => {
                let _ = self.coordinator.on_explicit_show();
                self.position_and_show(trigger);
                self.view = ActiveView::StatusNotice(NoticeMode::Elevated);
            }
            NativeShellEvent::WordSavedSilently => {
                return self.load_wordbook_task();
            }
            NativeShellEvent::EdgeDockPositionChanged { side, y_ratio } => {
                self.config.edge_dock.side = side;
                self.config.edge_dock.y_ratio = y_ratio;
            }
            NativeShellEvent::EdgeDockUpdated(cfg) => {
                self.config.edge_dock = cfg;
            }
            NativeShellEvent::StatusWarning(msg) => {
                self.warning_notice = Some(msg);
            }
            NativeShellEvent::QuitRequested => {
                self.bridge.shutdown();
                return iced::exit();
            }
        }
        Task::none()
    }

    fn handle_key_press(
        &mut self,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        use keyboard::key::Named;
        match key {
            keyboard::Key::Named(Named::Escape) => {
                if self.is_loading {
                    self.cancel_in_flight();
                    self.is_loading = false;
                } else if self.view != ActiveView::Translate {
                    self.view = ActiveView::Translate;
                } else {
                    self.coordinator.on_explicit_hide(self.now_ms());
                    self.apply_native_hide();
                }
            }
            keyboard::Key::Character(ref ch) if modifiers.control() && ch.eq_ignore_ascii_case("s") => {
                if self.view == ActiveView::Translate {
                    return self.update(Message::SaveCurrentWord);
                }
            }
            keyboard::Key::Character(ref ch) if modifiers.alt() && ch.eq_ignore_ascii_case("s") => {
                if self.view == ActiveView::Translate {
                    return self.update(Message::SwapLanguages);
                }
            }
            keyboard::Key::Character(ref ch) if modifiers.alt() && ch.eq_ignore_ascii_case("w") => {
                let next = if self.view == ActiveView::Wordbook {
                    ActiveView::Translate
                } else {
                    ActiveView::Wordbook
                };
                return self.update(Message::OpenView(next));
            }
            keyboard::Key::Named(Named::Enter)
                if !modifiers.shift() && !modifiers.control() && !modifiers.alt() =>
            {
                match self.view {
                    ActiveView::Translate => {
                        if !self.translated_text.trim().is_empty() && !self.is_loading {
                            return self.update(Message::CopyTranslation);
                        }
                    }
                    ActiveView::StatusNotice(NoticeMode::Ready) => {
                        return self.update(Message::StartTypingFromNotice);
                    }
                    ActiveView::StatusNotice(NoticeMode::Elevated) => {
                        return self.update(Message::TriggerSnapOcr);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn cancel_in_flight(&mut self) {
        if self.active_req_id != 0 {
            let _ = self.state.translator().cancel(self.active_req_id);
        }
    }

    fn trigger_translation_now(&mut self) -> Task<Message> {
        self.active_req_id = self.active_req_id.wrapping_add(1);
        let req_id = self.active_req_id;
        self.is_loading = true;
        self.error_message = None;

        let req = TranslateRequest {
            req_id,
            text: self.source_text.clone(),
            direction: self.direction,
            tech_safe: self.config.tech_safe,
            tone: self.tone,
            direction_locked: self.direction_locked,
        };
        let state = Arc::clone(&self.state);
        Task::perform(
            async move {
                let res = state.translate_request(req).await;
                (req_id, res)
            },
            |(id, res)| Message::TranslationFinished(id, res),
        )
    }

    fn load_wordbook_task(&self) -> Task<Message> {
        let state = Arc::clone(&self.state);
        let query = self.wordbook_query.clone();
        let filter = self.wordbook_filter;
        Task::perform(
            async move {
                state
                    .query_wordbook_page(&query, filter, Some(100), Some(0))
                    .map(|p| (p.items, p.total_count))
            },
            Message::WordbookLoaded,
        )
    }

    fn flash_timer_task(kind: FlashKind) -> Task<Message> {
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(FEEDBACK_FLASH_MS)).await;
                kind
            },
            Message::ClearFlash,
        )
    }

    fn persist_config_quietly(&mut self) {
        if let Err(err) = self.state.save_config_with_sync(&self.config) {
            self.warning_notice = Some(err.message);
        }
    }

    fn persist_config_with_status(&mut self, msg: &str) {
        match self.state.save_config_with_sync(&self.config) {
            Ok(saved) => {
                self.config = saved;
                self.settings_status = Some(msg.to_owned());
            }
            Err(err) => {
                self.settings_status = Some(err.message);
            }
        }
    }

    fn raw_hwnd(&self) -> Option<HWND> {
        if self.main_hwnd == 0 {
            None
        } else {
            Some(HWND(self.main_hwnd as *mut c_void))
        }
    }

    fn configure_win32_shell_hwnd(&self) {
        let Some(hwnd) = self.raw_hwnd() else {
            return;
        };
        // SAFETY: Sets `WS_EX_TOOLWINDOW` so the frameless popup stays out of Alt-Tab/Taskbar.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next_ex = (ex & !(WS_EX_APPWINDOW.0 as isize)) | (WS_EX_TOOLWINDOW.0 as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        self.apply_dwm_theme();
    }

    fn apply_dwm_theme(&self) {
        if let Some(hwnd) = self.raw_hwnd() {
            let _ = apply_dwm_window_shell(
                hwnd,
                DwmShellStyle {
                    dark_mode: self.config.theme == ThemeMode::Dark,
                    ..Default::default()
                },
            );
        }
    }

    fn apply_win32_topmost(&self, pinned: bool) {
        let Some(hwnd) = self.raw_hwnd() else {
            return;
        };
        // SAFETY: Updates Z-order without moving, resizing, or activating.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn query_win32_origin(&self) -> Option<PointPx> {
        let hwnd = self.raw_hwnd()?;
        let mut rect = RECT::default();
        // SAFETY: Queries physical screen rect of our own window HWND.
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
            Some(PointPx::new(rect.left, rect.top))
        } else {
            None
        }
    }

    fn position_and_show(&self, trigger: AnchorTrigger) {
        let Some(hwnd) = self.raw_hwnd() else {
            return;
        };
        let probe = match trigger {
            AnchorTrigger::EdgeDock { dock_rect, .. } => {
                PointPx::new(dock_rect.center_x(), dock_rect.center_y())
            }
            AnchorTrigger::Selection { selection_rect } => {
                PointPx::new(selection_rect.center_x(), selection_rect.center_y())
            }
            AnchorTrigger::Cursor { cursor } => cursor,
        };

        let mut rect = RECT::default();
        // SAFETY: Queries physical popup size from `hwnd`.
        let got_rect = unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok();
        let fallback_size = SizePx::new(
            self.window_size.width.round() as i32,
            self.window_size.height.round() as i32,
        );

        if let Ok(metrics) = monitor_metrics_for_point(probe) {
            let popup_size = if got_rect && rect.right > rect.left && rect.bottom > rect.top {
                SizePx::new(rect.right - rect.left, rect.bottom - rect.top)
            } else {
                SizePx::new(
                    scale_dip_px(fallback_size.width, metrics.dpi),
                    scale_dip_px(fallback_size.height, metrics.dpi),
                )
            };
            let origin = compute_popup_anchor(PopupAnchorRequest {
                pinned: self.coordinator.is_pinned(),
                pinned_origin: self.coordinator.pinned_origin(),
                trigger,
                popup_size,
                work_area: metrics.work_area,
                dpi: metrics.dpi,
            });
            // SAFETY: Moves the owned window to deterministic coordinates inside `rcWork`.
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    if self.coordinator.is_pinned() {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    origin.x,
                    origin.y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }

        // SAFETY: Shows and focuses our owned popup window.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }

    fn apply_native_hide(&self) {
        if let Some(hwnd) = self.raw_hwnd() {
            // SAFETY: Hides the popup window without terminating the resident process.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let p = self.palette();
        let header = self.view_header(p);
        let body = match self.view {
            ActiveView::Translate => self.view_translate(p),
            ActiveView::Wordbook => self.view_wordbook(p),
            ActiveView::Settings => self.view_settings(p),
            ActiveView::StatusNotice(mode) => self.view_status_notice(p, mode),
        };
        let footer = self.view_footer(p);

        let mut shell_col = column![header, Self::divider(p), body];
        if let Some(ref warn) = self.warning_notice {
            shell_col = shell_col.push(
                container(text(warn).size(12).color(p.error_text))
                    .padding([6, 16])
                    .width(Length::Fill)
                    .style(error_card_style(p)),
            );
        }
        shell_col = shell_col.push(Self::divider(p)).push(footer);

        container(shell_col.height(Length::Fill).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(window_shell_style(p))
            .into()
    }

    fn divider<'a>(p: RaycastPalette) -> Element<'a, Message> {
        container(vertical_space().height(1))
            .width(Length::Fill)
            .height(1)
            .style(divider_style(p))
            .into()
    }

    fn header_title(&self) -> &'static str {
        match self.view {
            ActiveView::Translate => match self.direction {
                Direction::EnId => "English to Indonesian",
                Direction::IdEn => "Indonesian to English",
            },
            ActiveView::Wordbook => "Wordbook",
            ActiveView::Settings => "Settings",
            ActiveView::StatusNotice(NoticeMode::Ready) => "Ready to Translate",
            ActiveView::StatusNotice(NoticeMode::Elevated) => "Elevated Window Notice",
        }
    }

    fn view_header(&self, p: RaycastPalette) -> Element<'_, Message> {
        let brand_btn = button(tinted_svg(IconKind::LogoG, 19.0, p.text_primary))
            .padding([4, 6])
            .style(ghost_button_style(p))
            .on_press(Message::HideWindow);

        let drag_title = button(
            row![
                text(self.header_title()).size(13.5).color(p.text_primary),
                horizontal_space().width(Length::Fill),
            ]
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([4, 6])
        .style(ghost_button_style(p))
        .on_press(Message::StartHeaderDrag);

        let mut right_controls = Row::new().spacing(6).align_y(Vertical::Center);

        if self.view == ActiveView::Translate && self.direction == Direction::IdEn {
            let casual_btn = button(text("Casual").size(12))
                .padding([4, 10])
                .style(pill_button_style(p, self.tone == ReplyTone::Casual))
                .on_press(Message::SetTone(ReplyTone::Casual));
            let formal_btn = button(text("Formal").size(12))
                .padding([4, 10])
                .style(pill_button_style(p, self.tone == ReplyTone::Formal))
                .on_press(Message::SetTone(ReplyTone::Formal));
            right_controls = right_controls.push(casual_btn).push(formal_btn);
        }

        let tech_safe_label = if self.config.tech_safe {
            "Tech-Safe: On"
        } else {
            "Tech-Safe: Off"
        };
        let tech_safe_btn = button(text(tech_safe_label).size(12))
            .padding([5, 11])
            .style(pill_button_style(p, self.config.tech_safe))
            .on_press(Message::ToggleTechSafe);

        let pinned = self.coordinator.is_pinned();
        let pin_icon = if pinned {
            IconKind::PinFilled
        } else {
            IconKind::Pin
        };
        let pin_btn = button(tinted_svg(
            pin_icon,
            14.0,
            if pinned { p.text_primary } else { p.text_muted },
        ))
        .padding(7)
        .style(circle_icon_button_style(p, pinned))
        .on_press(Message::TogglePinned);

        right_controls = right_controls.push(tech_safe_btn).push(pin_btn);

        row![brand_btn, drag_title, right_controls]
            .spacing(8)
            .padding([10, 16])
            .align_y(Vertical::Center)
            .width(Length::Fill)
            .into()
    }

    fn view_translate(&self, p: RaycastPalette) -> Element<'_, Message> {
        let (src_label, tgt_label) = match self.direction {
            Direction::EnId => ("English", "Indonesian"),
            Direction::IdEn => ("Indonesian", "English"),
        };

        let mut left_header = Row::new().spacing(6).align_y(Vertical::Center);
        left_header = left_header.push(text("Source").size(11.5).color(p.text_muted));
        left_header = left_header.push(horizontal_space().width(Length::Fill));
        if !self.source_text.trim().is_empty() {
            left_header = left_header.push(
                button(tinted_svg(IconKind::Speaker, 13.0, p.text_muted))
                    .padding(4)
                    .style(ghost_button_style(p))
                    .on_press(Message::SpeakSource),
            );
            left_header = left_header.push(
                button(tinted_svg(IconKind::CloseX, 13.0, p.text_muted))
                    .padding(4)
                    .style(ghost_button_style(p))
                    .on_press(Message::ClearSource),
            );
        }

        let editor = text_editor(&self.source_content)
            .placeholder("Type or paste text to translate...")
            .height(Length::Fill)
            .padding(0)
            .size(14.5)
            .style(editor_style(p))
            .on_action(Message::SourceEdited);

        let src_pill = button(text(src_label).size(12))
            .padding([4, 12])
            .style(lang_pill_button_style(p))
            .on_press(Message::SwapLanguages);

        let left_pane = container(
            column![
                left_header,
                editor,
                container(src_pill)
                    .width(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center),
            ]
            .spacing(8)
            .height(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .padding([12, 14]);

        let swap_btn = container(
            button(tinted_svg(IconKind::Swap, 14.0, p.text_primary))
                .padding(7)
                .style(circle_icon_button_style(p, false))
                .on_press(Message::SwapLanguages),
        )
        .height(Length::Fill)
        .align_y(Vertical::Center);

        let mut right_header = Row::new().spacing(6).align_y(Vertical::Center);
        right_header = right_header.push(text("Translation").size(11.5).color(p.text_muted));
        right_header = right_header.push(horizontal_space().width(Length::Fill));
        if !self.translated_text.trim().is_empty() {
            right_header = right_header.push(
                button(tinted_svg(IconKind::Speaker, 13.0, p.text_muted))
                    .padding(4)
                    .style(ghost_button_style(p))
                    .on_press(Message::SpeakTarget),
            );
        }

        let target_body: Element<'_, Message> = if self.is_loading {
            column![
                text("Translating text...").size(12.5).color(p.text_muted),
                text("Processing translation pipeline...").size(12).color(p.text_muted),
            ]
            .spacing(6)
            .into()
        } else if let Some(ref err) = self.error_message {
            column![
                text(err).size(13).color(p.error_text),
                button(text("Retry").size(12))
                    .padding([5, 12])
                    .style(pill_button_style(p, false))
                    .on_press(Message::RetryTranslation),
            ]
            .spacing(8)
            .into()
        } else if self.translated_text.trim().is_empty() {
            text("Translation will appear here.")
                .size(14)
                .color(p.text_muted)
                .into()
        } else {
            let mut out_col = Column::new().spacing(6);
            out_col = out_col.push(text(&self.translated_text).size(14.5).color(p.text_primary));
            if self.phonetic.is_some() || self.part_of_speech.is_some() {
                let meta = [
                    self.part_of_speech.as_deref(),
                    self.phonetic.as_deref(),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("  ");
                if !meta.is_empty() {
                    out_col = out_col.push(text(meta).size(12).color(p.text_muted));
                }
            }
            out_col.into()
        };

        let tgt_pill = button(text(tgt_label).size(12))
            .padding([4, 12])
            .style(lang_pill_button_style(p))
            .on_press(Message::SwapLanguages);

        let right_pane = container(
            column![
                right_header,
                scrollable(target_body)
                    .height(Length::Fill)
                    .style(scrollable_style(p)),
                container(tgt_pill)
                    .width(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Center),
            ]
            .spacing(8)
            .height(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .padding([12, 14]);

        let split_container = container(
            row![left_pane, swap_btn, right_pane]
                .spacing(4)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(split_pane_style(p));

        let mut content = Column::new().spacing(10).padding([12, 16]).height(Length::Fill);
        content = content.push(split_container);

        if !self.compact_mode && self.window_size.height >= 440.0 {
            let wb_sub = format!("{} saved entries", self.wordbook_total);
            let quick_actions = column![
                text("Quick Actions").size(11.5).color(p.text_muted),
                self.quick_action_row(
                    p,
                    IconKind::Bookmark,
                    "Save to Wordbook",
                    "Keep permanently in personal dictionary",
                    &["Ctrl", "S"],
                    true,
                    Message::SaveCurrentWord,
                ),
                self.quick_action_row(
                    p,
                    IconKind::Wordbook,
                    "Open Wordbook",
                    &wb_sub,
                    &["Alt", "W"],
                    false,
                    Message::OpenView(ActiveView::Wordbook),
                ),
                self.quick_action_row(
                    p,
                    IconKind::Swap,
                    "Swap Languages",
                    "Click the left pane anytime to type",
                    &["Alt", "S"],
                    false,
                    Message::SwapLanguages,
                ),
            ]
            .spacing(4);
            content = content.push(quick_actions);
        }

        content.into()
    }

    #[allow(clippy::too_many_arguments)]
    fn quick_action_row<'a>(
        &self,
        p: RaycastPalette,
        icon: IconKind,
        title: &'a str,
        subtitle: &str,
        keys: &[&'a str],
        selected: bool,
        on_press: Message,
    ) -> Element<'a, Message> {
        let mut key_row = Row::new().spacing(4).align_y(Vertical::Center);
        for k in keys {
            key_row = key_row.push(
                container(text(*k).size(11).color(p.text_muted))
                    .padding([2, 6])
                    .style(keycap_style(p)),
            );
        }

        button(
            row![
                tinted_svg(icon, 13.0, p.text_primary),
                text(title).size(13).color(p.text_primary),
                text(subtitle.to_owned()).size(12.5).color(p.text_muted),
                horizontal_space().width(Length::Fill),
                key_row,
            ]
            .spacing(10)
            .align_y(Vertical::Center)
            .width(Length::Fill),
        )
        .padding([7, 10])
        .width(Length::Fill)
        .style(command_row_button_style(p, selected))
        .on_press(on_press)
        .into()
    }

    fn view_wordbook(&self, p: RaycastPalette) -> Element<'_, Message> {
        let search = text_input("Search saved words...", &self.wordbook_query)
            .padding([7, 10])
            .size(13)
            .style(input_style(p))
            .on_input(Message::WordbookSearchChanged);

        let all_btn = button(text("All").size(12))
            .padding([5, 11])
            .style(pill_button_style(p, self.wordbook_filter == WordbookFilter::All))
            .on_press(Message::WordbookFilterChanged(WordbookFilter::All));
        let today_btn = button(text("Today").size(12))
            .padding([5, 11])
            .style(pill_button_style(p, self.wordbook_filter == WordbookFilter::Today))
            .on_press(Message::WordbookFilterChanged(WordbookFilter::Today));

        let toolbar = row![
            tinted_svg(IconKind::Search, 14.0, p.text_muted),
            search,
            all_btn,
            today_btn,
            text(format!("{} words", self.wordbook_total))
                .size(12)
                .color(p.text_muted),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let list_body: Element<'_, Message> = if let Some(ref err) = self.wordbook_error {
            text(err).size(13).color(p.error_text).into()
        } else if self.wordbook_items.is_empty() {
            container(
                text("No saved words yet. Press Ctrl+S in Translate to save vocabulary.")
                    .size(13)
                    .color(p.text_muted),
            )
            .padding([20, 4])
            .into()
        } else {
            let mut list_col = Column::new().spacing(8);
            let mut last_bucket: Option<DateBucket> = None;
            for entry in &self.wordbook_items {
                if last_bucket != Some(entry.group) {
                    last_bucket = Some(entry.group);
                    let bucket_title = match entry.group {
                        DateBucket::Today => "Today",
                        DateBucket::Yesterday => "Yesterday",
                        DateBucket::Earlier => "Earlier",
                    };
                    list_col = list_col.push(text(bucket_title).size(11.5).color(p.text_muted));
                }
                let card = container(
                    row![
                        column![
                            row![
                                text(&entry.term).size(13.5).color(p.text_primary),
                                text(&entry.phonetic).size(12).color(p.text_muted),
                                text(&entry.pos).size(11.5).color(p.text_muted),
                            ]
                            .spacing(8),
                            text(&entry.meaning).size(13).color(p.text_source),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                        button(tinted_svg(IconKind::Trash, 13.0, p.text_muted))
                            .padding(6)
                            .style(ghost_button_style(p))
                            .on_press(Message::DeleteWord(entry.id)),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                )
                .padding([10, 12])
                .width(Length::Fill)
                .style(card_style(p));
                list_col = list_col.push(card);
            }
            list_col.into()
        };

        column![
            toolbar,
            scrollable(list_body)
                .height(Length::Fill)
                .style(scrollable_style(p)),
        ]
        .spacing(10)
        .padding([12, 16])
        .height(Length::Fill)
        .into()
    }

    fn view_settings(&self, p: RaycastPalette) -> Element<'_, Message> {
        let startup_row = self.settings_toggle_row(
            p,
            "Open at Login",
            "Start Glossa automatically when signing into Windows",
            self.config.open_at_login,
            Message::SettingsToggleOpenAtLogin,
        );

        let theme_row = row![
            column![
                text("Appearance").size(13).color(p.text_primary),
                text("Raycast Monochrome Smoked Glass").size(11.5).color(p.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(text("Dark").size(12))
                .padding([5, 11])
                .style(pill_button_style(p, self.config.theme == ThemeMode::Dark))
                .on_press(Message::SettingsSetTheme(ThemeMode::Dark)),
            button(text("Light").size(12))
                .padding([5, 11])
                .style(pill_button_style(p, self.config.theme == ThemeMode::Light))
                .on_press(Message::SettingsSetTheme(ThemeMode::Light)),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let pill_row = self.settings_toggle_row(
            p,
            "Selection Mini-Capsule",
            "Show floating Translate / Save pill near text selection",
            self.config.selection_pill_enabled,
            Message::SettingsToggleSelectionPill,
        );

        let dock_enabled_row = self.settings_toggle_row(
            p,
            "Magnetic Edge Dock",
            "Keep 44x44 floating G handle docked to screen edge",
            self.config.edge_dock.enabled,
            Message::SettingsToggleEdgeDockEnabled,
        );

        let dock_side_row = row![
            text("Dock Side").size(13).color(p.text_primary),
            horizontal_space().width(Length::Fill),
            button(text("Dock Left").size(12))
                .padding([5, 11])
                .style(pill_button_style(
                    p,
                    self.config.edge_dock.side == DockSide::Left
                ))
                .on_press(Message::SettingsSetDockSide(DockSide::Left)),
            button(text("Dock Right").size(12))
                .padding([5, 11])
                .style(pill_button_style(
                    p,
                    self.config.edge_dock.side == DockSide::Right
                ))
                .on_press(Message::SettingsSetDockSide(DockSide::Right)),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let peek_row = self.settings_toggle_row(
            p,
            "Idle Edge Peek",
            "Tuck Edge Dock 6px toward the screen border when idle",
            self.config.edge_dock.idle_edge_peek,
            Message::SettingsToggleIdlePeek,
        );

        let provider_picker = pick_list(
            &PROVIDER_CHOICES[..],
            Some(ProviderChoice(self.config.ai_provider.provider)),
            Message::SettingsSetProvider,
        )
        .padding([6, 10])
        .text_size(12.5);

        let provider_row = row![
            text("Translation Engine").size(13).color(p.text_primary),
            horizontal_space().width(Length::Fill),
            provider_picker,
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let mut settings_col = Column::new()
            .spacing(12)
            .push(startup_row)
            .push(theme_row)
            .push(pill_row)
            .push(dock_enabled_row)
            .push(dock_side_row)
            .push(peek_row)
            .push(provider_row);

        if self.config.ai_provider.provider != TranslationProvider::Gtx {
            settings_col = settings_col
                .push(
                    text_input("Endpoint URL", &self.config.ai_provider.endpoint)
                        .padding([7, 10])
                        .size(12.5)
                        .style(input_style(p))
                        .on_input(Message::SettingsEndpointChanged),
                )
                .push(
                    text_input("Model name", &self.config.ai_provider.model)
                        .padding([7, 10])
                        .size(12.5)
                        .style(input_style(p))
                        .on_input(Message::SettingsModelChanged),
                )
                .push(
                    text_input("API key (optional for Ollama)", &self.config.ai_provider.api_key)
                        .secure(true)
                        .padding([7, 10])
                        .size(12.5)
                        .style(input_style(p))
                        .on_input(Message::SettingsApiKeyChanged),
                );
        }

        if let Some(ref status) = self.settings_status {
            settings_col = settings_col.push(text(status).size(12).color(p.text_muted));
        }

        container(
            scrollable(settings_col)
                .height(Length::Fill)
                .style(scrollable_style(p)),
        )
        .padding([12, 16])
        .height(Length::Fill)
        .into()
    }

    fn settings_toggle_row<'a>(
        &self,
        p: RaycastPalette,
        label: &'a str,
        subtitle: &'a str,
        checked: bool,
        on_press: Message,
    ) -> Element<'a, Message> {
        row![
            column![
                text(label).size(13).color(p.text_primary),
                text(subtitle).size(11.5).color(p.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(text(if checked { "Enabled" } else { "Disabled" }).size(12))
                .padding([5, 11])
                .style(pill_button_style(p, checked))
                .on_press(on_press),
        ]
        .spacing(8)
        .align_y(Vertical::Center)
        .into()
    }

    fn view_status_notice(&self, p: RaycastPalette, mode: NoticeMode) -> Element<'_, Message> {
        let card: Element<'_, Message> = match mode {
            NoticeMode::Ready => container(
                column![
                    text("No text selected").size(14).color(p.text_primary),
                    text(
                        "Select text in any application and press Alt+Q, or start typing directly in Translate."
                    )
                    .size(13)
                    .color(p.text_muted),
                ]
                .spacing(6),
            )
            .padding(20)
            .width(Length::Fill)
            .style(split_pane_style(p))
            .into(),
            NoticeMode::Elevated => container(
                row![
                    tinted_svg(IconKind::AlertTriangle, 16.0, p.error_text),
                    column![
                        text("Selection capture is restricted on Administrator windows")
                            .size(13.5)
                            .color(p.error_text),
                        text(
                            "Windows blocks automatic clipboard access on elevated apps. Use Snap OCR (Alt+Shift+Q) to capture screen text directly."
                        )
                        .size(12.5)
                        .color(p.error_text),
                    ]
                    .spacing(4),
                ]
                .spacing(12)
                .align_y(Vertical::Top),
            )
            .padding(16)
            .width(Length::Fill)
            .style(error_card_style(p))
            .into(),
        };

        container(card)
            .padding([16, 16])
            .width(Length::Fill)
            .height(Length::Fill)
            .center_y(Length::Fill)
            .into()
    }

    fn view_footer(&self, p: RaycastPalette) -> Element<'_, Message> {
        let mut left_btns = Row::new().spacing(6).align_y(Vertical::Center);

        if self.view != ActiveView::Translate {
            left_btns = left_btns.push(
                button(tinted_svg(IconKind::ChevronLeft, 13.0, p.text_primary))
                    .padding(7)
                    .style(circle_icon_button_style(p, false))
                    .on_press(Message::OpenView(ActiveView::Translate)),
            );
        } else {
            left_btns = left_btns
                .push(
                    button(tinted_svg(IconKind::Wordbook, 13.0, p.text_primary))
                        .padding(7)
                        .style(circle_icon_button_style(p, false))
                        .on_press(Message::OpenView(ActiveView::Wordbook)),
                )
                .push(
                    button(tinted_svg(IconKind::Settings, 13.5, p.text_primary))
                        .padding(7)
                        .style(circle_icon_button_style(p, false))
                        .on_press(Message::OpenView(ActiveView::Settings)),
                )
                .push(
                    button(tinted_svg(IconKind::MinimizeBar, 13.0, p.text_primary))
                        .padding(7)
                        .style(circle_icon_button_style(p, false))
                        .on_press(Message::HideWindow),
                )
                .push(
                    button(text(if self.compact_mode { "More" } else { "Compact" }).size(11.5))
                        .padding([5, 10])
                        .style(pill_button_style(p, !self.compact_mode))
                        .on_press(Message::ToggleCompactMode),
                );
        }

        let primary_capsule: Element<'_, Message> = match self.view {
            ActiveView::Translate => {
                if self.is_loading {
                    container(
                        button(
                            row![
                                text("Cancel").size(12.5).color(p.text_muted),
                                container(text("Esc").size(11).color(p.text_muted))
                                    .padding([1, 5])
                                    .style(keycap_style(p)),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .padding([5, 12])
                        .style(ghost_button_style(p))
                        .on_press(Message::CancelTranslation),
                    )
                    .style(capsule_bar_style(p))
                    .into()
                } else {
                    let copy_label = if self.copied_flash {
                        "Copied"
                    } else {
                        "Copy Translation"
                    };
                    let save_label = if self.saved_flash { "Saved" } else { "Save" };

                    let mut copy_btn = button(
                        row![
                            text(copy_label).size(12.5).color(p.text_primary),
                            container(text("Enter").size(11).color(p.text_muted))
                                .padding([1, 5])
                                .style(keycap_style(p)),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    )
                    .padding([5, 10])
                    .style(ghost_button_style(p));
                    if !self.translated_text.trim().is_empty() {
                        copy_btn = copy_btn.on_press(Message::CopyTranslation);
                    }

                    let mut save_btn = button(
                        row![
                            text(save_label).size(12.5).color(if self.saved_flash {
                                p.text_primary
                            } else {
                                p.text_muted
                            }),
                            container(text("Ctrl").size(11).color(p.text_muted))
                                .padding([1, 5])
                                .style(keycap_style(p)),
                            container(text("S").size(11).color(p.text_muted))
                                .padding([1, 5])
                                .style(keycap_style(p)),
                        ]
                        .spacing(4)
                        .align_y(Vertical::Center),
                    )
                    .padding([5, 10])
                    .style(ghost_button_style(p));
                    if !self.source_text.trim().is_empty() && !self.translated_text.trim().is_empty() {
                        save_btn = save_btn.on_press(Message::SaveCurrentWord);
                    }

                    container(
                        row![
                            copy_btn,
                            container(vertical_space().height(14))
                                .width(1)
                                .style(divider_style(p)),
                            save_btn,
                        ]
                        .align_y(Vertical::Center),
                    )
                    .style(capsule_bar_style(p))
                    .into()
                }
            }
            ActiveView::StatusNotice(NoticeMode::Ready) => container(
                button(
                    row![
                        text("Start Typing (ID to EN)").size(12.5).color(p.text_primary),
                        container(text("Enter").size(11).color(p.text_muted))
                            .padding([1, 5])
                            .style(keycap_style(p)),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([5, 12])
                .style(ghost_button_style(p))
                .on_press(Message::StartTypingFromNotice),
            )
            .style(capsule_bar_style(p))
            .into(),
            ActiveView::StatusNotice(NoticeMode::Elevated) => container(
                button(
                    row![
                        text("Snap OCR").size(12.5).color(p.text_primary),
                        container(text("Alt+Shift+Q").size(11).color(p.text_muted))
                            .padding([1, 5])
                            .style(keycap_style(p)),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([5, 12])
                .style(ghost_button_style(p))
                .on_press(Message::TriggerSnapOcr),
            )
            .style(capsule_bar_style(p))
            .into(),
            ActiveView::Wordbook | ActiveView::Settings => container(
                button(
                    row![
                        text("Back to Translate").size(12.5).color(p.text_primary),
                        container(text("Esc").size(11).color(p.text_muted))
                            .padding([1, 5])
                            .style(keycap_style(p)),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .padding([5, 12])
                .style(ghost_button_style(p))
                .on_press(Message::OpenView(ActiveView::Translate)),
            )
            .style(capsule_bar_style(p))
            .into(),
        };

        row![
            left_btns,
            horizontal_space().width(Length::Fill),
            primary_capsule,
        ]
        .padding([10, 16])
        .align_y(Vertical::Center)
        .width(Length::Fill)
        .into()
    }
}

fn bridge_event_stream() -> impl iced::futures::Stream<Item = NativeShellEvent> {
    iced::stream::channel(64, |mut output| async move {
        let rx_opt = BRIDGE_EVENTS_RX
            .get()
            .and_then(|cell| cell.lock().unwrap_or_else(PoisonError::into_inner).take());
        let Some(mut rx) = rx_opt else {
            return;
        };
        while let Some(event) = rx.recv().await {
            if iced::futures::SinkExt::send(&mut output, event).await.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glossa_core::platform::window_shell::RectPx;

    #[test]
    fn window_bounds_match_spec_dimensions() {
        assert_eq!(INITIAL_WIDTH_PX, 680.0);
        assert_eq!(COMPACT_HEIGHT_PX, 340.0);
        assert_eq!(EXPANDED_HEIGHT_PX, 488.0);
        assert_eq!(MIN_WIDTH_PX, 500.0);
        assert_eq!(MIN_HEIGHT_PX, 320.0);
        assert_eq!(MAX_WIDTH_PX, 1080.0);
        assert_eq!(MAX_HEIGHT_PX, 820.0);
    }

    #[test]
    fn coordinator_anchor_and_blur_preserve_pinned_priority() {
        let mut coord = WindowCoordinator::new(0);
        assert!(!coord.is_visible());

        assert_eq!(
            coord.on_toggle(100),
            ToggleAction::Show {
                needs_resume: false
            }
        );
        assert!(coord.is_visible());

        let pinned_pos = PointPx::new(320, 180);
        coord.set_pinned(true, Some(pinned_pos));
        assert_eq!(coord.on_blur(250), BlurAction::KeepVisiblePinned);
        assert!(coord.is_visible());

        let anchor = compute_popup_anchor(PopupAnchorRequest {
            pinned: coord.is_pinned(),
            pinned_origin: coord.pinned_origin(),
            trigger: AnchorTrigger::EdgeDock {
                side: DockSide::Right,
                dock_rect: RectPx::new(1876, 500, 1920, 544),
            },
            popup_size: SizePx::new(680, 340),
            work_area: RectPx::new(0, 0, 1920, 1040),
            dpi: 96,
        });
        assert_eq!(anchor, pinned_pos);

        coord.set_pinned(false, None);
        assert_eq!(coord.on_blur(500), BlurAction::Hide);
        assert!(!coord.is_visible());
    }

    #[test]
    fn provider_choices_cover_all_variants_without_edition_switcher() {
        let labels: Vec<String> = PROVIDER_CHOICES.iter().map(ToString::to_string).collect();
        assert_eq!(
            labels,
            vec![
                "Google GTX Default",
                "OpenAI-Compatible",
                "Google Gemini",
                "Local Ollama",
            ]
        );
        for label in labels {
            assert!(!label.to_lowercase().contains("webview"));
            assert!(!label.to_lowercase().contains("native"));
        }
    }
}
