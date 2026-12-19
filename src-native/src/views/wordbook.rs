//! Pixel-faithful native `WordbookView` matching `src/views/WordbookView.tsx`.

use std::collections::BTreeSet;

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, checkbox, column, container, horizontal_space, mouse_area, row, scrollable, stack,
    text, text_input, vertical_space, Column, Row,
};
use iced::{Element, Length, Padding};

use gliss_core::ipc::{DateBucket, WordEntry, WordbookFilter};

use crate::app::{ActiveView, Message, COMPACT_HEIGHT_PX, EXPANDED_HEIGHT_PX};
use crate::components::keycap;
use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    borderless_input_style, card_style, checkbox_style, command_row_button_style,
    danger_pill_button_style, divider_style, error_card_style, ghost_button_style,
    hidden_scrollable_style, lang_pill_badge_style, modal_card_style, modal_scrim_style,
    pane_icon_button_style, pill_button_style, skeleton_bar_style, split_pane_style,
    wordbook_row_container_style, RaycastPalette,
};
use crate::views::translate::{shimmer_alpha, OutputScrollMetrics};

pub const WORDBOOK_PAGE_SIZE: usize = 25;
pub const WORDBOOK_SEARCH_DEBOUNCE_MS: u64 = 120;
pub const INFINITE_SCROLL_THRESHOLD_PX: f32 = 140.0;
pub const DATE_BUCKET_ORDER: [DateBucket; 3] = [
    DateBucket::Today,
    DateBucket::Yesterday,
    DateBucket::Earlier,
];

pub const WORDBOOK_FILTER_OPTIONS: [(WordbookFilter, &str); 2] = [
    (WordbookFilter::All, "All"),
    (WordbookFilter::Today, "Today"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteConfirmTarget {
    Single { id: i64, term: String },
    Bulk { ids: Vec<i64> },
}

pub struct WordbookViewProps<'a> {
    pub query: &'a str,
    pub filter: WordbookFilter,
    pub items: &'a [WordEntry],
    pub has_more: bool,
    pub loading: bool,
    pub loading_more: bool,
    pub shimmer_phase: f32,
    pub error_message: Option<&'a str>,
    pub select_mode: bool,
    pub selected_ids: &'a BTreeSet<i64>,
    pub is_bulk_deleting: bool,
}

/// Appends `incoming` entries into `existing` while deduplicating by `entry.id`.
/// Returns the number of newly appended items.
pub fn dedup_append_entries(existing: &mut Vec<WordEntry>, incoming: Vec<WordEntry>) -> usize {
    let mut seen: BTreeSet<i64> = existing.iter().map(|entry| entry.id).collect();
    let mut appended = 0usize;
    for entry in incoming {
        if seen.insert(entry.id) {
            existing.push(entry);
            appended += 1;
        }
    }
    appended
}

/// Returns `true` when `WordbookView` needs `on_scroll` events to trigger infinite pagination.
/// When `false`, scrolling stays completely inside Iced/GPU with zero `view()` rebuilds.
pub fn should_attach_wordbook_scroll_listener(
    has_more: bool,
    loading: bool,
    loading_more: bool,
) -> bool {
    has_more && !loading && !loading_more
}

/// Returns `true` when infinite scroll should request the next 25-item page.
pub fn should_trigger_infinite_scroll(
    has_more: bool,
    loading: bool,
    loading_more: bool,
    metrics: OutputScrollMetrics,
) -> bool {
    if !has_more || loading || loading_more {
        return false;
    }
    if metrics.content_height <= metrics.viewport_height || metrics.viewport_height <= 0.0 {
        return false;
    }
    let remaining = metrics.content_height - metrics.viewport_height - metrics.abs_y;
    remaining <= INFINITE_SCROLL_THRESHOLD_PX || metrics.rel_y >= 0.85
}

/// Computes smart window height when transitioning between views:
/// - Entering `Wordbook` or `Settings` while height `< EXPANDED_HEIGHT_PX` expands to `488px`.
/// - Returning to `Translate` with `compact_mode == true` restores `340px`.
pub fn compute_view_window_height(
    target_view: ActiveView,
    current_height: f32,
    compact_mode: bool,
    min_h: f32,
    max_h: f32,
) -> Option<f32> {
    match target_view {
        ActiveView::Wordbook | ActiveView::Settings => {
            if current_height < EXPANDED_HEIGHT_PX {
                Some(EXPANDED_HEIGHT_PX.clamp(min_h, max_h))
            } else {
                None
            }
        }
        ActiveView::Translate => {
            if compact_mode && (current_height - COMPACT_HEIGHT_PX).abs() > 0.5 {
                Some(COMPACT_HEIGHT_PX.clamp(min_h, max_h))
            } else {
                None
            }
        }
        ActiveView::StatusNotice(_) => None,
    }
}

fn bucket_title(bucket: DateBucket) -> &'static str {
    match bucket {
        DateBucket::Today => "Today",
        DateBucket::Yesterday => "Yesterday",
        DateBucket::Earlier => "Earlier",
    }
}

fn group_entries_by_bucket(items: &[WordEntry]) -> Vec<(DateBucket, Vec<&WordEntry>)> {
    let mut today = Vec::new();
    let mut yesterday = Vec::new();
    let mut earlier = Vec::new();

    for entry in items {
        match entry.group {
            DateBucket::Today => today.push(entry),
            DateBucket::Yesterday => yesterday.push(entry),
            DateBucket::Earlier => earlier.push(entry),
        }
    }

    let mut grouped = Vec::new();
    for (bucket, bucket_items) in [
        (DATE_BUCKET_ORDER[0], today),
        (DATE_BUCKET_ORDER[1], yesterday),
        (DATE_BUCKET_ORDER[2], earlier),
    ] {
        if !bucket_items.is_empty() {
            grouped.push((bucket, bucket_items));
        }
    }
    grouped
}

fn skeleton_card<'a>(p: RaycastPalette, shimmer_phase: f32, index: usize) -> Element<'a, Message> {
    let a0 = shimmer_alpha(shimmer_phase, index);
    let a1 = shimmer_alpha(shimmer_phase, index + 1);
    let a2 = shimmer_alpha(shimmer_phase, index + 2);

    container(
        column![
            row![
                container(horizontal_space().width(Length::Fill))
                    .width(112)
                    .height(10)
                    .style(skeleton_bar_style(p, a0)),
                container(horizontal_space().width(Length::Fill))
                    .width(56)
                    .height(10)
                    .style(skeleton_bar_style(p, a1)),
            ]
            .spacing(8),
            row![
                container(horizontal_space().width(Length::Fill))
                    .width(Length::FillPortion(11))
                    .height(10)
                    .style(skeleton_bar_style(p, a1)),
                horizontal_space().width(Length::FillPortion(1)),
            ]
            .width(Length::Fill),
            row![
                container(horizontal_space().width(Length::Fill))
                    .width(Length::FillPortion(2))
                    .height(10)
                    .style(skeleton_bar_style(p, a2)),
                horizontal_space().width(Length::FillPortion(1)),
            ]
            .width(Length::Fill),
        ]
        .spacing(8),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(card_style(p))
    .into()
}

pub fn view<'a>(p: RaycastPalette, props: WordbookViewProps<'a>) -> Element<'a, Message> {
    let has_active_filter = !props.query.trim().is_empty() || props.filter == WordbookFilter::Today;

    // 1. Full-width borderless search bar directly under the header divider.
    let search_input = text_input("Search saved words...", props.query)
        .size(14.0)
        .padding(0)
        .width(Length::Fill)
        .style(borderless_input_style(p))
        .on_input(Message::WordbookSearchChanged);

    let mut search_row = row![
        tinted_svg(IconKind::Search, 14.0, p.text_muted),
        search_input,
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .width(Length::Fill);

    if !props.query.is_empty() {
        search_row = search_row.push(
            button(keycap(p, "Clear"))
                .padding(0)
                .style(ghost_button_style(p))
                .on_press(Message::WordbookSearchChanged(String::new())),
        );
    }

    let search_bar = container(search_row).padding([9, 18]).width(Length::Fill);

    let mut root = Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(search_bar)
        .push(hairline_divider(p));

    // 2. Multi-select bulk action bar shown only when select_mode is active.
    if props.select_mode {
        let selected_count = props.selected_ids.len();
        let mut select_all_btn = button(
            container(text("Select All").size(12))
                .height(Length::Fill)
                .padding([0, 11])
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .height(28)
        .padding(0)
        .style(pill_button_style(p, false));
        if !props.items.is_empty() {
            select_all_btn = select_all_btn.on_press(Message::WordbookSelectAll);
        }

        let mut left_bulk = Row::new()
            .spacing(8)
            .align_y(Vertical::Center)
            .push(select_all_btn);

        if selected_count > 0 {
            left_bulk = left_bulk.push(
                button(
                    container(text("Clear").size(12))
                        .height(Length::Fill)
                        .padding([0, 11])
                        .align_x(Horizontal::Center)
                        .align_y(Vertical::Center),
                )
                .height(28)
                .padding(0)
                .style(pill_button_style(p, false))
                .on_press(Message::WordbookClearSelection),
            );
        }

        left_bulk = left_bulk.push(
            text(format!("{selected_count} selected"))
                .size(12.0)
                .color(p.text_muted),
        );

        let mut delete_selected_btn = button(
            container(text("Delete Selected").size(12))
                .height(Length::Fill)
                .padding([0, 11])
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .height(28)
        .padding(0)
        .style(danger_pill_button_style(p));
        if selected_count > 0 && !props.is_bulk_deleting {
            delete_selected_btn = delete_selected_btn.on_press(Message::WordbookPromptBulkDelete);
        }

        let done_btn = button(
            container(text("Done").size(12))
                .height(Length::Fill)
                .padding([0, 11])
                .align_x(Horizontal::Center)
                .align_y(Vertical::Center),
        )
        .height(28)
        .padding(0)
        .style(pill_button_style(p, false))
        .on_press(Message::WordbookToggleSelectMode);

        let bulk_bar = container(
            row![
                left_bulk,
                horizontal_space().width(Length::Fill),
                row![delete_selected_btn, done_btn]
                    .spacing(6)
                    .align_y(Vertical::Center),
            ]
            .align_y(Vertical::Center)
            .width(Length::Fill),
        )
        .padding([7, 18])
        .width(Length::Fill);

        root = root.push(bulk_bar).push(hairline_divider(p));
    }

    // 3. Optional error alert banner.
    if let Some(err) = props.error_message {
        root = root.push(
            container(
                container(text(err).size(12.0).color(p.error_text))
                    .padding([8, 12])
                    .width(Length::Fill)
                    .style(error_card_style(p)),
            )
            .padding(Padding {
                top: 10.0,
                right: 16.0,
                bottom: 0.0,
                left: 16.0,
            })
            .width(Length::Fill),
        );
    }

    // 4. Main scrollable list body with initial skeletons, grouped rows, empty state, and bottom infinite-scroll skeletons.
    let list_content: Element<'a, Message> = if props.items.is_empty() {
        if props.loading {
            column![
                skeleton_card(p, props.shimmer_phase, 0),
                skeleton_card(p, props.shimmer_phase, 1),
                skeleton_card(p, props.shimmer_phase, 2),
            ]
            .spacing(8)
            .padding([4, 0])
            .width(Length::Fill)
            .into()
        } else {
            let subtitle = if has_active_filter {
                "Try a different keyword or view all saved words."
            } else {
                "Save translations from Translate to build your personal wordbook."
            };
            let mut empty_col = column![
                text("No matching words").size(13.5).color(p.text_primary),
                text(subtitle).size(12.0).color(p.text_muted),
            ]
            .spacing(6)
            .align_x(Horizontal::Center);

            if has_active_filter {
                empty_col = empty_col.push(
                    container(
                        button(
                            container(text("Show All Words").size(12.0).color(p.text_primary))
                                .height(Length::Fill)
                                .padding([0, 14])
                                .align_x(Horizontal::Center)
                                .align_y(Vertical::Center),
                        )
                        .height(28)
                        .padding(0)
                        .style(pill_button_style(p, false))
                        .on_press(Message::WordbookResetFilters),
                    )
                    .padding(Padding {
                        top: 6.0,
                        right: 0.0,
                        bottom: 0.0,
                        left: 0.0,
                    }),
                );
            }

            container(empty_col)
                .padding(24)
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .style(split_pane_style(p))
                .into()
        }
    } else {
        let grouped = group_entries_by_bucket(props.items);
        let mut sections_col = Column::new().spacing(10).width(Length::Fill);

        for (bucket, bucket_entries) in grouped {
            let bucket_name = bucket_title(bucket);
            let mut section_rows = Column::new().spacing(3).width(Length::Fill);

            for entry in bucket_entries {
                section_rows = section_rows.push(wordbook_entry_row(
                    p,
                    entry,
                    bucket_name,
                    props.select_mode,
                    props.selected_ids.contains(&entry.id),
                ));
            }

            let section = column![
                container(text(bucket_name).size(11.5).color(p.text_muted)).padding([0, 10]),
                section_rows,
            ]
            .spacing(4)
            .width(Length::Fill);

            sections_col = sections_col.push(section);
        }

        if props.loading_more {
            sections_col = sections_col.push(
                column![
                    skeleton_card(p, props.shimmer_phase, 0),
                    skeleton_card(p, props.shimmer_phase, 1),
                ]
                .spacing(8)
                .padding(Padding {
                    top: 4.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                })
                .width(Length::Fill),
            );
        }

        sections_col.into()
    };

    let mut list_scrollable = scrollable(
        container(list_content)
            .padding([10, 14])
            .width(Length::Fill),
    )
    .direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new().width(0).scroller_width(0),
    ))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(hidden_scrollable_style(p));

    if should_attach_wordbook_scroll_listener(props.has_more, props.loading, props.loading_more) {
        list_scrollable = list_scrollable
            .on_scroll(|vp| Message::WordbookScrolled(OutputScrollMetrics::from_viewport(vp)));
    }

    root.push(list_scrollable).into()
}

fn wordbook_entry_row<'a>(
    p: RaycastPalette,
    entry: &'a WordEntry,
    bucket_name: &'static str,
    select_mode: bool,
    is_checked: bool,
) -> Element<'a, Message> {
    let mut title_row = Row::new()
        .spacing(8)
        .align_y(Vertical::Center)
        .push(text(&entry.term).size(14.5).color(p.text_primary));

    if !entry.phonetic.trim().is_empty() {
        title_row = title_row.push(text(&entry.phonetic).size(12.0).color(p.text_muted));
    }

    if !entry.pos.trim().is_empty() {
        title_row = title_row.push(
            container(text(&entry.pos).size(11.5).color(p.lang_pill_text))
                .padding([2, 8])
                .style(lang_pill_badge_style(p)),
        );
    }

    let text_block = column![
        title_row,
        text(&entry.meaning).size(13.5).color(p.text_muted),
    ]
    .spacing(4)
    .width(Length::Fill);

    let mut right_actions = Row::new().spacing(4).align_y(Vertical::Center);
    let date_label = entry.date_label.trim();
    if !date_label.is_empty() && date_label != bucket_name {
        right_actions = right_actions.push(
            container(text(date_label).size(12.0).color(p.text_muted)).padding(Padding {
                top: 0.0,
                right: 4.0,
                bottom: 0.0,
                left: 0.0,
            }),
        );
    }

    let pronounce_btn = button(
        container(tinted_svg(IconKind::Speaker, 14.0, p.text_muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(28)
    .height(28)
    .padding(0)
    .style(pane_icon_button_style(p))
    .on_press(Message::WordbookSpeakTerm(entry.term.clone()));

    let trash_btn = button(
        container(tinted_svg(IconKind::Trash, 13.5, p.text_muted))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(28)
    .height(28)
    .padding(0)
    .style(pane_icon_button_style(p))
    .on_press(Message::WordbookPromptSingleDelete {
        id: entry.id,
        term: entry.term.clone(),
    });

    right_actions = right_actions.push(pronounce_btn).push(trash_btn);

    let mut row_content = Row::new()
        .spacing(12)
        .align_y(Vertical::Top)
        .width(Length::Fill);

    if select_mode {
        let entry_id = entry.id;
        row_content = row_content.push(
            container(
                checkbox("", is_checked)
                    .size(16)
                    .spacing(0)
                    .style(checkbox_style(p))
                    .on_toggle(move |_| Message::WordbookToggleSelectRow(entry_id)),
            )
            .padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            }),
        );
        let text_select_btn = button(text_block)
            .padding(0)
            .width(Length::Fill)
            .style(command_row_button_style(p, false))
            .on_press(Message::WordbookToggleSelectRow(entry_id));
        row_content = row_content.push(text_select_btn).push(right_actions);
    } else {
        row_content = row_content.push(text_block).push(right_actions);
    }

    container(row_content)
        .padding([9, 12])
        .width(Length::Fill)
        .style(wordbook_row_container_style(p, select_mode && is_checked))
        .into()
}

pub fn view_delete_modal<'a>(
    p: RaycastPalette,
    target: &'a DeleteConfirmTarget,
) -> Element<'a, Message> {
    let (title, description) = match target {
        DeleteConfirmTarget::Single { term, .. } => (
            format!("Delete \"{term}\"?"),
            format!("\"{term}\" will be permanently removed from your wordbook."),
        ),
        DeleteConfirmTarget::Bulk { ids } => {
            let count = ids.len();
            let noun = if count == 1 { "word" } else { "words" };
            (
                format!("Delete {count} saved {noun}?"),
                format!("{count} selected {noun} will be permanently removed from your wordbook."),
            )
        }
    };

    let cancel_btn = button(
        container(
            row![text("Cancel").size(12), keycap(p, "Esc")]
                .spacing(6)
                .align_y(Vertical::Center),
        )
        .height(Length::Fill)
        .padding([0, 11])
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center),
    )
    .height(28)
    .padding(0)
    .style(pill_button_style(p, false))
    .on_press(Message::WordbookCancelDelete);

    let delete_btn = button(
        container(text("Delete").size(12))
            .height(Length::Fill)
            .padding([0, 12])
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .height(28)
    .padding(0)
    .style(danger_pill_button_style(p))
    .on_press(Message::WordbookConfirmDelete);

    let backdrop = mouse_area(
        container(horizontal_space().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(modal_scrim_style(p)),
    )
    .on_press(Message::WordbookCancelDelete);

    let card = mouse_area(
        container(
            column![
                text(title).size(14.5).color(p.text_primary),
                text(description).size(12.5).color(p.text_muted),
                row![
                    horizontal_space().width(Length::Fill),
                    cancel_btn,
                    delete_btn
                ]
                .spacing(8)
                .align_y(Vertical::Center)
                .padding(Padding {
                    top: 4.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 0.0,
                }),
            ]
            .spacing(8)
            .width(Length::Fill),
        )
        .width(340)
        .padding(18)
        .style(modal_card_style(p)),
    )
    .on_press(Message::Noop);

    let centered_card = container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(16)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center);

    stack![backdrop, centered_card]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn hairline_divider<'a>(p: RaycastPalette) -> Element<'a, Message> {
    container(vertical_space().height(1))
        .width(Length::Fill)
        .height(1)
        .style(divider_style(p))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: i64, term: &str, group: DateBucket) -> WordEntry {
        WordEntry {
            id,
            term: term.to_owned(),
            phonetic: String::new(),
            pos: "noun".to_owned(),
            meaning: format!("meaning-{term}"),
            group,
            date_label: "Today".to_owned(),
            source_lang: "en".to_owned(),
            target_lang: "id".to_owned(),
            review_count: 0,
            ease_level: 0,
            next_review_date: String::new(),
            last_reviewed_epoch: 0,
            example_sentence: String::new(),
            notes: String::new(),
            tags: String::new(),
        }
    }

    #[test]
    fn wordbook_page_size_is_25() {
        assert_eq!(WORDBOOK_PAGE_SIZE, 25);
        assert_eq!(WORDBOOK_SEARCH_DEBOUNCE_MS, 120);
        assert_eq!(INFINITE_SCROLL_THRESHOLD_PX, 140.0);
    }

    #[test]
    fn dedup_append_entries_skips_duplicate_ids_and_preserves_order() {
        let mut items = vec![
            sample_entry(1, "alpha", DateBucket::Today),
            sample_entry(2, "beta", DateBucket::Today),
        ];
        let incoming = vec![
            sample_entry(2, "beta-dup", DateBucket::Today),
            sample_entry(3, "gamma", DateBucket::Yesterday),
            sample_entry(1, "alpha-dup", DateBucket::Today),
            sample_entry(4, "delta", DateBucket::Earlier),
        ];

        let added = dedup_append_entries(&mut items, incoming);
        assert_eq!(added, 2);
        let ids: Vec<i64> = items.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4]);
    }

    #[test]
    fn infinite_scroll_triggers_near_bottom_only_when_idle_and_more_exist() {
        let near_bottom = OutputScrollMetrics {
            abs_y: 780.0,
            rel_y: 0.90,
            content_height: 1200.0,
            viewport_height: 300.0,
        };
        assert!(should_trigger_infinite_scroll(
            true,
            false,
            false,
            near_bottom
        ));
        assert!(!should_trigger_infinite_scroll(
            false,
            false,
            false,
            near_bottom
        ));
        assert!(!should_trigger_infinite_scroll(
            true,
            true,
            false,
            near_bottom
        ));
        assert!(!should_trigger_infinite_scroll(
            true,
            false,
            true,
            near_bottom
        ));

        let mid_scroll = OutputScrollMetrics {
            abs_y: 200.0,
            rel_y: 0.22,
            content_height: 1200.0,
            viewport_height: 300.0,
        };
        assert!(!should_trigger_infinite_scroll(
            true, false, false, mid_scroll
        ));

        let non_overflowing = OutputScrollMetrics {
            abs_y: 0.0,
            rel_y: 0.0,
            content_height: 220.0,
            viewport_height: 300.0,
        };
        assert!(!should_trigger_infinite_scroll(
            true,
            false,
            false,
            non_overflowing
        ));
        assert!(should_attach_wordbook_scroll_listener(true, false, false));
        assert!(!should_attach_wordbook_scroll_listener(false, false, false));
        assert!(!should_attach_wordbook_scroll_listener(true, true, false));
        assert!(!should_attach_wordbook_scroll_listener(true, false, true));
    }

    #[test]
    fn compute_view_window_height_expands_for_wordbook_settings_and_restores_compact() {
        assert_eq!(
            compute_view_window_height(ActiveView::Wordbook, 340.0, true, 320.0, 820.0),
            Some(488.0)
        );
        assert_eq!(
            compute_view_window_height(ActiveView::Settings, 340.0, true, 320.0, 820.0),
            Some(488.0)
        );
        assert_eq!(
            compute_view_window_height(ActiveView::Wordbook, 540.0, false, 320.0, 820.0),
            None
        );
        assert_eq!(
            compute_view_window_height(ActiveView::Translate, 488.0, true, 320.0, 820.0),
            Some(340.0)
        );
        assert_eq!(
            compute_view_window_height(ActiveView::Translate, 488.0, false, 320.0, 820.0),
            None
        );
    }

    #[test]
    fn group_entries_orders_buckets_today_yesterday_earlier() {
        let items = vec![
            sample_entry(1, "old", DateBucket::Earlier),
            sample_entry(2, "now", DateBucket::Today),
            sample_entry(3, "prev", DateBucket::Yesterday),
        ];
        let grouped = group_entries_by_bucket(&items);
        let buckets: Vec<DateBucket> = grouped.into_iter().map(|(b, _)| b).collect();
        assert_eq!(
            buckets,
            vec![
                DateBucket::Today,
                DateBucket::Yesterday,
                DateBucket::Earlier
            ]
        );
    }

    #[test]
    fn delete_confirm_target_tracks_single_and_bulk_states() {
        let single = DeleteConfirmTarget::Single {
            id: 42,
            term: "resilient".to_owned(),
        };
        assert_eq!(
            single,
            DeleteConfirmTarget::Single {
                id: 42,
                term: "resilient".to_owned(),
            }
        );

        let bulk = DeleteConfirmTarget::Bulk {
            ids: vec![10, 11, 12],
        };
        assert!(matches!(bulk, DeleteConfirmTarget::Bulk { ref ids } if ids.len() == 3));
    }
}
