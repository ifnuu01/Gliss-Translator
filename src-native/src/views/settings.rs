//! Pixel-faithful native `SettingsView` matching `src/views/SettingsView.tsx`.

use iced::alignment::Vertical;
use iced::widget::{
    button, column, container, pick_list, row, scrollable, text, text_input, vertical_space, Column,
};
use iced::{Element, Font, Length, Padding};

use gliss_core::config::{AppConfig, DockSide, ShortcutConfig, ThemeMode, TranslationProvider};

use crate::app::Message;
use crate::components::{keycap, monochrome_switch_animated, segmented_pill};
use crate::theme::{
    command_row_button_style, divider_style, hidden_scrollable_style, input_style,
    pick_list_menu_style, pick_list_style, split_pane_style, RaycastPalette,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderChoice(pub TranslationProvider);

impl std::fmt::Display for ProviderChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            TranslationProvider::Gtx => write!(f, "Google GTX Default"),
            TranslationProvider::Deepl => write!(f, "DeepL"),
            TranslationProvider::OpenaiCompatible => write!(f, "OpenAI-Compatible"),
            TranslationProvider::Gemini => write!(f, "Google Gemini"),
            TranslationProvider::Ollama => write!(f, "Local Ollama"),
        }
    }
}

pub const PROVIDER_CHOICES: [ProviderChoice; 5] = [
    ProviderChoice(TranslationProvider::Gtx),
    ProviderChoice(TranslationProvider::Deepl),
    ProviderChoice(TranslationProvider::OpenaiCompatible),
    ProviderChoice(TranslationProvider::Gemini),
    ProviderChoice(TranslationProvider::Ollama),
];

const DOCK_SIDE_OPTIONS: [(DockSide, &str); 2] = [
    (DockSide::Left, "Dock Left"),
    (DockSide::Right, "Dock Right"),
];

const THEME_OPTIONS: [(ThemeMode, &str); 2] = [
    (ThemeMode::Dark, "Smoked Glass Dark"),
    (ThemeMode::Light, "Daylight Glass Light"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsSwitchProgress {
    pub open_at_login: f32,
    pub edge_dock_enabled: f32,
    pub idle_edge_peek: f32,
    pub selection_pill_enabled: f32,
}

pub struct SettingsViewProps<'a> {
    pub config: &'a AppConfig,
    pub shortcut_drafts: &'a ShortcutConfig,
    pub switch_progress: SettingsSwitchProgress,
}

pub const fn endpoint_placeholder(provider: TranslationProvider) -> &'static str {
    match provider {
        TranslationProvider::Ollama => "http://localhost:11434",
        TranslationProvider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
        TranslationProvider::OpenaiCompatible => "https://api.openai.com/v1",
        TranslationProvider::Deepl => "Auto-detect Free (:fx) or Pro",
        TranslationProvider::Gtx => "",
    }
}

/// Generic model hint: model IDs come from the provider's live catalog, never a hardcoded name.
pub const MODEL_ID_PLACEHOLDER: &str = "Select or type a model ID";

pub const fn model_placeholder(provider: TranslationProvider) -> &'static str {
    match provider {
        TranslationProvider::Ollama
        | TranslationProvider::Gemini
        | TranslationProvider::OpenaiCompatible => MODEL_ID_PLACEHOLDER,
        TranslationProvider::Deepl => "Automatic (DeepL)",
        TranslationProvider::Gtx => "",
    }
}

pub const fn api_key_placeholder(provider: TranslationProvider) -> &'static str {
    match provider {
        TranslationProvider::Ollama => "Optional for local Ollama",
        TranslationProvider::Deepl => "Enter DeepL API key (ends with :fx for Free)",
        TranslationProvider::Gemini | TranslationProvider::OpenaiCompatible => "Enter API key",
        TranslationProvider::Gtx => "",
    }
}

/// Validates a user-typed shortcut draft before persisting so empty or trailing-plus drafts
/// do not cause flicker or invalid config writes.
pub fn is_valid_shortcut_draft(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 36 {
        return false;
    }
    trimmed.split('+').all(|segment| !segment.trim().is_empty())
}

pub fn view<'a>(p: RaycastPalette, props: SettingsViewProps<'a>) -> Element<'a, Message> {
    let cfg = props.config;

    // 1. General
    let general_section = section_group(
        p,
        "General",
        toggle_row(
            p,
            "Open at Login",
            "Launch Gliss automatically when Windows starts",
            props.switch_progress.open_at_login,
            Message::SettingsToggleOpenAtLogin,
        ),
    );

    // 2. Global Shortcuts
    let shortcuts_card = column![
        shortcut_row(
            p,
            "Translate Selection",
            &cfg.shortcuts.translate_selection,
            &props.shortcut_drafts.translate_selection,
            Message::SettingsShortcutTranslateChanged,
        ),
        shortcut_row(
            p,
            "Open Wordbook",
            &cfg.shortcuts.open_wordbook,
            &props.shortcut_drafts.open_wordbook,
            Message::SettingsShortcutWordbookChanged,
        ),
        shortcut_row(
            p,
            "Snap OCR",
            &cfg.shortcuts.snap_ocr,
            &props.shortcut_drafts.snap_ocr,
            Message::SettingsShortcutSnapOcrChanged,
        ),
    ]
    .spacing(2);
    let shortcuts_section = section_group(p, "Global Shortcuts", shortcuts_card.into());

    // 3. Edge Dock
    let dock_side_row = container(
        row![
            column![
                text("Dock Side").size(13.5).color(p.text_primary),
                text("Snap the floating handle to the left or right display edge")
                    .size(12.0)
                    .color(p.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            segmented_pill(
                p,
                &DOCK_SIDE_OPTIONS,
                cfg.edge_dock.side,
                Message::SettingsSetDockSide,
            ),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .padding([8, 12])
    .width(Length::Fill);

    let edge_dock_card = column![
        toggle_row(
            p,
            "Enable Edge Dock",
            "Keep the magnetic G handle pinned to your screen edge",
            props.switch_progress.edge_dock_enabled,
            Message::SettingsToggleEdgeDockEnabled,
        ),
        dock_side_row,
        toggle_row(
            p,
            "Idle Edge Peek",
            "Tuck 6px into the screen edge when idle so scrollbars stay clear",
            props.switch_progress.idle_edge_peek,
            Message::SettingsToggleIdlePeek,
        ),
    ]
    .spacing(2);
    let edge_dock_section = section_group(p, "Edge Dock", edge_dock_card.into());

    // 4. Selection Pill
    let selection_pill_section = section_group(
        p,
        "Selection Pill",
        toggle_row(
            p,
            "Enable Selection Capsule",
            "Show the compact Translate and Save capsule near selected text",
            props.switch_progress.selection_pill_enabled,
            Message::SettingsToggleSelectionPill,
        ),
    );

    // 5. Appearance
    let appearance_row = container(
        row![
            column![
                text("Theme").size(13.5).color(p.text_primary),
                text("Switch between Smoked Glass Dark and Daylight Glass Light")
                    .size(12.0)
                    .color(p.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            segmented_pill(p, &THEME_OPTIONS, cfg.theme, Message::SettingsSetTheme,),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .padding([8, 12])
    .width(Length::Fill);
    let appearance_section = section_group(p, "Appearance", appearance_row.into());

    // 6. Translation Engine
    let provider_picker = pick_list(
        &PROVIDER_CHOICES[..],
        Some(ProviderChoice(cfg.ai_provider.provider)),
        Message::SettingsSetProvider,
    )
    .padding([6, 10])
    .text_size(12.0)
    .style(pick_list_style(p))
    .menu_style(pick_list_menu_style(p));

    let mut engine_card_col = Column::new().spacing(12).padding([6, 6]).push(
        row![
            column![
                text("Optional AI Provider").size(13.5).color(p.text_primary),
                text("Use free Google GTX by default or connect a BYOK / local model for Casual and Formal tone")
                    .size(12.0)
                    .color(p.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            provider_picker,
        ]
        .spacing(14)
        .align_y(Vertical::Center)
        .width(Length::Fill),
    );

    if cfg.ai_provider.provider != TranslationProvider::Gtx {
        let ep_placeholder = endpoint_placeholder(cfg.ai_provider.provider);
        let mdl_placeholder = model_placeholder(cfg.ai_provider.provider);
        let key_placeholder = api_key_placeholder(cfg.ai_provider.provider);

        let endpoint_col = column![
            text("Endpoint URL").size(12.0).color(p.text_muted),
            text_input(ep_placeholder, &cfg.ai_provider.endpoint)
                .font(Font::MONOSPACE)
                .size(12.0)
                .padding([6, 10])
                .width(Length::Fill)
                .style(input_style(p))
                .on_input(Message::SettingsEndpointChanged),
        ]
        .spacing(4)
        .width(Length::FillPortion(1));

        let model_col = column![
            text("Model").size(12.0).color(p.text_muted),
            text_input(mdl_placeholder, &cfg.ai_provider.model)
                .font(Font::MONOSPACE)
                .size(12.0)
                .padding([6, 10])
                .width(Length::Fill)
                .style(input_style(p))
                .on_input(Message::SettingsModelChanged),
        ]
        .spacing(4)
        .width(Length::FillPortion(1));

        let api_key_col = column![
            text("API Key").size(12.0).color(p.text_muted),
            text_input(key_placeholder, &cfg.ai_provider.api_key)
                .secure(true)
                .font(Font::MONOSPACE)
                .size(12.0)
                .padding([6, 10])
                .width(Length::Fill)
                .style(input_style(p))
                .on_input(Message::SettingsApiKeyChanged),
        ]
        .spacing(4)
        .width(Length::Fill);

        engine_card_col = engine_card_col
            .push(
                container(vertical_space().height(1))
                    .width(Length::Fill)
                    .height(1)
                    .style(divider_style(p)),
            )
            .push(
                row![endpoint_col, model_col]
                    .spacing(10)
                    .width(Length::Fill),
            )
            .push(api_key_col);
    }

    let engine_section = section_group(p, "Translation Engine", engine_card_col.into());

    let sections = column![
        general_section,
        shortcuts_section,
        edge_dock_section,
        selection_pill_section,
        appearance_section,
        engine_section,
    ]
    .spacing(12)
    .padding(Padding {
        top: 12.0,
        right: 16.0,
        bottom: 16.0,
        left: 16.0,
    })
    .width(Length::Fill);

    scrollable(sections)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(0).scroller_width(0),
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(hidden_scrollable_style(p))
        .into()
}

fn section_group<'a>(
    p: RaycastPalette,
    title: &'a str,
    card_content: Element<'a, Message>,
) -> Element<'a, Message> {
    column![
        container(text(title).size(11.5).color(p.text_muted)).padding([0, 8]),
        container(card_content)
            .padding(6)
            .width(Length::Fill)
            .style(split_pane_style(p)),
    ]
    .spacing(6)
    .width(Length::Fill)
    .into()
}

fn toggle_row<'a>(
    p: RaycastPalette,
    title: &'a str,
    subtitle: &'a str,
    progress: f32,
    on_press: Message,
) -> Element<'a, Message> {
    button(
        row![
            column![
                text(title).size(13.5).color(p.text_primary),
                text(subtitle).size(12.0).color(p.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            monochrome_switch_animated(p, progress),
        ]
        .spacing(16)
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(command_row_button_style(p, false))
    .on_press(on_press)
    .into()
}

fn shortcut_row<'a, F>(
    p: RaycastPalette,
    title: &'a str,
    persisted_value: &'a str,
    draft_value: &'a str,
    on_input: F,
) -> Element<'a, Message>
where
    F: Fn(String) -> Message + 'a,
{
    container(
        row![
            text(title)
                .size(13.5)
                .color(p.text_primary)
                .width(Length::Fill),
            row![
                keycap(p, persisted_value),
                text_input("", draft_value)
                    .font(Font::MONOSPACE)
                    .size(12.0)
                    .padding([5, 8])
                    .width(108)
                    .style(input_style(p))
                    .on_input(on_input),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .width(Length::Fill),
    )
    .padding([7, 12])
    .width(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_choices_cover_all_variants_without_edition_switcher() {
        let labels: Vec<String> = PROVIDER_CHOICES.iter().map(ToString::to_string).collect();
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
            let lower = label.to_lowercase();
            assert!(!lower.contains("webview"));
            assert!(!lower.contains("native"));
            assert!(!lower.contains("edition"));
        }
    }

    #[test]
    fn provider_placeholders_match_spec_per_provider() {
        assert_eq!(
            endpoint_placeholder(TranslationProvider::Ollama),
            "http://localhost:11434"
        );
        assert_eq!(
            model_placeholder(TranslationProvider::Ollama),
            "Select or type a model ID"
        );
        assert_eq!(
            api_key_placeholder(TranslationProvider::Ollama),
            "Optional for local Ollama"
        );

        assert_eq!(
            endpoint_placeholder(TranslationProvider::Gemini),
            "https://generativelanguage.googleapis.com/v1beta"
        );
        assert_eq!(
            model_placeholder(TranslationProvider::Gemini),
            "Select or type a model ID"
        );
        assert_eq!(
            api_key_placeholder(TranslationProvider::Gemini),
            "Enter API key"
        );

        assert_eq!(
            endpoint_placeholder(TranslationProvider::OpenaiCompatible),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            model_placeholder(TranslationProvider::OpenaiCompatible),
            "Select or type a model ID"
        );
        assert_eq!(
            api_key_placeholder(TranslationProvider::OpenaiCompatible),
            "Enter API key"
        );

        assert_eq!(endpoint_placeholder(TranslationProvider::Gtx), "");
        assert_eq!(model_placeholder(TranslationProvider::Gtx), "");
        assert_eq!(api_key_placeholder(TranslationProvider::Gtx), "");
        assert_eq!(
            endpoint_placeholder(TranslationProvider::Deepl),
            "Auto-detect Free (:fx) or Pro"
        );
        assert_eq!(
            model_placeholder(TranslationProvider::Deepl),
            "Automatic (DeepL)"
        );
        assert_eq!(
            api_key_placeholder(TranslationProvider::Deepl),
            "Enter DeepL API key (ends with :fx for Free)"
        );
    }

    #[test]
    fn shortcut_draft_validation_rejects_empty_and_trailing_plus() {
        assert!(is_valid_shortcut_draft("Alt+Q"));
        assert!(is_valid_shortcut_draft("Ctrl+Shift+G"));
        assert!(!is_valid_shortcut_draft(""));
        assert!(!is_valid_shortcut_draft("   "));
        assert!(!is_valid_shortcut_draft("Alt+"));
        assert!(!is_valid_shortcut_draft("+Q"));
        assert!(!is_valid_shortcut_draft("Alt++Q"));
    }

    #[test]
    fn settings_source_contains_zero_edition_switcher_or_webview2_copy() {
        let src = include_str!("settings.rs");
        let ui_only = src.split("#[cfg(test)]").next().unwrap_or(src);
        let lower = ui_only.to_lowercase();
        assert!(!lower.contains("webview"));
        assert!(!lower.contains("edition"));
        assert!(!lower.contains("switcher"));
    }
}
