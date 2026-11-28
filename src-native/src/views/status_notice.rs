//! Pixel-faithful native `StatusNoticeView` matching `src/views/StatusNoticeView.tsx`.

use iced::alignment::Vertical;
use iced::widget::{column, container, row, text};
use iced::{Element, Length};

use crate::app::{Message, NoticeMode};
use crate::components::keycap;
use crate::icons::{tinted_svg, IconKind};
use crate::theme::{elevated_alert_style, split_pane_style, RaycastPalette};

pub fn view<'a>(
    p: RaycastPalette,
    mode: NoticeMode,
    ocr_error: Option<&'a str>,
) -> Element<'a, Message> {
    let card: Element<'a, Message> = match mode {
        NoticeMode::Ready => container(
            column![
                text("No text selected").size(14.0).color(p.text_primary),
                row![
                    text("Select text in any application and press")
                        .size(13.0)
                        .color(p.text_muted),
                    keycap(p, "Alt+Q"),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
                text("Or start typing directly in Translate.")
                    .size(13.0)
                    .color(p.text_muted),
            ]
            .spacing(6),
        )
        .padding(20)
        .width(Length::Fill)
        .style(split_pane_style(p))
        .into(),
        NoticeMode::Elevated => {
            let mut details = column![
                text("Selection capture is restricted on Administrator windows")
                    .size(13.5)
                    .color(p.error_text),
                text(
                    "Windows blocks automatic clipboard access on elevated apps. Use Snap OCR (Alt+Shift+Q) to capture screen text directly.",
                )
                .size(12.5)
                .color(p.error_text),
            ]
            .spacing(5)
            .width(Length::Fill);

            if let Some(err) = ocr_error {
                details = details.push(text(err).size(12.0).color(p.error_text));
            }

            container(
                row![
                    container(tinted_svg(IconKind::AlertTriangle, 16.0, p.error_text))
                        .padding([2, 0]),
                    details,
                ]
                .spacing(12)
                .align_y(Vertical::Top)
                .width(Length::Fill),
            )
            .padding(16)
            .width(Length::Fill)
            .style(elevated_alert_style(p))
            .into()
        }
    };

    container(card)
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_y(Length::Fill)
        .into()
}
