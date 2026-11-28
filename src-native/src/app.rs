//! Main Iced application shell (`glossa-native.exe`) with Raycast Monochrome Dark/Light UI,
//! Win32 HWND DWM styling, deterministic `WindowCoordinator` anchoring, and `AppState` wiring.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use iced::alignment::{Horizontal, Vertical};
use iced::keyboard;
use iced::mouse;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, pick_list, row, scrollable, stack,
    text, text_editor, text_input, tooltip, vertical_space, Column, Row,
};
use iced::window::{self, raw_window_handle::RawWindowHandle};
use iced::{Element, Length, Size, Subscription, Task, Theme};
use tokio::runtime::Handle as TokioHandle;
use tokio::sync::mpsc::UnboundedReceiver;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WM_NCLBUTTONDOWN, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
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
use crate::components::{circle_icon_button, circle_icon_button_sized, keycap, monochrome_switch, segmented_pill};
use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    capsule_bar_style, card_style, divider_style, error_card_style, ghost_button_style,
    input_style, pill_button_style, scrollable_style, tech_safe_capsule_style, tooltip_style,
    window_shell_style, RaycastPalette,
};
use crate::tts;
use crate::views::status_notice;
use crate::views::translate::{
    self, compute_compact_window_height, compute_scroll_fades, detect_direction_from_text,
    extract_save_term, OutputScrollMetrics, TranslateViewProps, MAX_SAVE_TERM_CHARS,
};
use crate::win32_bridge::{BridgeCommand, NativeShellEvent, Win32Bridge};

pub const INITIAL_WIDTH_PX: f32 = 680.0;
pub const COMPACT_HEIGHT_PX: f32 = 340.0;
#[cfg_attr(not(test), allow(dead_code))]
pub const EXPANDED_HEIGHT_PX: f32 = 488.0;
pub const MIN_WIDTH_PX: f32 = 500.0;
pub const MIN_HEIGHT_PX: f32 = 320.0;
pub const MAX_WIDTH_PX: f32 = 1080.0;
pub const MAX_HEIGHT_PX: f32 = 820.0;

const DEBOUNCE_MS: u64 = 300;
const FEEDBACK_FLASH_MS: u64 = 1000;
const SHIMMER_TICK_MS: u64 = 45;
const RESIZE_EDGE_PX: f32 = 5.0;
const RESIZE_CORNER_PX: f32 = 10.0;

const TONE_OPTIONS: [(ReplyTone, &str); 2] = [
    (ReplyTone::Casual, "Casual"),
    (ReplyTone::Formal, "Formal"),
];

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone)]
pub enum Message {
    WindowDiscovered(Option<window::Id>),
    WindowHandleAcquired(isize),
    WindowEventOccurred(window::Event),
    BridgeEvent(NativeShellEvent),
    StartHeaderDrag,
    StartEdgeResize(ResizeEdge),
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
    ShimmerTick,
    OutputScrolled(OutputScrollMetrics),
    CancelTranslation,
    RetryTranslation,
    CopyTranslation,
    SaveCurrentWord,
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
    shimmer_phase: f32,
    show_top_fade: bool,
    show_bottom_fade: bool,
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
            shimmer_phase: 0.0,
            show_top_fade: false,
            show_bottom_fade: false,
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
        crate::theme::palette_for(self.config.theme)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let win_sub = window::events().map(|(_id, event)| Message::WindowEventOccurred(event));
        let key_sub = keyboard::on_key_press(|key, modifiers| {
            Some(Message::KeyPressed(key, modifiers))
        });
        let bridge_sub = Subscription::run(bridge_event_stream).map(Message::BridgeEvent);
        if self.is_loading {
            let shimmer_sub =
                iced::time::every(Duration::from_millis(SHIMMER_TICK_MS)).map(|_| Message::ShimmerTick);
            Subscription::batch([win_sub, key_sub, bridge_sub, shimmer_sub])
        } else {
            Subscription::batch([win_sub, key_sub, bridge_sub])
        }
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
            Message::StartEdgeResize(edge) => {
                self.start_win32_edge_resize(edge);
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
                let target_h = compute_compact_window_height(
                    self.window_size.height,
                    self.compact_mode,
                    MIN_HEIGHT_PX,
                    MAX_HEIGHT_PX,
                );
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
                        self.show_top_fade = false;
                        self.show_bottom_fade = false;
                        self.direction_locked = false;
                    } else {
                        if !self.direction_locked {
                            if let Some(detected) = detect_direction_from_text(&self.source_text) {
                                self.direction = detected;
                            }
                        }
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
                self.show_top_fade = false;
                self.show_bottom_fade = false;
                self.direction_locked = false;
            }
            Message::SwapLanguages => {
                self.direction = match self.direction {
                    Direction::EnId => Direction::IdEn,
                    Direction::IdEn => Direction::EnId,
                };
                self.direction_locked = true;
                if !self.translated_text.trim().is_empty() && !self.is_loading {
                    let prev_source = self.source_text.clone();
                    let prev_translated = self.translated_text.clone();
                    self.source_content = text_editor::Content::with_text(&prev_translated);
                    self.source_text = prev_translated;
                    self.translated_text = prev_source;
                    self.show_top_fade = false;
                    self.show_bottom_fade = false;
                    return self.trigger_translation_now();
                } else if !self.source_text.trim().is_empty() {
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
                self.show_top_fade = false;
                self.show_bottom_fade = false;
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
            Message::ShimmerTick => {
                if self.is_loading {
                    self.shimmer_phase = (self.shimmer_phase + 0.045) % 1.0;
                }
            }
            Message::OutputScrolled(metrics) => {
                let (top, bottom) = compute_scroll_fades(
                    metrics.abs_y,
                    metrics.rel_y,
                    metrics.content_height,
                    metrics.viewport_height,
                );
                self.show_top_fade = top;
                self.show_bottom_fade = bottom;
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
                let selection = self.source_content.selection();
                let maybe_term = extract_save_term(
                    &self.source_text,
                    selection.as_deref(),
                    MAX_SAVE_TERM_CHARS,
                );
                if let Some(term) = maybe_term {
                    if !self.translated_text.trim().is_empty() {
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
                        self.direction_locked = false;
                        if let Some(detected) = detect_direction_from_text(&incoming) {
                            self.direction = detected;
                        }
                        self.source_content = text_editor::Content::with_text(&incoming);
                        self.source_text = incoming;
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
            keyboard::Key::Character(ref ch)
                if modifiers.alt() && modifiers.shift() && ch.eq_ignore_ascii_case("q") =>
            {
                if self.view == ActiveView::StatusNotice(NoticeMode::Elevated) {
                    return self.update(Message::TriggerSnapOcr);
                }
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
        self.shimmer_phase = 0.0;
        self.show_top_fade = false;
        self.show_bottom_fade = false;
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

    fn start_win32_edge_resize(&self, edge: ResizeEdge) {
        let Some(hwnd) = self.raw_hwnd() else {
            return;
        };
        let ht = match edge {
            ResizeEdge::Top => HTTOP,
            ResizeEdge::Bottom => HTBOTTOM,
            ResizeEdge::Left => HTLEFT,
            ResizeEdge::Right => HTRIGHT,
            ResizeEdge::TopLeft => HTTOPLEFT,
            ResizeEdge::TopRight => HTTOPRIGHT,
            ResizeEdge::BottomLeft => HTBOTTOMLEFT,
            ResizeEdge::BottomRight => HTBOTTOMRIGHT,
        };
        // SAFETY: Releases Iced/Winit mouse capture and delegates edge resize to the Win32 frame loop.
        unsafe {
            let _ = ReleaseCapture();
            let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(ht as usize), LPARAM(0));
        }
    }

    fn view_resize_overlay(&self) -> Element<'_, Message> {
        let edge_handle = |edge: ResizeEdge,
                           w: Length,
                           h: Length,
                           interaction: mouse::Interaction|
         -> Element<'_, Message> {
            mouse_area(horizontal_space().width(w).height(h))
                .interaction(interaction)
                .on_press(Message::StartEdgeResize(edge))
                .into()
        };

        let top_row = row![
            edge_handle(
                ResizeEdge::TopLeft,
                Length::Fixed(RESIZE_CORNER_PX),
                Length::Fixed(RESIZE_EDGE_PX),
                mouse::Interaction::ResizingDiagonallyDown,
            ),
            edge_handle(
                ResizeEdge::Top,
                Length::Fill,
                Length::Fixed(RESIZE_EDGE_PX),
                mouse::Interaction::ResizingVertically,
            ),
            edge_handle(
                ResizeEdge::TopRight,
                Length::Fixed(RESIZE_CORNER_PX),
                Length::Fixed(RESIZE_EDGE_PX),
                mouse::Interaction::ResizingDiagonallyUp,
            ),
        ]
        .width(Length::Fill);

        let middle_row = row![
            edge_handle(
                ResizeEdge::Left,
                Length::Fixed(RESIZE_EDGE_PX),
                Length::Fill,
                mouse::Interaction::ResizingHorizontally,
            ),
            horizontal_space().width(Length::Fill).height(Length::Fill),
            edge_handle(
                ResizeEdge::Right,
                Length::Fixed(RESIZE_EDGE_PX),
                Length::Fill,
                mouse::Interaction::ResizingHorizontally,
            ),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        let bottom_row = row![
            edge_handle(
                ResizeEdge::BottomLeft,
                Length::Fixed(RESIZE_CORNER_PX),
                Length::Fixed(RESIZE_EDGE_PX),
                mouse::Interaction::ResizingDiagonallyUp,
            ),
            edge_handle(
                ResizeEdge::Bottom,
                Length::Fill,
                Length::Fixed(RESIZE_EDGE_PX),
                mouse::Interaction::ResizingVertically,
            ),
            edge_handle(
                ResizeEdge::BottomRight,
                Length::Fixed(RESIZE_CORNER_PX),
                Length::Fixed(RESIZE_EDGE_PX),
                mouse::Interaction::ResizingDiagonallyDown,
            ),
        ]
        .width(Length::Fill);

        column![top_row, middle_row, bottom_row]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let p = self.palette();
        let header = self.view_header(p);
        let body = match self.view {
            ActiveView::Translate => translate::view(
                p,
                TranslateViewProps {
                    direction: self.direction,
                    source_content: &self.source_content,
                    source_text: &self.source_text,
                    translated_text: &self.translated_text,
                    phonetic: self.phonetic.as_deref(),
                    part_of_speech: self.part_of_speech.as_deref(),
                    is_loading: self.is_loading,
                    shimmer_phase: self.shimmer_phase,
                    error_message: self.error_message.as_deref(),
                    show_top_fade: self.show_top_fade,
                    show_bottom_fade: self.show_bottom_fade,
                    compact_mode: self.compact_mode,
                    window_height: self.window_size.height,
                    wordbook_total: self.wordbook_total,
                },
            ),
            ActiveView::Wordbook => self.view_wordbook(p),
            ActiveView::Settings => self.view_settings(p),
            ActiveView::StatusNotice(mode) => status_notice::view(p, mode, None),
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

        let shell = container(shell_col.height(Length::Fill).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(window_shell_style(p));

        stack![shell, self.view_resize_overlay()]
            .width(Length::Fill)
            .height(Length::Fill)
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
        let brand_btn = tooltip(
            button(
                container(tinted_svg(IconKind::LogoG, 19.0, p.text_primary))
                    .width(24)
                    .height(24)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .padding(2)
            .style(ghost_button_style(p))
            .on_press(Message::HideWindow),
            container(text("Minimize to Edge Dock").size(11.5).color(p.text_primary))
                .padding([4, 9])
                .style(tooltip_style(p)),
            tooltip::Position::Bottom,
        )
        .gap(6);

        let mut left_header = Row::new()
            .spacing(8)
            .align_y(Vertical::Center)
            .push(brand_btn)
            .push(text(self.header_title()).size(13.5).color(p.text_primary));

        if self.view == ActiveView::Wordbook {
            let word_noun = if self.wordbook_total == 1 {
                "word"
            } else {
                "words"
            };
            left_header = left_header.push(
                text(format!("{} {}", self.wordbook_total, word_noun))
                    .size(12.0)
                    .color(p.text_muted),
            );
        }

        let drag_title = mouse_area(
            row![left_header, horizontal_space().width(Length::Fill)]
                .align_y(Vertical::Center)
                .padding([4, 2]),
        )
        .interaction(mouse::Interaction::Grab)
        .on_press(Message::StartHeaderDrag);

        let mut right_controls = Row::new().spacing(6).align_y(Vertical::Center);

        match self.view {
            ActiveView::Translate => {
                if self.direction == Direction::IdEn {
                    let tone_seg = tooltip(
                        segmented_pill(p, &TONE_OPTIONS, self.tone, Message::SetTone),
                        container(
                            text("Switch between Casual and Formal English tone")
                                .size(11.5)
                                .color(p.text_primary),
                        )
                        .padding([4, 9])
                        .style(tooltip_style(p)),
                        tooltip::Position::Bottom,
                    )
                    .gap(6);
                    right_controls = right_controls.push(tone_seg);
                }

                let tech_safe_btn = tooltip(
                    button(
                        row![
                            text("Tech-Safe").size(12).color(if self.config.tech_safe {
                                p.text_primary
                            } else {
                                p.text_muted
                            }),
                            monochrome_switch(p, self.config.tech_safe),
                        ]
                        .spacing(7)
                        .align_y(Vertical::Center),
                    )
                    .height(28)
                    .padding([0, 6])
                    .style(tech_safe_capsule_style(p))
                    .on_press(Message::ToggleTechSafe),
                    container(
                        text("Preserve technical coding terms without literal translation")
                            .size(11.5)
                            .color(p.text_primary),
                    )
                    .padding([4, 9])
                    .style(tooltip_style(p)),
                    tooltip::Position::Bottom,
                )
                .gap(6);

                let pinned = self.coordinator.is_pinned();
                let pin_icon = if pinned {
                    IconKind::PinFilled
                } else {
                    IconKind::Pin
                };
                let pin_btn = circle_icon_button_sized(
                    p,
                    28.0,
                    pin_icon,
                    14.0,
                    pinned,
                    "Keep window always on top",
                    tooltip::Position::Bottom,
                    Message::TogglePinned,
                );

                right_controls = right_controls.push(tech_safe_btn).push(pin_btn);
            }
            ActiveView::StatusNotice(_) => {
                let pinned = self.coordinator.is_pinned();
                let pin_icon = if pinned {
                    IconKind::PinFilled
                } else {
                    IconKind::Pin
                };
                let pin_btn = circle_icon_button_sized(
                    p,
                    28.0,
                    pin_icon,
                    14.0,
                    pinned,
                    "Keep window always on top",
                    tooltip::Position::Bottom,
                    Message::TogglePinned,
                );
                right_controls = right_controls.push(pin_btn);
            }
            ActiveView::Wordbook | ActiveView::Settings => {}
        }

        row![drag_title, right_controls]
            .spacing(8)
            .padding([10, 16])
            .align_y(Vertical::Center)
            .width(Length::Fill)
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

    fn view_footer(&self, p: RaycastPalette) -> Element<'_, Message> {
        let mut left_btns = Row::new().spacing(6).align_y(Vertical::Center);

        if self.view != ActiveView::Translate {
            left_btns = left_btns.push(circle_icon_button(
                p,
                IconKind::ChevronLeft,
                13.0,
                false,
                "Back to Translate",
                tooltip::Position::Top,
                Message::OpenView(ActiveView::Translate),
            ));
        } else {
            let compact_tip = if self.compact_mode {
                "Show Quick Actions"
            } else {
                "Compact Mode"
            };
            left_btns = left_btns
                .push(circle_icon_button(
                    p,
                    IconKind::CompactToggle,
                    13.0,
                    !self.compact_mode,
                    compact_tip,
                    tooltip::Position::Top,
                    Message::ToggleCompactMode,
                ))
                .push(circle_icon_button(
                    p,
                    IconKind::Settings,
                    14.0,
                    false,
                    "Settings",
                    tooltip::Position::Top,
                    Message::OpenView(ActiveView::Settings),
                ))
                .push(circle_icon_button(
                    p,
                    IconKind::MinimizeBar,
                    13.0,
                    false,
                    "Hide Window",
                    tooltip::Position::Top,
                    Message::HideWindow,
                ));
        }

        let primary_capsule: Element<'_, Message> = match self.view {
            ActiveView::Translate => {
                if self.is_loading {
                    container(
                        button(
                            row![
                                text("Cancel").size(12.5).color(p.text_muted),
                                keycap(p, "Esc"),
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
                            keycap(p, "↵"),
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
                            keycap(p, "Ctrl"),
                            keycap(p, "S"),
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
                        keycap(p, "↵"),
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
                        keycap(p, "Alt+Shift+Q"),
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
                        keycap(p, "Esc"),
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
