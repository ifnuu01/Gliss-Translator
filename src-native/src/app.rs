//! Main Iced application shell (`gliss-native.exe`) with Raycast Monochrome Dark/Light UI,
//! Win32 HWND DWM styling, deterministic `WindowCoordinator` anchoring, and `AppState` wiring.

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use iced::alignment::{Horizontal, Vertical};
use iced::keyboard;
use iced::mouse;
use iced::widget::{
    button, column, container, horizontal_space, mouse_area, row, stack, text, text_editor,
    tooltip, vertical_space, Row,
};
use iced::window::{self, raw_window_handle::RawWindowHandle};
use iced::{Element, Length, Size, Subscription, Task, Theme};
use tokio::runtime::Handle as TokioHandle;
use tokio::sync::mpsc::Receiver;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WM_NCLBUTTONDOWN, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

use gliss_core::config::{AppConfig, Direction, DockSide, ReplyTone, ShortcutConfig, ThemeMode};
use gliss_core::ipc::{
    AppState, ErrorCode, GlissError, TranslateRequest, TranslateResponse, WordEntry,
    WordbookFilter, WordbookPayload,
};
use gliss_core::platform::window_shell::{
    apply_dwm_window_shell, compute_popup_anchor, monitor_metrics_for_point, scale_dip_px,
    AnchorTrigger, BlurAction, DwmCornerStyle, DwmShellStyle, PointPx, PopupAnchorRequest, SizePx,
    ToggleAction, WindowCoordinator,
};

use crate::clipboard;
use crate::components::{
    circle_icon_button, circle_icon_button_sized, keycap, monochrome_switch_animated,
    return_keycap, segmented_pill, SwitchAnim,
};
use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    capsule_bar_style, divider_style, error_card_style, footer_surface_style, ghost_button_style,
    header_surface_style, lang_pill_badge_style, pill_button_style, tech_safe_capsule_style,
    tooltip_style, window_shell_style, RaycastPalette,
};
use crate::tts;
use crate::views::settings::{
    self, is_valid_shortcut_draft, ProviderChoice, SettingsSwitchProgress, SettingsViewProps,
};
use crate::views::status_notice;
use crate::views::translate::{
    self, compute_compact_window_height, compute_scroll_fades, detect_direction_from_text,
    extract_save_term, OutputScrollMetrics, TranslateViewProps, MAX_SAVE_TERM_CHARS,
};
use crate::views::wordbook::{
    self, compute_view_window_height, dedup_append_entries, should_trigger_infinite_scroll,
    DeleteConfirmTarget, WordbookViewProps, WORDBOOK_PAGE_SIZE, WORDBOOK_SEARCH_DEBOUNCE_MS,
};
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
const SHIMMER_CYCLES_PER_SEC: f32 = 1.45;
const MAX_ANIM_DT_SECS: f32 = 0.05;
const RESIZE_EDGE_PX: f32 = 5.0;
const RESIZE_CORNER_PX: f32 = 10.0;

const TONE_OPTIONS: [(ReplyTone, &str); 2] =
    [(ReplyTone::Casual, "Casual"), (ReplyTone::Formal, "Formal")];

static BRIDGE_EVENTS_RX: OnceLock<Mutex<Option<Receiver<NativeShellEvent>>>> = OnceLock::new();

/// Stores the single-consumer bridge event stream before `iced::application` starts.
pub fn install_bridge_receiver(rx: Receiver<NativeShellEvent>) {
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
    Noop,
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
    TranslationFinished(u64, Result<TranslateResponse, GlissError>),
    AnimationFrame(Instant),
    OutputScrolled(OutputScrollMetrics),
    CancelTranslation,
    RetryTranslation,
    CopyTranslation,
    SaveCurrentWord,
    SpeakTarget,
    ClearFlash(FlashKind),
    WordbookSearchChanged(String),
    WordbookSearchDebounceTick(u64),
    WordbookFilterChanged(WordbookFilter),
    WordbookResetFilters,
    WordbookScrolled(OutputScrollMetrics),
    WordbookLoaded {
        req_seq: u64,
        append: bool,
        result: Result<WordbookPayload, GlissError>,
    },
    WordbookToggleSelectMode,
    WordbookToggleSelectRow(i64),
    WordbookSelectAll,
    WordbookClearSelection,
    WordbookSpeakTerm(String),
    WordbookPromptSingleDelete {
        id: i64,
        term: String,
    },
    WordbookPromptBulkDelete,
    WordbookCancelDelete,
    WordbookConfirmDelete,
    WordbookSingleDeleted {
        id: i64,
        term: String,
        result: Result<(), GlissError>,
    },
    WordbookBulkDeleted {
        ids: Vec<i64>,
        result: Result<u64, GlissError>,
    },
    TriggerSnapOcr,
    StartTypingFromNotice,
    SettingsToggleOpenAtLogin,
    SettingsShortcutTranslateChanged(String),
    SettingsShortcutWordbookChanged(String),
    SettingsShortcutSnapOcrChanged(String),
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
    ModifiersChanged(keyboard::Modifiers),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashKind {
    Copied,
    Saved,
}

pub struct GlissNativeApp {
    state: Arc<AppState>,
    bridge: Arc<Win32Bridge>,
    clock_start: Instant,
    last_show_ms: u64,
    was_focused_since_show: bool,
    shift_held: bool,
    coordinator: WindowCoordinator,
    main_window_id: Option<window::Id>,
    main_hwnd: isize,
    window_size: Size,
    config: AppConfig,
    shortcut_drafts: ShortcutConfig,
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
    last_anim_instant: Option<Instant>,
    anim_tech_safe: SwitchAnim,
    anim_open_at_login: SwitchAnim,
    anim_edge_dock_enabled: SwitchAnim,
    anim_idle_edge_peek: SwitchAnim,
    anim_selection_pill: SwitchAnim,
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
    wordbook_has_more: bool,
    wordbook_loading: bool,
    wordbook_loading_more: bool,
    wordbook_req_seq: u64,
    wordbook_search_seq: u64,
    wordbook_error: Option<String>,
    wordbook_select_mode: bool,
    wordbook_selected_ids: BTreeSet<i64>,
    wordbook_is_bulk_deleting: bool,
    wordbook_confirm_delete: Option<DeleteConfirmTarget>,
    wordbook_status: Option<String>,
    settings_status: Option<String>,
}

/// Returns the ambient Tokio runtime handle if called inside an executor; otherwise lazily builds
/// a fallback runtime without panicking (Iced runs `bootstrap` on the winit thread before entering
/// its Tokio runtime).
fn try_shared_tokio_handle() -> Option<TokioHandle> {
    if let Ok(handle) = TokioHandle::try_current() {
        return Some(handle);
    }
    static FALLBACK_RT: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    FALLBACK_RT
        .get_or_init(|| {
            match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => Some(rt),
                Err(err) => {
                    tracing::error!(
                        error = %err,
                        "Failed to build fallback Tokio runtime for gliss-native"
                    );
                    None
                }
            }
        })
        .as_ref()
        .map(tokio::runtime::Runtime::handle)
        .cloned()
}

impl GlissNativeApp {
    pub fn bootstrap() -> (Self, Task<Message>) {
        let tokio = try_shared_tokio_handle();
        let state = Arc::new(AppState::from_env());
        let (bridge, rx) = Win32Bridge::start(Arc::clone(&state), tokio);
        state.attach_bridge(Arc::clone(&bridge) as Arc<dyn gliss_core::ipc::PlatformBridge>);
        install_bridge_receiver(rx);

        let config = state.config_snapshot();
        let shortcut_drafts = config.shortcuts.clone();
        let direction = config.default_direction;
        let tone = config.default_tone;
        let anim_tech_safe = SwitchAnim::new(config.tech_safe);
        let anim_open_at_login = SwitchAnim::new(config.open_at_login);
        let anim_edge_dock_enabled = SwitchAnim::new(config.edge_dock.enabled);
        let anim_idle_edge_peek = SwitchAnim::new(config.edge_dock.idle_edge_peek);
        let anim_selection_pill = SwitchAnim::new(config.selection_pill_enabled);

        let mut app = Self {
            state,
            bridge,
            clock_start: Instant::now(),
            last_show_ms: 0,
            was_focused_since_show: false,
            shift_held: false,
            coordinator: WindowCoordinator::new(0),
            main_window_id: None,
            main_hwnd: 0,
            window_size: Size::new(INITIAL_WIDTH_PX, COMPACT_HEIGHT_PX),
            config,
            shortcut_drafts,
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
            last_anim_instant: None,
            anim_tech_safe,
            anim_open_at_login,
            anim_edge_dock_enabled,
            anim_idle_edge_peek,
            anim_selection_pill,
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
            wordbook_has_more: false,
            wordbook_loading: false,
            wordbook_loading_more: false,
            wordbook_req_seq: 0,
            wordbook_search_seq: 0,
            wordbook_error: None,
            wordbook_select_mode: false,
            wordbook_selected_ids: BTreeSet::new(),
            wordbook_is_bulk_deleting: false,
            wordbook_confirm_delete: None,
            wordbook_status: None,
            settings_status: None,
        };

        let init_wordbook = app.load_wordbook_first_page();
        let init_task = Task::batch([
            window::get_oldest().map(Message::WindowDiscovered),
            init_wordbook,
        ]);

        (app, init_task)
    }

    fn now_ms(&self) -> u64 {
        self.clock_start.elapsed().as_millis() as u64
    }

    pub fn title(&self) -> String {
        "Gliss".to_owned()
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

    pub fn app_style(&self, _theme: &Theme) -> iced::application::Appearance {
        let p = self.palette();
        iced::application::Appearance {
            background_color: p.win_bg_mid,
            text_color: p.text_primary,
        }
    }

    fn has_active_animation(&self) -> bool {
        self.is_loading
            || self.wordbook_loading
            || self.wordbook_loading_more
            || self.anim_tech_safe.is_animating()
            || self.anim_open_at_login.is_animating()
            || self.anim_edge_dock_enabled.is_animating()
            || self.anim_idle_edge_peek.is_animating()
            || self.anim_selection_pill.is_animating()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let win_sub = window::events().map(|(_id, event)| Message::WindowEventOccurred(event));
        let key_sub =
            keyboard::on_key_press(|key, modifiers| Some(Message::KeyPressed(key, modifiers)));
        let mod_sub = iced::event::listen_with(|event, _status, _id| match event {
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(mods)) => {
                Some(Message::ModifiersChanged(mods))
            }
            _ => None,
        });
        let bridge_sub = Subscription::run(bridge_event_stream).map(Message::BridgeEvent);
        if self.has_active_animation() {
            let anim_sub = window::frames().map(Message::AnimationFrame);
            Subscription::batch([win_sub, key_sub, mod_sub, bridge_sub, anim_sub])
        } else {
            Subscription::batch([win_sub, key_sub, mod_sub, bridge_sub])
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_inner(message);
        if !self.has_active_animation() {
            self.last_anim_instant = None;
        }
        task
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => {}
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
                if !self.coordinator.is_visible() {
                    self.apply_native_hide();
                }
            }
            Message::WindowEventOccurred(event) => match event {
                window::Event::Opened { .. } => {
                    if self.main_window_id.is_none() {
                        return window::get_oldest().map(Message::WindowDiscovered);
                    }
                }
                window::Event::Focused => {
                    self.was_focused_since_show = true;
                }
                window::Event::Unfocused => {
                    self.shift_held = false;
                    if std::env::var_os("GLISS_QA_HOLD").is_some()
                        || !self.was_focused_since_show
                        || self.now_ms().saturating_sub(self.last_show_ms) < 250
                    {
                        return Task::none();
                    }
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
                return self.switch_view(target);
            }
            Message::ToggleTechSafe => {
                self.config.tech_safe = !self.config.tech_safe;
                self.anim_tech_safe.set_target(self.config.tech_safe);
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
                if matches!(action, text_editor::Action::Edit(text_editor::Edit::Enter))
                    && self.view == ActiveView::Translate
                    && !self.shift_held
                    && !self.translated_text.trim().is_empty()
                    && !self.is_loading
                {
                    return self.update(Message::CopyTranslation);
                }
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
            Message::AnimationFrame(now) => {
                let dt = self
                    .last_anim_instant
                    .map(|prev| {
                        now.duration_since(prev)
                            .as_secs_f32()
                            .clamp(0.0, MAX_ANIM_DT_SECS)
                    })
                    .unwrap_or(0.0);
                self.last_anim_instant = Some(now);

                if self.is_loading || self.wordbook_loading || self.wordbook_loading_more {
                    self.shimmer_phase = (self.shimmer_phase + dt * SHIMMER_CYCLES_PER_SEC) % 1.0;
                }
                self.anim_tech_safe.advance(dt);
                self.anim_open_at_login.advance(dt);
                self.anim_edge_dock_enabled.advance(dt);
                self.anim_idle_edge_peek.advance(dt);
                self.anim_selection_pill.advance(dt);
            }
            Message::OutputScrolled(metrics) => {
                let (top, bottom) = compute_scroll_fades(
                    metrics.abs_y,
                    metrics.rel_y,
                    metrics.content_height,
                    metrics.viewport_height,
                );
                if self.show_top_fade != top || self.show_bottom_fade != bottom {
                    self.show_top_fade = top;
                    self.show_bottom_fade = bottom;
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
                let selection = self.source_content.selection();
                let maybe_term =
                    extract_save_term(&self.source_text, selection.as_deref(), MAX_SAVE_TERM_CHARS);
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
                                    self.load_wordbook_first_page(),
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
                self.wordbook_search_seq = self.wordbook_search_seq.wrapping_add(1);
                let seq = self.wordbook_search_seq;
                return Task::perform(
                    async move {
                        tokio::time::sleep(Duration::from_millis(WORDBOOK_SEARCH_DEBOUNCE_MS))
                            .await;
                        seq
                    },
                    Message::WordbookSearchDebounceTick,
                );
            }
            Message::WordbookSearchDebounceTick(seq) => {
                if seq == self.wordbook_search_seq {
                    return self.load_wordbook_first_page();
                }
            }
            Message::WordbookFilterChanged(f) => {
                if self.wordbook_filter != f {
                    self.wordbook_filter = f;
                    self.wordbook_search_seq = self.wordbook_search_seq.wrapping_add(1);
                    return self.load_wordbook_first_page();
                }
            }
            Message::WordbookResetFilters => {
                self.wordbook_query.clear();
                self.wordbook_filter = WordbookFilter::All;
                self.wordbook_search_seq = self.wordbook_search_seq.wrapping_add(1);
                return self.load_wordbook_first_page();
            }
            Message::WordbookScrolled(metrics) => {
                if should_trigger_infinite_scroll(
                    self.wordbook_has_more,
                    self.wordbook_loading,
                    self.wordbook_loading_more,
                    metrics,
                ) {
                    return self.load_more_wordbook();
                }
            }
            Message::WordbookLoaded {
                req_seq,
                append,
                result,
            } => {
                if req_seq != self.wordbook_req_seq {
                    return Task::none();
                }
                if append {
                    self.wordbook_loading_more = false;
                } else {
                    self.wordbook_loading = false;
                }
                match result {
                    Ok(payload) => {
                        if append {
                            let added =
                                dedup_append_entries(&mut self.wordbook_items, payload.items);
                            self.wordbook_total = payload.total_count;
                            self.wordbook_has_more = added > 0 && payload.has_more;
                        } else {
                            self.wordbook_items = payload.items;
                            self.wordbook_total = payload.total_count;
                            self.wordbook_has_more = payload.has_more;
                        }
                        self.wordbook_error = None;
                    }
                    Err(err) => {
                        self.wordbook_error = Some(err.message);
                    }
                }
            }
            Message::WordbookToggleSelectMode => {
                self.wordbook_select_mode = !self.wordbook_select_mode;
                if !self.wordbook_select_mode {
                    self.wordbook_selected_ids.clear();
                }
            }
            Message::WordbookToggleSelectRow(id) => {
                if !self.wordbook_selected_ids.remove(&id) {
                    self.wordbook_selected_ids.insert(id);
                }
            }
            Message::WordbookSelectAll => {
                self.wordbook_selected_ids = self.wordbook_items.iter().map(|e| e.id).collect();
            }
            Message::WordbookClearSelection => {
                self.wordbook_selected_ids.clear();
            }
            Message::WordbookSpeakTerm(term) => {
                let spoke = tts::speak_text(&term, "en-US");
                self.wordbook_status = Some(if spoke {
                    format!("Pronouncing {term}")
                } else {
                    "Speech playback unavailable".to_owned()
                });
            }
            Message::WordbookPromptSingleDelete { id, term } => {
                self.wordbook_confirm_delete = Some(DeleteConfirmTarget::Single { id, term });
            }
            Message::WordbookPromptBulkDelete => {
                if !self.wordbook_selected_ids.is_empty() && !self.wordbook_is_bulk_deleting {
                    let ids: Vec<i64> = self.wordbook_selected_ids.iter().copied().collect();
                    self.wordbook_confirm_delete = Some(DeleteConfirmTarget::Bulk { ids });
                }
            }
            Message::WordbookCancelDelete => {
                self.wordbook_confirm_delete = None;
            }
            Message::WordbookConfirmDelete => {
                let Some(target) = self.wordbook_confirm_delete.take() else {
                    return Task::none();
                };
                let state = Arc::clone(&self.state);
                match target {
                    DeleteConfirmTarget::Single { id, term } => {
                        return Task::perform(
                            async move {
                                let result = state.delete_word_checked(id);
                                (id, term, result)
                            },
                            |(id, term, result)| Message::WordbookSingleDeleted {
                                id,
                                term,
                                result,
                            },
                        );
                    }
                    DeleteConfirmTarget::Bulk { ids } => {
                        self.wordbook_is_bulk_deleting = true;
                        return Task::perform(
                            async move {
                                let result = state.wordbook().delete_words(&ids);
                                (ids, result)
                            },
                            |(ids, result)| Message::WordbookBulkDeleted { ids, result },
                        );
                    }
                }
            }
            Message::WordbookSingleDeleted { id, term, result } => match result {
                Ok(()) => {
                    self.wordbook_selected_ids.remove(&id);
                    self.wordbook_items.retain(|entry| entry.id != id);
                    self.wordbook_total = self.wordbook_total.saturating_sub(1);
                    if (self.wordbook_items.len() as u64) >= self.wordbook_total {
                        self.wordbook_has_more = false;
                    }
                    self.wordbook_status = Some(format!("Deleted {term}"));
                    self.wordbook_error = None;
                    if self.wordbook_items.len() < WORDBOOK_PAGE_SIZE && self.wordbook_has_more {
                        return self.load_more_wordbook();
                    }
                }
                Err(err) => self.wordbook_error = Some(err.message),
            },
            Message::WordbookBulkDeleted { ids, result } => {
                self.wordbook_is_bulk_deleting = false;
                match result {
                    Ok(deleted_count) => {
                        let deleted_set: BTreeSet<i64> = ids.into_iter().collect();
                        let prev_len = self.wordbook_items.len();
                        self.wordbook_items
                            .retain(|entry| !deleted_set.contains(&entry.id));
                        self.wordbook_selected_ids.clear();
                        self.wordbook_select_mode = false;
                        let removed = if deleted_count > 0 {
                            deleted_count
                        } else {
                            prev_len.saturating_sub(self.wordbook_items.len()) as u64
                        };
                        self.wordbook_total = self.wordbook_total.saturating_sub(removed);
                        if (self.wordbook_items.len() as u64) >= self.wordbook_total {
                            self.wordbook_has_more = false;
                        }
                        let noun = if deleted_count == 1 { "word" } else { "words" };
                        self.wordbook_status = Some(format!("Deleted {deleted_count} {noun}"));
                        self.wordbook_error = None;
                        if self.wordbook_items.len() < WORDBOOK_PAGE_SIZE && self.wordbook_has_more
                        {
                            return self.load_more_wordbook();
                        }
                    }
                    Err(err) => self.wordbook_error = Some(err.message),
                }
            }
            Message::TriggerSnapOcr => {
                self.bridge.send(BridgeCommand::TriggerSnapOcr);
            }
            Message::StartTypingFromNotice => {
                self.direction = Direction::IdEn;
                self.direction_locked = true;
                return self.switch_view(ActiveView::Translate);
            }
            Message::SettingsToggleOpenAtLogin => {
                self.config.open_at_login = !self.config.open_at_login;
                self.anim_open_at_login
                    .set_target(self.config.open_at_login);
                let msg = if self.config.open_at_login {
                    "Open at Login enabled"
                } else {
                    "Open at Login disabled"
                };
                self.persist_config_with_status(msg);
            }
            Message::SettingsShortcutTranslateChanged(val) => {
                self.shortcut_drafts.translate_selection = val.clone();
                if is_valid_shortcut_draft(&val) {
                    self.config.shortcuts.translate_selection = val.trim().to_owned();
                    self.persist_config_with_status("Shortcut updated");
                }
            }
            Message::SettingsShortcutWordbookChanged(val) => {
                self.shortcut_drafts.open_wordbook = val.clone();
                if is_valid_shortcut_draft(&val) {
                    self.config.shortcuts.open_wordbook = val.trim().to_owned();
                    self.persist_config_with_status("Shortcut updated");
                }
            }
            Message::SettingsShortcutSnapOcrChanged(val) => {
                self.shortcut_drafts.snap_ocr = val.clone();
                if is_valid_shortcut_draft(&val) {
                    self.config.shortcuts.snap_ocr = val.trim().to_owned();
                    self.persist_config_with_status("Shortcut updated");
                }
            }
            Message::SettingsSetTheme(mode) => {
                self.config.theme = mode;
                self.apply_dwm_theme();
                let msg = match mode {
                    ThemeMode::Dark => "Smoked Glass Dark applied",
                    ThemeMode::Light => "Daylight Glass Light applied",
                };
                self.persist_config_with_status(msg);
            }
            Message::SettingsToggleSelectionPill => {
                self.config.selection_pill_enabled = !self.config.selection_pill_enabled;
                self.anim_selection_pill
                    .set_target(self.config.selection_pill_enabled);
                let msg = if self.config.selection_pill_enabled {
                    "Selection Capsule enabled"
                } else {
                    "Selection Capsule disabled"
                };
                self.persist_config_with_status(msg);
            }
            Message::SettingsToggleEdgeDockEnabled => {
                self.config.edge_dock.enabled = !self.config.edge_dock.enabled;
                self.anim_edge_dock_enabled
                    .set_target(self.config.edge_dock.enabled);
                let msg = if self.config.edge_dock.enabled {
                    "Edge Dock enabled"
                } else {
                    "Edge Dock hidden"
                };
                self.persist_config_with_status(msg);
            }
            Message::SettingsSetDockSide(side) => {
                self.config.edge_dock.side = side;
                let msg = match side {
                    DockSide::Left => "Edge Dock snapped left",
                    DockSide::Right => "Edge Dock snapped right",
                };
                self.persist_config_with_status(msg);
            }
            Message::SettingsToggleIdlePeek => {
                self.config.edge_dock.idle_edge_peek = !self.config.edge_dock.idle_edge_peek;
                self.anim_idle_edge_peek
                    .set_target(self.config.edge_dock.idle_edge_peek);
                let msg = if self.config.edge_dock.idle_edge_peek {
                    "Idle Edge Peek enabled"
                } else {
                    "Idle Edge Peek disabled"
                };
                self.persist_config_with_status(msg);
            }
            Message::SettingsSetProvider(choice) => {
                self.config.ai_provider.provider = choice.0;
                self.persist_config_with_status("Translation engine updated");
            }
            Message::SettingsEndpointChanged(val) => {
                self.config.ai_provider.endpoint = val;
                self.persist_config_with_status("Endpoint updated");
            }
            Message::SettingsModelChanged(val) => {
                self.config.ai_provider.model = val;
                self.persist_config_with_status("Model updated");
            }
            Message::SettingsApiKeyChanged(val) => {
                self.config.ai_provider.api_key = val;
                self.persist_config_with_status("API key updated");
            }
            Message::KeyPressed(key, modifiers) => {
                self.shift_held = modifiers.shift();
                return self.handle_key_press(key, modifiers);
            }
            Message::ModifiersChanged(mods) => {
                self.shift_held = mods.shift();
            }
        }
        Task::none()
    }

    fn handle_bridge_event(&mut self, event: NativeShellEvent) -> Task<Message> {
        match event {
            NativeShellEvent::ToggleRequested(trigger) => {
                match self.coordinator.on_toggle(self.now_ms()) {
                    ToggleAction::Show { .. } => {
                        let show_task = self.position_and_show(trigger);
                        let qa_task = match std::env::var("GLISS_QA_VIEW").as_deref() {
                            Ok("expanded") => self.update(Message::ToggleCompactMode),
                            Ok("settings") => self.switch_view(ActiveView::Settings),
                            Ok("wordbook") => self.switch_view(ActiveView::Wordbook),
                            _ => Task::none(),
                        };
                        return Task::batch([show_task, qa_task]);
                    }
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
                let show_task = self.position_and_show(trigger);
                if open_empty_notice {
                    return Task::batch([
                        show_task,
                        self.switch_view(ActiveView::StatusNotice(NoticeMode::Ready)),
                    ]);
                } else {
                    let view_task = self.switch_view(ActiveView::Translate);
                    if let Some(incoming) = text {
                        self.direction_locked = false;
                        if let Some(detected) = detect_direction_from_text(&incoming) {
                            self.direction = detected;
                        }
                        self.source_content = text_editor::Content::with_text(&incoming);
                        self.source_text = incoming;
                        return Task::batch([show_task, view_task, self.trigger_translation_now()]);
                    }
                    return Task::batch([show_task, view_task]);
                }
            }
            NativeShellEvent::OpenWordbook(trigger) => {
                let _ = self.coordinator.on_explicit_show();
                let show_task = self.position_and_show(trigger);
                return Task::batch([show_task, self.switch_view(ActiveView::Wordbook)]);
            }
            NativeShellEvent::OpenSettings(trigger) => {
                let _ = self.coordinator.on_explicit_show();
                let show_task = self.position_and_show(trigger);
                return Task::batch([show_task, self.switch_view(ActiveView::Settings)]);
            }
            NativeShellEvent::OpenElevatedNotice(trigger) => {
                let _ = self.coordinator.on_explicit_show();
                let show_task = self.position_and_show(trigger);
                return Task::batch([
                    show_task,
                    self.switch_view(ActiveView::StatusNotice(NoticeMode::Elevated)),
                ]);
            }
            NativeShellEvent::WordSavedSilently => {
                return self.load_wordbook_first_page();
            }
            NativeShellEvent::EdgeDockPositionChanged { side, y_ratio } => {
                self.config.edge_dock.side = side;
                self.config.edge_dock.y_ratio = y_ratio;
            }
            NativeShellEvent::EdgeDockUpdated(cfg) => {
                self.anim_edge_dock_enabled.set_target(cfg.enabled);
                self.anim_idle_edge_peek.set_target(cfg.idle_edge_peek);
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
                if self.view == ActiveView::Wordbook && self.wordbook_confirm_delete.is_some() {
                    self.wordbook_confirm_delete = None;
                } else if self.is_loading {
                    self.cancel_in_flight();
                    self.is_loading = false;
                } else if self.view != ActiveView::Translate {
                    return self.switch_view(ActiveView::Translate);
                } else {
                    self.coordinator.on_explicit_hide(self.now_ms());
                    self.apply_native_hide();
                }
            }
            keyboard::Key::Character(ref ch)
                if modifiers.control() && ch.eq_ignore_ascii_case("s") =>
            {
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
            source_lang: None,
            target_lang: None,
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

    fn switch_view(&mut self, target: ActiveView) -> Task<Message> {
        self.view = target;
        self.warning_notice = None;
        self.wordbook_confirm_delete = None;
        if target == ActiveView::Settings {
            self.shortcut_drafts = self.config.shortcuts.clone();
        }

        let resize_task = if let Some(next_h) = compute_view_window_height(
            target,
            self.window_size.height,
            self.compact_mode,
            MIN_HEIGHT_PX,
            MAX_HEIGHT_PX,
        ) {
            self.window_size.height = next_h;
            if let Some(id) = self.main_window_id {
                window::resize(id, Size::new(self.window_size.width, next_h))
            } else {
                Task::none()
            }
        } else {
            Task::none()
        };

        if target == ActiveView::Wordbook {
            Task::batch([resize_task, self.load_wordbook_first_page()])
        } else {
            resize_task
        }
    }

    fn load_wordbook_first_page(&mut self) -> Task<Message> {
        self.wordbook_req_seq = self.wordbook_req_seq.wrapping_add(1);
        let req_seq = self.wordbook_req_seq;
        self.wordbook_loading = true;
        self.wordbook_loading_more = false;
        self.wordbook_error = None;

        let state = Arc::clone(&self.state);
        let query = self.wordbook_query.clone();
        let filter = self.wordbook_filter;
        Task::perform(
            async move { state.query_wordbook_page(&query, filter, Some(WORDBOOK_PAGE_SIZE), Some(0)) },
            move |result| Message::WordbookLoaded {
                req_seq,
                append: false,
                result,
            },
        )
    }

    fn load_more_wordbook(&mut self) -> Task<Message> {
        if self.wordbook_loading || self.wordbook_loading_more || !self.wordbook_has_more {
            return Task::none();
        }
        self.wordbook_loading_more = true;
        let req_seq = self.wordbook_req_seq;
        let offset = self.wordbook_items.len();
        let state = Arc::clone(&self.state);
        let query = self.wordbook_query.clone();
        let filter = self.wordbook_filter;

        Task::perform(
            async move {
                state.query_wordbook_page(&query, filter, Some(WORDBOOK_PAGE_SIZE), Some(offset))
            },
            move |result| Message::WordbookLoaded {
                req_seq,
                append: true,
                result,
            },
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
                    corners: DwmCornerStyle::Round,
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

    fn position_and_show(&mut self, trigger: AnchorTrigger) -> Task<Message> {
        self.last_show_ms = self.now_ms();
        self.was_focused_since_show = false;
        let Some(hwnd) = self.raw_hwnd() else {
            return Task::none();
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

        // SAFETY: Shows and focuses our owned popup window with AttachThreadInput fallback.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = BringWindowToTop(hwnd);
            let fg = GetForegroundWindow();
            let fg_tid = if !fg.is_invalid() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            let cur_tid = GetCurrentThreadId();
            let attached = fg_tid != 0
                && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }

        if let Some(id) = self.main_window_id {
            window::gain_focus(id)
        } else {
            Task::none()
        }
    }

    fn apply_native_hide(&mut self) {
        self.was_focused_since_show = false;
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
            ActiveView::Wordbook => wordbook::view(
                p,
                WordbookViewProps {
                    query: &self.wordbook_query,
                    filter: self.wordbook_filter,
                    items: &self.wordbook_items,
                    has_more: self.wordbook_has_more,
                    loading: self.wordbook_loading,
                    loading_more: self.wordbook_loading_more,
                    shimmer_phase: self.shimmer_phase,
                    error_message: self.wordbook_error.as_deref(),
                    select_mode: self.wordbook_select_mode,
                    selected_ids: &self.wordbook_selected_ids,
                    is_bulk_deleting: self.wordbook_is_bulk_deleting,
                },
            ),
            ActiveView::Settings => settings::view(
                p,
                SettingsViewProps {
                    config: &self.config,
                    shortcut_drafts: &self.shortcut_drafts,
                    switch_progress: SettingsSwitchProgress {
                        open_at_login: self.anim_open_at_login.value(),
                        edge_dock_enabled: self.anim_edge_dock_enabled.value(),
                        idle_edge_peek: self.anim_idle_edge_peek.value(),
                        selection_pill_enabled: self.anim_selection_pill.value(),
                    },
                },
            ),
            ActiveView::StatusNotice(mode) => status_notice::view(p, mode, None),
        };
        let footer = self.view_footer(p);

        let mut shell_col = column![
            container(header)
                .width(Length::Fill)
                .style(header_surface_style(p)),
            Self::divider(p),
            container(body)
                .width(Length::Fill)
                .height(Length::Fill)
                .clip(true),
        ];
        if let Some(ref warn) = self.warning_notice {
            shell_col = shell_col.push(
                container(text(warn).size(12).color(p.error_text))
                    .padding([6, 16])
                    .width(Length::Fill)
                    .style(error_card_style(p)),
            );
        }
        shell_col = shell_col.push(
            container(column![Self::divider(p), footer].width(Length::Fill))
                .width(Length::Fill)
                .clip(true),
        );

        let shell = container(shell_col.height(Length::Fill).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(window_shell_style(p));

        if self.view == ActiveView::Wordbook {
            if let Some(ref target) = self.wordbook_confirm_delete {
                return stack![
                    shell,
                    wordbook::view_delete_modal(p, target),
                    self.view_resize_overlay(),
                ]
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
            }
        }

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
            container(
                text("Minimize to Edge Dock")
                    .size(11.5)
                    .color(p.text_primary),
            )
            .padding([4, 9])
            .style(tooltip_style(p)),
            tooltip::Position::Bottom,
        )
        .gap(6);

        let mut title_row = Row::new()
            .spacing(8)
            .align_y(Vertical::Center)
            .push(text(self.header_title()).size(13.5).color(p.text_primary));

        if self.view == ActiveView::Wordbook {
            title_row = title_row.push(
                container(
                    text(self.wordbook_total.to_string())
                        .size(11.5)
                        .color(p.text_muted),
                )
                .padding([2, 8])
                .style(lang_pill_badge_style(p)),
            );
        }

        let drag_title = mouse_area(
            row![title_row, horizontal_space().width(Length::Fill)]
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
                        container(
                            row![
                                text("Tech-Safe").size(12).color(if self.config.tech_safe {
                                    p.text_primary
                                } else {
                                    p.text_muted
                                }),
                                monochrome_switch_animated(p, self.anim_tech_safe.value()),
                            ]
                            .spacing(7)
                            .align_y(Vertical::Center),
                        )
                        .height(Length::Fill)
                        .padding([0, 8])
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                    )
                    .height(28)
                    .padding(0)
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
            ActiveView::Wordbook => {
                let select_label = if self.wordbook_select_mode {
                    "Done"
                } else {
                    "Select"
                };
                let select_btn = button(
                    container(text(select_label).size(12))
                        .height(Length::Fill)
                        .padding([0, 11])
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                )
                .height(28)
                .padding(0)
                .style(pill_button_style(p, self.wordbook_select_mode))
                .on_press(Message::WordbookToggleSelectMode);

                let filter_seg = segmented_pill(
                    p,
                    &wordbook::WORDBOOK_FILTER_OPTIONS,
                    self.wordbook_filter,
                    Message::WordbookFilterChanged,
                );

                right_controls = right_controls.push(select_btn).push(filter_seg);
            }
            ActiveView::Settings => {}
        }

        row![brand_btn, drag_title, right_controls]
            .spacing(8)
            .padding([10, 16])
            .align_y(Vertical::Center)
            .width(Length::Fill)
            .into()
    }

    fn view_footer(&self, p: RaycastPalette) -> Element<'_, Message> {
        let mut left_btns = Row::new().spacing(10).align_y(Vertical::Center);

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
            let status_msg = match self.view {
                ActiveView::Wordbook => self.wordbook_status.as_deref(),
                ActiveView::Settings => self.settings_status.as_deref(),
                _ => None,
            };
            if let Some(status) = status_msg {
                left_btns = left_btns.push(text(status).size(12.0).color(p.text_muted));
            }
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
                            container(
                                row![
                                    text("Cancel").size(12.5).color(p.text_muted),
                                    keycap(p, "Esc"),
                                ]
                                .spacing(6)
                                .align_y(Vertical::Center),
                            )
                            .height(Length::Fill)
                            .padding([0, 12])
                            .align_x(Horizontal::Center)
                            .align_y(Vertical::Center),
                        )
                        .height(30)
                        .padding(0)
                        .style(ghost_button_style(p))
                        .on_press(Message::CancelTranslation),
                    )
                    .height(30)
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
                        container(
                            row![
                                text(copy_label).size(12.5).color(p.text_primary),
                                return_keycap(p),
                            ]
                            .spacing(6)
                            .align_y(Vertical::Center),
                        )
                        .height(Length::Fill)
                        .padding([0, 10])
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                    )
                    .height(30)
                    .padding(0)
                    .style(ghost_button_style(p));
                    if !self.translated_text.trim().is_empty() {
                        copy_btn = copy_btn.on_press(Message::CopyTranslation);
                    }

                    let mut save_btn = button(
                        container(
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
                        .height(Length::Fill)
                        .padding([0, 10])
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                    )
                    .height(30)
                    .padding(0)
                    .style(ghost_button_style(p));
                    if !self.source_text.trim().is_empty()
                        && !self.translated_text.trim().is_empty()
                    {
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
                    .height(30)
                    .style(capsule_bar_style(p))
                    .into()
                }
            }
            ActiveView::StatusNotice(NoticeMode::Ready) => container(
                button(
                    container(
                        row![
                            text("Start Typing (ID to EN)")
                                .size(12.5)
                                .color(p.text_primary),
                            return_keycap(p),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    )
                    .height(Length::Fill)
                    .padding([0, 12])
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
                )
                .height(30)
                .padding(0)
                .style(ghost_button_style(p))
                .on_press(Message::StartTypingFromNotice),
            )
            .height(30)
            .style(capsule_bar_style(p))
            .into(),
            ActiveView::StatusNotice(NoticeMode::Elevated) => container(
                button(
                    container(
                        row![
                            text("Snap OCR").size(12.5).color(p.text_primary),
                            keycap(p, "Alt+Shift+Q"),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    )
                    .height(Length::Fill)
                    .padding([0, 12])
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
                )
                .height(30)
                .padding(0)
                .style(ghost_button_style(p))
                .on_press(Message::TriggerSnapOcr),
            )
            .height(30)
            .style(capsule_bar_style(p))
            .into(),
            ActiveView::Wordbook | ActiveView::Settings => container(
                button(
                    container(
                        row![
                            text("Back to Translate").size(12.5).color(p.text_primary),
                            keycap(p, "Esc"),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    )
                    .height(Length::Fill)
                    .padding([0, 12])
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
                )
                .height(30)
                .padding(0)
                .style(ghost_button_style(p))
                .on_press(Message::OpenView(ActiveView::Translate)),
            )
            .height(30)
            .style(capsule_bar_style(p))
            .into(),
        };

        container(
            row![
                left_btns,
                horizontal_space().width(Length::Fill),
                primary_capsule,
            ]
            .padding([10, 16])
            .align_y(Vertical::Center)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .style(footer_surface_style(p))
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
            if iced::futures::SinkExt::send(&mut output, event)
                .await
                .is_err()
            {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gliss_core::platform::window_shell::RectPx;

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
        let labels: Vec<String> = settings::PROVIDER_CHOICES
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            labels,
            vec![
                "Google GTX Default",
                "DeepL",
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
