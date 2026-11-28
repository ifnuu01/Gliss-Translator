//! Reusable Raycast Monochrome UI components for `glossa-native`.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, container, horizontal_space, row, text, tooltip, Row};
use iced::{Element, Length};

use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    circle_icon_button_style, keycap_style, segmented_item_style, segmented_outer_style,
    switch_thumb_style, switch_track_style, tooltip_style, RaycastPalette,
};

/// Renders a 30x16 monochrome toggle switch track with a 12x12 circular thumb.
pub fn monochrome_switch<'a, Message: 'a>(
    p: RaycastPalette,
    checked: bool,
) -> Element<'a, Message> {
    let thumb = container(horizontal_space().width(12))
        .width(12)
        .height(12)
        .style(switch_thumb_style(p, checked));

    let track_row = if checked {
        row![horizontal_space().width(Length::Fill), thumb]
    } else {
        row![thumb, horizontal_space().width(Length::Fill)]
    }
    .align_y(Vertical::Center);

    container(track_row)
        .width(30)
        .height(16)
        .padding([1, 2])
        .align_y(Vertical::Center)
        .style(switch_track_style(p, checked))
        .into()
}

/// Renders a capsule segmented control (such as `[ Casual | Formal ]`).
pub fn segmented_pill<'a, T, Message, F>(
    p: RaycastPalette,
    options: &'a [(T, &'a str)],
    current: T,
    on_select: F,
) -> Element<'a, Message>
where
    T: Copy + PartialEq + 'a,
    Message: Clone + 'a,
    F: Fn(T) -> Message + 'a,
{
    let mut items = Row::new().spacing(2).align_y(Vertical::Center);
    for (value, label) in options {
        let active = *value == current;
        items = items.push(
            button(
                container(text(*label).size(12))
                    .height(Length::Fill)
                    .padding([0, 10])
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Center),
            )
            .height(22)
            .padding(0)
            .style(segmented_item_style(p, active))
            .on_press(on_select(*value)),
        );
    }

    container(items)
        .height(28)
        .padding(2)
        .align_y(Vertical::Center)
        .style(segmented_outer_style(p))
        .into()
}

/// Renders a monochrome keyboard shortcut keycap badge.
pub fn keycap<'a, Message: 'a>(p: RaycastPalette, label: &'a str) -> Element<'a, Message> {
    container(text(label).size(11).color(p.text_muted))
        .height(18)
        .padding([0, 6])
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(keycap_style(p))
        .into()
}

/// Renders a monochrome Return (`ReturnArrow`) keyboard shortcut keycap badge.
pub fn return_keycap<'a, Message: 'a>(p: RaycastPalette) -> Element<'a, Message> {
    container(tinted_svg(IconKind::ReturnArrow, 10.5, p.text_muted))
        .height(18)
        .padding([0, 6])
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .style(keycap_style(p))
        .into()
}

/// Renders a 30x30 circular icon button wrapped in a styled monochrome tooltip.
pub fn circle_icon_button<'a, Message: Clone + 'a>(
    p: RaycastPalette,
    icon: IconKind,
    icon_size: f32,
    active: bool,
    tooltip_label: &'a str,
    tooltip_pos: tooltip::Position,
    on_press: Message,
) -> Element<'a, Message> {
    circle_icon_button_sized(
        p,
        30.0,
        icon,
        icon_size,
        active,
        tooltip_label,
        tooltip_pos,
        on_press,
    )
}

/// Renders a circular icon button of explicit diameter wrapped in a monochrome tooltip.
#[allow(clippy::too_many_arguments)]
pub fn circle_icon_button_sized<'a, Message: Clone + 'a>(
    p: RaycastPalette,
    diameter: f32,
    icon: IconKind,
    icon_size: f32,
    active: bool,
    tooltip_label: &'a str,
    tooltip_pos: tooltip::Position,
    on_press: Message,
) -> Element<'a, Message> {
    let icon_color = if active { p.text_primary } else { p.text_muted };
    let btn = button(
        container(tinted_svg(icon, icon_size, icon_color))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .width(diameter)
    .height(diameter)
    .padding(0)
    .style(circle_icon_button_style(p, active))
    .on_press(on_press);

    tooltip(
        btn,
        container(text(tooltip_label).size(11.5).color(p.text_primary))
            .padding([4, 9])
            .style(tooltip_style(p)),
        tooltip_pos,
    )
    .gap(6)
    .into()
}
