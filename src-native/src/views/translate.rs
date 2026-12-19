//! Pixel-faithful native `TranslateView` matching `src/views/TranslateView.tsx`.

use std::f32::consts::TAU;

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, column, container, horizontal_space, row, scrollable, stack, text, text_editor,
    tooltip, vertical_space, Column, Row,
};
use iced::{Element, Length, Padding};

use gliss_core::config::Direction;

use crate::app::{ActiveView, Message};
use crate::components::keycap;
use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    command_row_button_style, divider_style, editor_style, hidden_scrollable_style, icon_box_style,
    lang_pill_button_style, pane_icon_button_style, pill_button_style, scroll_fade_style,
    skeleton_bar_style, split_pane_style, swap_disc_button_style, tooltip_style, RaycastPalette,
};

pub const COMPACT_HEIGHT_DELTA_PX: f32 = 148.0;
pub const QUICK_ACTIONS_MIN_HEIGHT_PX: f32 = 430.0;
pub const MAX_SAVE_TERM_CHARS: usize = 240;

const INDONESIAN_MARKERS: &[&str] = &[
    "yang",
    "dan",
    "di",
    "ke",
    "dari",
    "ini",
    "itu",
    "untuk",
    "dengan",
    "tidak",
    "bisa",
    "sudah",
    "belum",
    "saya",
    "aku",
    "kamu",
    "anda",
    "kita",
    "kami",
    "mereka",
    "mas",
    "mbak",
    "pak",
    "bu",
    "ya",
    "dong",
    "sih",
    "aja",
    "banget",
    "akan",
    "sedang",
    "telah",
    "pada",
    "juga",
    "atau",
    "karena",
    "kalau",
    "jika",
    "tetapi",
    "tapi",
    "hanya",
    "lebih",
    "sangat",
    "lagi",
    "baru",
    "semua",
    "setiap",
    "harus",
    "mau",
    "ingin",
    "perlu",
    "tolong",
    "terima",
    "kasih",
    "mohon",
    "maaf",
    "selamat",
    "perbaiki",
    "masalah",
    "isu",
    "hari",
    "besok",
    "kemarin",
    "sekarang",
    "nanti",
    "gimana",
    "kenapa",
    "apa",
    "siapa",
    "dimana",
    "kapan",
    "bagaimana",
    "ada",
    "bukan",
    "jangan",
    "boleh",
    "pernah",
    "masih",
    "sampai",
    "seperti",
    "oleh",
    "tentang",
    "antara",
    "dalam",
    "sebelum",
    "sesudah",
    "setelah",
    "supaya",
    "agar",
    "meski",
    "meskipun",
    "walaupun",
    "namun",
    "sehingga",
    "ketika",
    "saat",
    "buat",
    "bikin",
    "kirim",
    "balas",
    "lihat",
    "tanya",
    "jawab",
    "bantu",
    "punya",
    "pakai",
    "jadi",
    "sama",
    "lain",
    "dulu",
    "terus",
    "mungkin",
    "pasti",
    "baik",
    "bagus",
    "cepat",
    "selesai",
    "mulai",
    "tunggu",
    "coba",
    "simpan",
    "buka",
    "tutup",
    "pastikan",
    "periksa",
    "gagal",
    "berhasil",
    "aman",
    "jelas",
    "tetap",
    "selalu",
    "segera",
    "butuh",
];

const ENGLISH_MARKERS: &[&str] = &[
    "the",
    "and",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "being",
    "have",
    "has",
    "had",
    "do",
    "does",
    "did",
    "will",
    "would",
    "shall",
    "should",
    "can",
    "could",
    "may",
    "might",
    "must",
    "to",
    "of",
    "in",
    "for",
    "on",
    "with",
    "at",
    "by",
    "from",
    "about",
    "as",
    "into",
    "through",
    "during",
    "before",
    "after",
    "between",
    "under",
    "again",
    "then",
    "once",
    "here",
    "there",
    "when",
    "where",
    "why",
    "how",
    "all",
    "any",
    "both",
    "each",
    "few",
    "more",
    "most",
    "other",
    "some",
    "such",
    "no",
    "not",
    "only",
    "own",
    "same",
    "so",
    "than",
    "too",
    "very",
    "just",
    "but",
    "if",
    "or",
    "because",
    "until",
    "while",
    "that",
    "this",
    "these",
    "those",
    "what",
    "which",
    "who",
    "your",
    "our",
    "their",
    "his",
    "her",
    "its",
    "my",
    "we",
    "they",
    "you",
    "she",
    "he",
    "it",
    "please",
    "thanks",
    "thank",
    "hello",
    "sorry",
    "ensure",
    "every",
    "remains",
    "never",
    "always",
    "without",
    "within",
    "whether",
    "however",
    "therefore",
    "although",
    "since",
    "unless",
    "none",
    "existing",
    "remain",
    "fully",
    "changes",
    "breaking",
    "support",
    "supports",
    "default",
    "enable",
    "enabled",
    "disable",
    "disabled",
    "update",
    "updated",
    "remove",
    "removed",
    "return",
    "returns",
    "compatible",
    "backwards",
    "backward",
    "layout",
    "schema",
    "contracts",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputScrollMetrics {
    pub abs_y: f32,
    pub rel_y: f32,
    pub content_height: f32,
    pub viewport_height: f32,
}

impl OutputScrollMetrics {
    pub fn from_viewport(vp: scrollable::Viewport) -> Self {
        Self {
            abs_y: vp.absolute_offset().y,
            rel_y: vp.relative_offset().y,
            content_height: vp.content_bounds().height,
            viewport_height: vp.bounds().height,
        }
    }
}

/// Computes `(show_top_fade, show_bottom_fade)` strictly avoiding phantom top fades at `scroll == 0`.
pub fn compute_scroll_fades(
    abs_y: f32,
    rel_y: f32,
    content_height: f32,
    viewport_height: f32,
) -> (bool, bool) {
    let show_top = abs_y > 2.0;
    let overflows = content_height > viewport_height + 1.0;
    let show_bottom = overflows && rel_y < 0.98;
    (show_top, show_bottom)
}

/// Returns `true` when `output_scrollable` needs `on_scroll` fade updates.
/// Short single-line outputs skip `on_scroll` so wheel scrolling stays 100% inside Iced/GPU.
pub fn should_track_output_scroll(is_loading: bool, translated_text: &str) -> bool {
    !is_loading
        && !translated_text.trim().is_empty()
        && (translated_text.len() > 80 || translated_text.contains('\n'))
}

/// Client-side language auto-detection matching `TranslateView.tsx` (`detectDirectionFromText`).
pub fn detect_direction_from_text(input: &str) -> Option<Direction> {
    let lower = input.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|token| token.len() >= 2)
        .collect();

    if words.len() < 2 {
        return None;
    }

    let mut id_score = 0u32;
    let mut en_score = 0u32;

    for word in words {
        if INDONESIAN_MARKERS.contains(&word) {
            id_score += 2;
        } else if word.len() >= 6
            && (word.ends_with("nya")
                || word.ends_with("kan")
                || word.ends_with("lah")
                || word.ends_with("kah"))
        {
            id_score += 1;
        }

        if ENGLISH_MARKERS.contains(&word) {
            en_score += 2;
        }
    }

    if id_score > en_score && id_score > 0 {
        Some(Direction::IdEn)
    } else if en_score > id_score && en_score > 0 {
        Some(Direction::EnId)
    } else {
        None
    }
}

/// Extracts the term to save: prefers non-empty trimmed selection, falling back to full trimmed text.
pub fn extract_save_term(
    full_text: &str,
    selection: Option<&str>,
    max_chars: usize,
) -> Option<String> {
    let raw = selection
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| full_text.trim());

    if raw.is_empty() {
        return None;
    }

    Some(raw.chars().take(max_chars).collect())
}

/// Adjusts the window height by `±148px` when toggling Compact Mode, clamped to `[min_h, max_h]`.
pub fn compute_compact_window_height(
    current_height: f32,
    next_compact: bool,
    min_h: f32,
    max_h: f32,
) -> f32 {
    let target = if next_compact {
        current_height - COMPACT_HEIGHT_DELTA_PX
    } else {
        current_height + COMPACT_HEIGHT_DELTA_PX
    };
    target.clamp(min_h, max_h)
}

/// Computes pulsing shimmer alpha `[0.06..=0.20]` for skeleton bar `bar_index`.
pub fn shimmer_alpha(phase: f32, bar_index: usize) -> f32 {
    let offset = (bar_index as f32) * 0.65;
    let wave = ((phase * TAU) - offset).sin() * 0.5 + 0.5;
    0.06 + wave * 0.14
}

pub struct TranslateViewProps<'a> {
    pub direction: Direction,
    pub source_content: &'a text_editor::Content,
    pub source_text: &'a str,
    pub translated_text: &'a str,
    pub phonetic: Option<&'a str>,
    pub part_of_speech: Option<&'a str>,
    pub is_loading: bool,
    pub shimmer_phase: f32,
    pub error_message: Option<&'a str>,
    pub show_top_fade: bool,
    pub show_bottom_fade: bool,
    pub compact_mode: bool,
    pub window_height: f32,
    pub wordbook_total: u64,
}

pub fn view<'a>(p: RaycastPalette, props: TranslateViewProps<'a>) -> Element<'a, Message> {
    let (src_label, tgt_label) = match props.direction {
        Direction::EnId => ("English", "Indonesian"),
        Direction::IdEn => ("Indonesian", "English"),
    };

    // Left pane: frameless text_editor + floating top-right Clear `×` + bottom centered language badge.
    let editor = text_editor(props.source_content)
        .placeholder("Select text anywhere or type here...")
        .height(Length::Fill)
        .padding(Padding {
            top: 0.0,
            right: 30.0,
            bottom: 0.0,
            left: 0.0,
        })
        .size(15.0)
        .style(editor_style(p))
        .on_action(Message::SourceEdited);

    let left_stack: Element<'a, Message> = if !props.source_text.trim().is_empty() {
        let clear_btn = tooltip(
            button(
                container(tinted_svg(IconKind::CloseX, 13.0, p.text_muted))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .width(28)
            .height(28)
            .padding(0)
            .style(pane_icon_button_style(p))
            .on_press(Message::ClearSource),
            container(text("Clear").size(11.5).color(p.text_primary))
                .padding([4, 9])
                .style(tooltip_style(p)),
            tooltip::Position::Left,
        )
        .gap(6);

        stack![
            container(editor).width(Length::Fill).height(Length::Fill),
            container(clear_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Right)
                .align_y(Vertical::Top),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        container(editor)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let src_pill = tooltip(
        button(
            container(text(src_label).size(12))
                .height(Length::Fill)
                .padding([0, 14])
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .height(26)
        .padding(0)
        .style(lang_pill_button_style(p))
        .on_press(Message::SwapLanguages),
        container(text("Swap languages").size(11.5).color(p.text_primary))
            .padding([4, 9])
            .style(tooltip_style(p)),
        tooltip::Position::Top,
    )
    .gap(6);

    let left_pane = container(
        column![
            left_stack,
            container(src_pill)
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        ]
        .spacing(12)
        .height(Length::Fill),
    )
    .width(Length::FillPortion(1))
    .height(Length::Fill)
    .padding(Padding {
        top: 18.0,
        right: 26.0,
        bottom: 16.0,
        left: 20.0,
    });

    // Right pane: scrollable output + dynamic top/bottom scroll fades + floating Speaker + bottom badge.
    let target_body: Element<'a, Message> = if props.is_loading {
        let bar_full = container(horizontal_space().width(Length::Fill))
            .width(Length::Fill)
            .height(10)
            .style(skeleton_bar_style(p, shimmer_alpha(props.shimmer_phase, 0)));

        let bar_92 = row![
            container(horizontal_space().width(Length::Fill))
                .width(Length::FillPortion(11))
                .height(10)
                .style(skeleton_bar_style(p, shimmer_alpha(props.shimmer_phase, 1))),
            horizontal_space().width(Length::FillPortion(1)),
        ]
        .width(Length::Fill);

        let bar_60 = row![
            container(horizontal_space().width(Length::Fill))
                .width(Length::FillPortion(3))
                .height(10)
                .style(skeleton_bar_style(p, shimmer_alpha(props.shimmer_phase, 2))),
            horizontal_space().width(Length::FillPortion(2)),
        ]
        .width(Length::Fill);

        column![
            text("Translating text...").size(12.0).color(p.text_muted),
            bar_full,
            bar_92,
            bar_60,
        ]
        .spacing(11)
        .padding(Padding {
            top: 2.0,
            right: 26.0,
            bottom: 4.0,
            left: 0.0,
        })
        .width(Length::Fill)
        .into()
    } else if let Some(err) = props.error_message {
        let mut err_col = column![text(err).size(13.5).color(p.error_text)].spacing(10);
        if !props.source_text.trim().is_empty() {
            err_col = err_col.push(
                button(
                    container(text("Retry").size(12))
                        .height(Length::Fill)
                        .padding([0, 13])
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                )
                .height(28)
                .padding(0)
                .style(pill_button_style(p, false))
                .on_press(Message::RetryTranslation),
            );
        }
        container(err_col)
            .padding(Padding {
                top: 0.0,
                right: 26.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Length::Fill)
            .into()
    } else if props.translated_text.trim().is_empty() {
        container(
            text("Type on the left to translate.")
                .size(15.0)
                .color(p.text_muted),
        )
        .padding(Padding {
            top: 0.0,
            right: 26.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(Length::Fill)
        .into()
    } else {
        let mut out_col = Column::new().spacing(6);
        out_col = out_col.push(text(props.translated_text).size(15.0).color(p.text_primary));
        if props.phonetic.is_some() || props.part_of_speech.is_some() {
            let meta = [props.part_of_speech, props.phonetic]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("  ");
            if !meta.is_empty() {
                out_col = out_col.push(text(meta).size(12.0).color(p.text_muted));
            }
        }
        container(out_col)
            .padding(Padding {
                top: 0.0,
                right: 28.0,
                bottom: 6.0,
                left: 0.0,
            })
            .width(Length::Fill)
            .into()
    };

    let mut output_scrollable = scrollable(target_body)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(0).scroller_width(0),
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(hidden_scrollable_style(p));

    if should_track_output_scroll(props.is_loading, props.translated_text) {
        output_scrollable = output_scrollable
            .on_scroll(|vp| Message::OutputScrolled(OutputScrollMetrics::from_viewport(vp)));
    }

    let mut right_layers = stack![container(output_scrollable)
        .width(Length::Fill)
        .height(Length::Fill)]
    .width(Length::Fill)
    .height(Length::Fill);

    if props.show_top_fade {
        right_layers = right_layers.push(
            container(
                container(vertical_space().height(24))
                    .width(Length::Fill)
                    .height(24)
                    .style(scroll_fade_style(p, true)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Top),
        );
    }

    if props.show_bottom_fade {
        right_layers = right_layers.push(
            container(
                container(vertical_space().height(24))
                    .width(Length::Fill)
                    .height(24)
                    .style(scroll_fade_style(p, false)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Vertical::Bottom),
        );
    }

    if !props.is_loading && !props.translated_text.trim().is_empty() {
        let speaker_btn = tooltip(
            button(
                container(tinted_svg(IconKind::Speaker, 14.5, p.text_muted))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .width(28)
            .height(28)
            .padding(0)
            .style(pane_icon_button_style(p))
            .on_press(Message::SpeakTarget),
            container(text("Listen").size(11.5).color(p.text_primary))
                .padding([4, 9])
                .style(tooltip_style(p)),
            tooltip::Position::Left,
        )
        .gap(6);

        right_layers = right_layers.push(
            container(speaker_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Right)
                .align_y(Vertical::Top),
        );
    }

    let tgt_pill = tooltip(
        button(
            container(text(tgt_label).size(12))
                .height(Length::Fill)
                .padding([0, 14])
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .height(26)
        .padding(0)
        .style(lang_pill_button_style(p))
        .on_press(Message::SwapLanguages),
        container(text("Swap languages").size(11.5).color(p.text_primary))
            .padding([4, 9])
            .style(tooltip_style(p)),
        tooltip::Position::Top,
    )
    .gap(6);

    let right_pane = container(
        column![
            right_layers,
            container(tgt_pill)
                .width(Length::Fill)
                .align_x(Horizontal::Center),
        ]
        .spacing(12)
        .height(Length::Fill),
    )
    .width(Length::FillPortion(1))
    .height(Length::Fill)
    .padding(Padding {
        top: 18.0,
        right: 20.0,
        bottom: 16.0,
        left: 26.0,
    });

    // Center 1px vertical divider + overlapping centered 30x30 arrow_disc Swap button.
    let center_divider = container(
        container(vertical_space().height(Length::Fill))
            .width(1)
            .height(Length::Fill)
            .style(divider_style(p)),
    )
    .padding([14, 0])
    .height(Length::Fill);

    let center_swap_btn = tooltip(
        button(
            container(tinted_svg(IconKind::Swap, 13.5, p.text_primary))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .width(30)
        .height(30)
        .padding(0)
        .style(swap_disc_button_style(p))
        .on_press(Message::SwapLanguages),
        container(
            text("Swap languages (Alt+S)")
                .size(11.5)
                .color(p.text_primary),
        )
        .padding([4, 9])
        .style(tooltip_style(p)),
        tooltip::Position::Top,
    )
    .gap(6);

    let split_card = container(
        stack![
            row![left_pane, center_divider, right_pane]
                .width(Length::Fill)
                .height(Length::Fill),
            container(center_swap_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(split_pane_style(p));

    let mut content = Column::new()
        .spacing(12)
        .padding(16)
        .height(Length::Fill)
        .push(split_card);

    if !props.compact_mode && props.window_height >= QUICK_ACTIONS_MIN_HEIGHT_PX {
        let word_noun = if props.wordbook_total == 1 {
            "word"
        } else {
            "words"
        };
        let wb_sub = format!("{} saved {}", props.wordbook_total, word_noun);

        let quick_actions = column![
            container(text("Quick Actions").size(11.5).color(p.text_muted)).padding([0, 8]),
            column![
                quick_action_row(
                    p,
                    IconKind::Bookmark,
                    "Save to Wordbook",
                    "Keep permanently in personal dictionary",
                    &["Ctrl", "S"],
                    true,
                    Message::SaveCurrentWord,
                ),
                quick_action_row(
                    p,
                    IconKind::Wordbook,
                    "Open Wordbook",
                    &wb_sub,
                    &["Alt", "W"],
                    false,
                    Message::OpenView(ActiveView::Wordbook),
                ),
                quick_action_row(
                    p,
                    IconKind::Swap,
                    "Swap Languages",
                    "Click the left pane anytime to type",
                    &["Alt", "S"],
                    false,
                    Message::SwapLanguages,
                ),
            ]
            .spacing(2),
        ]
        .spacing(6);

        content = content.push(quick_actions);
    }

    content.into()
}

fn quick_action_row<'a>(
    p: RaycastPalette,
    icon: IconKind,
    title: &'a str,
    subtitle: &str,
    keys: &[&'a str],
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let icon_chip = container(tinted_svg(icon, 13.0, p.text_primary))
        .width(24)
        .height(24)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(icon_box_style(p));

    let mut key_row = Row::new().spacing(4).align_y(Vertical::Center);
    for k in keys {
        key_row = key_row.push(keycap(p, k));
    }

    button(
        row![
            icon_chip,
            text(title).size(13.5).color(p.text_primary),
            text(subtitle.to_owned()).size(13.0).color(p.text_muted),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_direction_identifies_indonesian_and_english_phrases() {
        assert_eq!(
            detect_direction_from_text("tolong perbaiki masalah ini"),
            Some(Direction::IdEn)
        );
        assert_eq!(
            detect_direction_from_text("bagaimana cara memastikan deploy berhasil"),
            Some(Direction::IdEn)
        );
        assert_eq!(
            detect_direction_from_text("please ensure every test remains passing"),
            Some(Direction::EnId)
        );
        assert_eq!(detect_direction_from_text("hello"), None);
        assert_eq!(detect_direction_from_text(""), None);
    }

    #[test]
    fn extract_save_term_prefers_selection_and_caps_at_240_chars() {
        assert_eq!(
            extract_save_term("the quick brown fox", Some("  brown fox "), 240).as_deref(),
            Some("brown fox")
        );
        assert_eq!(
            extract_save_term("  hello world  ", Some("   "), 240).as_deref(),
            Some("hello world")
        );
        assert_eq!(extract_save_term("   ", None, 240), None);

        let long_input = "a".repeat(300);
        let saved = extract_save_term(&long_input, None, MAX_SAVE_TERM_CHARS).expect("non-empty");
        assert_eq!(saved.chars().count(), 240);
    }

    #[test]
    fn compute_compact_window_height_adjusts_by_148_clamped() {
        assert_eq!(
            compute_compact_window_height(340.0, false, 320.0, 820.0),
            488.0
        );
        assert_eq!(
            compute_compact_window_height(488.0, true, 320.0, 820.0),
            340.0
        );
        assert_eq!(
            compute_compact_window_height(340.0, true, 320.0, 820.0),
            320.0
        );
        assert_eq!(
            compute_compact_window_height(750.0, false, 320.0, 820.0),
            820.0
        );
    }

    #[test]
    fn compute_scroll_fades_hides_top_fade_at_zero_scroll() {
        assert_eq!(compute_scroll_fades(0.0, 0.0, 120.0, 200.0), (false, false));
        assert_eq!(compute_scroll_fades(0.0, 0.0, 420.0, 200.0), (false, true));
        assert_eq!(compute_scroll_fades(2.0, 0.01, 420.0, 200.0), (false, true));
        assert_eq!(compute_scroll_fades(40.0, 0.5, 420.0, 200.0), (true, true));
        assert_eq!(
            compute_scroll_fades(220.0, 0.99, 420.0, 200.0),
            (true, false)
        );
    }

    #[test]
    fn should_track_output_scroll_skips_short_and_loading_outputs() {
        assert!(!should_track_output_scroll(true, &"a".repeat(120)));
        assert!(!should_track_output_scroll(false, ""));
        assert!(!should_track_output_scroll(false, "   "));
        assert!(!should_track_output_scroll(false, "Halo dunia"));
        assert!(should_track_output_scroll(false, "Line one\nLine two"));
        assert!(should_track_output_scroll(false, &"a".repeat(81)));
    }
}
