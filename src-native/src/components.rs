//! Reusable Raycast Monochrome UI components for `gliss-native`.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, container, horizontal_space, text, tooltip, Row};
use iced::{Element, Length, Padding};

use crate::icons::{tinted_svg, IconKind};
use crate::theme::{
    circle_icon_button_style, keycap_style, segmented_item_style, segmented_outer_style,
    switch_thumb_style, switch_track_style, tooltip_style, RaycastPalette,
};

pub const SWITCH_ANIM_DURATION_SECS: f32 = 0.15;

/// Cubic ease-out curve in `[0.0, 1.0]`.
pub fn cubic_out(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

/// Tracks a 150ms cubic ease-out thumb glide between `0.0` (off) and `1.0` (on).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitchAnim {
    from: f32,
    to: f32,
    elapsed: f32,
    duration: f32,
}

impl SwitchAnim {
    pub fn new(checked: bool) -> Self {
        let v = if checked { 1.0 } else { 0.0 };
        Self {
            from: v,
            to: v,
            elapsed: SWITCH_ANIM_DURATION_SECS,
            duration: SWITCH_ANIM_DURATION_SECS,
        }
    }

    pub fn set_target(&mut self, checked: bool) {
        let next_to = if checked { 1.0 } else { 0.0 };
        if (self.to - next_to).abs() > f32::EPSILON {
            self.from = self.value();
            self.to = next_to;
            self.elapsed = 0.0;
        }
    }

    pub fn advance(&mut self, dt_secs: f32) -> bool {
        if !self.is_animating() {
            return false;
        }
        self.elapsed = (self.elapsed + dt_secs.max(0.0)).min(self.duration);
        self.is_animating()
    }

    pub fn is_animating(&self) -> bool {
        self.elapsed < self.duration
    }

    pub fn value(&self) -> f32 {
        if self.elapsed >= self.duration || self.duration <= 0.0 {
            return self.to;
        }
        let eased = cubic_out(self.elapsed / self.duration);
        self.from + (self.to - self.from) * eased
    }
}

/// Renders a 30x16 monochrome toggle switch track with an animated 12x12 circular thumb.
pub fn monochrome_switch_animated<'a, Message: 'a>(
    p: RaycastPalette,
    progress: f32,
) -> Element<'a, Message> {
    let t = progress.clamp(0.0, 1.0);
    let thumb_on = t >= 0.5;
    let thumb = container(horizontal_space().width(12))
        .width(12)
        .height(12)
        .style(switch_thumb_style(p, thumb_on));

    container(thumb)
        .width(30)
        .height(16)
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 2.0 + t * 14.0,
        })
        .align_y(Vertical::Center)
        .style(switch_track_style(p, thumb_on))
        .into()
}

/// Renders a 30x16 monochrome toggle switch track with a 12x12 circular thumb.
#[allow(
    dead_code,
    reason = "non-animated convenience wrapper retained for native UI components"
)]
pub fn monochrome_switch<'a, Message: 'a>(
    p: RaycastPalette,
    checked: bool,
) -> Element<'a, Message> {
    monochrome_switch_animated(p, if checked { 1.0 } else { 0.0 })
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
#[allow(
    clippy::too_many_arguments,
    reason = "UI builder helper accepting distinct Iced widget styling, tooltip, and callback parameters"
)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_anim_interpolates_cubic_ease_out_and_settles() {
        let mut anim = SwitchAnim::new(false);
        assert!(!anim.is_animating());
        assert_eq!(anim.value(), 0.0);

        anim.set_target(true);
        assert!(anim.is_animating());
        assert_eq!(anim.value(), 0.0);

        assert!(anim.advance(0.075));
        let mid = anim.value();
        assert!(
            mid > 0.8 && mid < 0.95,
            "expected cubic ease-out midpoint, got {mid}"
        );

        assert!(!anim.advance(0.10));
        assert!(!anim.is_animating());
        assert_eq!(anim.value(), 1.0);
    }

    #[test]
    fn switch_anim_reverses_smoothly_mid_flight() {
        let mut anim = SwitchAnim::new(false);
        anim.set_target(true);
        let _ = anim.advance(0.075);
        let mid = anim.value();
        anim.set_target(false);
        assert!(anim.is_animating());
        assert!((anim.value() - mid).abs() < 1e-6);
        let _ = anim.advance(0.20);
        assert!(!anim.is_animating());
        assert_eq!(anim.value(), 0.0);
    }

    #[test]
    fn monochrome_switch_delegates_to_animated_helper() {
        let p = crate::theme::DARK_PALETTE;
        let _off: Element<'static, ()> = monochrome_switch(p, false);
        let _on: Element<'static, ()> = monochrome_switch(p, true);
    }
}
