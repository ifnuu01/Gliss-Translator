//! Raycast Monochrome Smoked Glass (Dark) & Daylight Glass (Light) design tokens and widget styles.

use std::f32::consts::PI;

use iced::gradient::Linear;
use iced::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, scrollable, text_editor, text_input};
use iced::{Background, Border, Color, Gradient, Radians, Shadow, Theme, Vector};

use gliss_core::config::ThemeMode;

/// Constructs an opaque `iced::Color` from 8-bit RGB channels.
pub const fn rgb8(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

/// Complete monochrome token palette mirroring `src/styles/app.css`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaycastPalette {
    pub mode: ThemeMode,
    pub win_bg_top: Color,
    pub win_bg_mid: Color,
    pub win_bg_bottom: Color,
    pub win_border: Color,
    pub pane_bg: Color,
    pub pane_border: Color,
    pub divider: Color,
    pub arrow_disc: Color,
    pub lang_pill_bg: Color,
    pub lang_pill_text: Color,
    pub text_primary: Color,
    pub text_source: Color,
    pub text_muted: Color,
    pub row_hover: Color,
    pub row_active: Color,
    pub capsule_bg: Color,
    pub interactive_rim: Color,
    pub keycap_bg: Color,
    pub error_bg: Color,
    pub error_border: Color,
    pub error_text: Color,
    pub focus_rim: Color,
}

pub const DARK_PALETTE: RaycastPalette = RaycastPalette {
    mode: ThemeMode::Dark,
    win_bg_top: rgb8(0x25, 0x25, 0x25),
    win_bg_mid: rgb8(0x19, 0x19, 0x19),
    win_bg_bottom: rgb8(0x14, 0x14, 0x14),
    win_border: rgb8(0x38, 0x38, 0x38),
    pane_bg: rgb8(0x21, 0x21, 0x21),
    pane_border: rgb8(0x30, 0x30, 0x30),
    divider: rgb8(0x2B, 0x2B, 0x2B),
    arrow_disc: rgb8(0x25, 0x25, 0x25),
    lang_pill_bg: rgb8(0x3B, 0x3B, 0x3B),
    lang_pill_text: rgb8(0xE5, 0xE5, 0xE5),
    text_primary: rgb8(0xF5, 0xF5, 0xF5),
    text_source: rgb8(0xDC, 0xDC, 0xDC),
    text_muted: rgb8(0x9E, 0x9E, 0x9E),
    row_hover: rgb8(0x28, 0x28, 0x28),
    row_active: rgb8(0x30, 0x30, 0x30),
    capsule_bg: rgb8(0x1F, 0x1F, 0x1F),
    interactive_rim: rgb8(0x5A, 0x5A, 0x5A),
    keycap_bg: rgb8(0x2A, 0x2A, 0x2A),
    error_bg: rgb8(0x29, 0x16, 0x16),
    error_border: rgb8(0xF8, 0x71, 0x71),
    error_text: rgb8(0xFC, 0xA5, 0xA5),
    focus_rim: rgb8(0x78, 0x78, 0x78),
};

pub const LIGHT_PALETTE: RaycastPalette = RaycastPalette {
    mode: ThemeMode::Light,
    win_bg_top: rgb8(0xFF, 0xFF, 0xFF),
    win_bg_mid: rgb8(0xFA, 0xFA, 0xFB),
    win_bg_bottom: rgb8(0xF5, 0xF5, 0xF7),
    win_border: rgb8(0xD8, 0xD8, 0xDD),
    pane_bg: rgb8(0xFF, 0xFF, 0xFF),
    pane_border: rgb8(0xE4, 0xE4, 0xE8),
    divider: rgb8(0xE5, 0xE5, 0xEA),
    arrow_disc: rgb8(0xFF, 0xFF, 0xFF),
    lang_pill_bg: rgb8(0xEA, 0xEA, 0xEA),
    lang_pill_text: rgb8(0x26, 0x26, 0x26),
    text_primary: rgb8(0x17, 0x17, 0x17),
    text_source: rgb8(0x2E, 0x2E, 0x2E),
    text_muted: rgb8(0x59, 0x59, 0x59),
    row_hover: rgb8(0xEF, 0xEF, 0xF2),
    row_active: rgb8(0xE6, 0xE6, 0xEA),
    capsule_bg: rgb8(0xF5, 0xF5, 0xF7),
    interactive_rim: rgb8(0x8A, 0x8A, 0x90),
    keycap_bg: rgb8(0xEE, 0xEE, 0xF1),
    error_bg: rgb8(0xFE, 0xF2, 0xF2),
    error_border: rgb8(0xDC, 0x26, 0x26),
    error_text: rgb8(0x99, 0x1B, 0x1B),
    focus_rim: rgb8(0x88, 0x88, 0x90),
};

pub const fn palette_for(mode: ThemeMode) -> RaycastPalette {
    match mode {
        ThemeMode::Dark => DARK_PALETTE,
        ThemeMode::Light => LIGHT_PALETTE,
    }
}

pub fn window_shell_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.win_bg_mid)),
        border: Border {
            color: p.win_border,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn header_surface_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let bg = if p.mode == ThemeMode::Dark {
            rgb8(0x21, 0x21, 0x21)
        } else {
            rgb8(0xFF, 0xFF, 0xFF)
        };
        container::Style {
            text_color: Some(p.text_primary),
            background: Some(Background::Color(bg)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: iced::border::Radius {
                    top_left: 8.0,
                    top_right: 8.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn split_pane_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.pane_bg)),
        border: Border {
            color: p.pane_border,
            width: 1.0,
            radius: 14.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn divider_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(p.divider)),
        ..container::Style::default()
    }
}

pub fn footer_surface_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.win_bg_bottom)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: iced::border::Radius {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 8.0,
                bottom_left: 8.0,
            },
        },
        shadow: Shadow::default(),
    }
}

pub fn capsule_bar_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.capsule_bg)),
        border: Border {
            color: p.interactive_rim,
            width: 1.0,
            radius: 999.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn keycap_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_muted),
        background: Some(Background::Color(p.keycap_bg)),
        border: Border {
            color: p.divider,
            width: 1.0,
            radius: 5.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn card_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.capsule_bg)),
        border: Border {
            color: p.pane_border,
            width: 1.0,
            radius: 10.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn error_card_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.error_text),
        background: Some(Background::Color(p.error_bg)),
        border: Border {
            color: p.error_border,
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn pill_button_style(
    p: RaycastPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let base_bg = if active { p.lang_pill_bg } else { p.capsule_bg };
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => p.row_active,
            _ => base_bg,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: if active {
                    p.focus_rim
                } else {
                    p.interactive_rim
                },
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn lang_pill_button_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => p.row_active,
            _ => p.lang_pill_bg,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.lang_pill_text,
            border: Border {
                color: p.pane_border,
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn tooltip_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.lang_pill_bg)),
        border: Border {
            color: p.interactive_rim,
            width: 1.0,
            radius: 6.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn switch_track_style(p: RaycastPalette, checked: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let (bg, border_color) = if checked {
            (p.lang_pill_bg, p.interactive_rim)
        } else if p.mode == ThemeMode::Dark {
            (rgb8(0x2A, 0x2A, 0x2A), rgb8(0x3D, 0x3D, 0x3D))
        } else {
            (rgb8(0xE8, 0xE8, 0xEC), rgb8(0xD4, 0xD4, 0xDA))
        };
        container::Style {
            text_color: None,
            background: Some(Background::Color(bg)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn switch_thumb_style(p: RaycastPalette, checked: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: None,
        background: Some(Background::Color(if checked {
            p.text_primary
        } else {
            p.text_muted
        })),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 999.0.into(),
        },
        shadow: if checked {
            Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                offset: Vector::new(0.0, 1.0),
                blur_radius: 2.0,
            }
        } else {
            Shadow::default()
        },
    }
}

pub fn segmented_outer_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.capsule_bg)),
        border: Border {
            color: p.interactive_rim,
            width: 1.0,
            radius: 999.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn segmented_item_style(
    p: RaycastPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if active {
            Some(Background::Color(p.lang_pill_bg))
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(Background::Color(p.row_hover))
        } else {
            None
        };
        button::Style {
            background: bg,
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn tech_safe_capsule_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => p.row_hover,
            _ => p.capsule_bg,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.text_primary,
            border: Border {
                color: p.interactive_rim,
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn skeleton_bar_style(p: RaycastPalette, alpha: f32) -> impl Fn(&Theme) -> container::Style {
    let t = ((alpha - 0.03) / 0.27).clamp(0.0, 1.0);
    move |_theme| {
        let color = if p.mode == ThemeMode::Dark {
            let c = (0x28 as f32 + t * (0x42 - 0x28) as f32).round() as u8;
            rgb8(c, c, c)
        } else {
            let c = (0xEE as f32 - t * (0xEE - 0xDC) as f32).round() as u8;
            rgb8(c, c, c)
        };
        container::Style {
            text_color: None,
            background: Some(Background::Color(color)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn icon_box_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.lang_pill_bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn scroll_fade_style(p: RaycastPalette, from_top: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let solid = if p.mode == ThemeMode::Dark {
            rgb8(0x21, 0x21, 0x21)
        } else {
            rgb8(0xFF, 0xFF, 0xFF)
        };
        let clear = Color { a: 0.0, ..solid };
        let (start_c, end_c) = if from_top {
            (solid, clear)
        } else {
            (clear, solid)
        };
        container::Style {
            text_color: None,
            background: Some(Background::Gradient(Gradient::Linear(
                Linear::new(Radians(PI))
                    .add_stop(0.0, start_c)
                    .add_stop(1.0, end_c),
            ))),
            border: Border::default(),
            shadow: Shadow::default(),
        }
    }
}

pub fn swap_disc_button_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => p.row_active,
            _ => p.arrow_disc,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.text_primary,
            border: Border {
                color: p.interactive_rim,
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn pane_icon_button_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => {
                Some(Background::Color(p.row_hover))
            }
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: p.text_muted,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn elevated_alert_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.error_text),
        background: Some(Background::Color(p.error_bg)),
        border: Border {
            color: if p.mode == ThemeMode::Dark {
                rgb8(0x6E, 0x2B, 0x2B)
            } else {
                p.error_border
            },
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn wordbook_row_container_style(
    p: RaycastPalette,
    selected: bool,
) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(if selected {
            p.row_active
        } else {
            p.win_bg_mid
        })),
        border: Border {
            color: if selected {
                p.pane_border
            } else {
                Color::TRANSPARENT
            },
            width: if selected { 1.0 } else { 0.0 },
            radius: 9.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn hidden_scrollable_style(
    _p: RaycastPalette,
) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |_theme, _status| {
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color: Color::TRANSPARENT,
                border: Border::default(),
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
        }
    }
}

pub fn circle_icon_button_style(
    p: RaycastPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => p.row_active,
            _ if active => p.lang_pill_bg,
            _ => p.capsule_bg,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.text_primary } else { p.text_muted },
            border: Border {
                color: p.interactive_rim,
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn ghost_button_style(p: RaycastPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => {
                Some(Background::Color(p.row_hover))
            }
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: p.text_primary,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 8.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn command_row_button_style(
    p: RaycastPalette,
    selected: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => {
                Some(Background::Color(p.row_hover))
            }
            _ if selected => Some(Background::Color(p.row_hover)),
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: p.text_primary,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 9.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn editor_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style {
    move |_theme, _status| text_editor::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: p.text_muted,
        placeholder: p.text_muted,
        value: p.text_source,
        selection: p.row_active,
    }
}

pub fn input_style(p: RaycastPalette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme, status| text_input::Style {
        background: Background::Color(p.capsule_bg),
        border: Border {
            color: match status {
                text_input::Status::Focused => p.focus_rim,
                _ => p.pane_border,
            },
            width: 1.0,
            radius: 8.0.into(),
        },
        icon: p.text_muted,
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: p.row_active,
    }
}

pub fn borderless_input_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_theme, _status| text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: p.text_muted,
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: p.row_active,
    }
}

pub fn pick_list_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_theme, status| {
        let bg = match status {
            pick_list::Status::Hovered | pick_list::Status::Opened => p.row_active,
            pick_list::Status::Active => p.lang_pill_bg,
        };
        let border_color = match status {
            pick_list::Status::Opened => p.focus_rim,
            _ => p.interactive_rim,
        };
        pick_list::Style {
            text_color: p.text_primary,
            placeholder_color: p.text_muted,
            handle_color: p.text_muted,
            background: Background::Color(bg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 8.0.into(),
            },
        }
    }
}

pub fn pick_list_menu_style(p: RaycastPalette) -> impl Fn(&Theme) -> menu::Style {
    move |_theme| {
        let bg = if p.mode == ThemeMode::Dark {
            rgb8(0x21, 0x21, 0x21)
        } else {
            rgb8(0xFF, 0xFF, 0xFF)
        };
        menu::Style {
            background: Background::Color(bg),
            border: Border {
                color: p.interactive_rim,
                width: 1.0,
                radius: 8.0.into(),
            },
            text_color: p.text_primary,
            selected_text_color: p.text_primary,
            selected_background: Background::Color(p.lang_pill_bg),
        }
    }
}

pub fn modal_scrim_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let scrim = if p.mode == ThemeMode::Dark {
            Color::from_rgba(0.0, 0.0, 0.0, 0.58)
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, 0.32)
        };
        container::Style {
            text_color: None,
            background: Some(Background::Color(scrim)),
            border: Border::default(),
            shadow: Shadow::default(),
        }
    }
}

pub fn modal_card_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.text_primary),
        background: Some(Background::Color(p.win_bg_mid)),
        border: Border {
            color: p.win_border,
            width: 1.0,
            radius: 14.0.into(),
        },
        shadow: Shadow::default(),
    }
}

pub fn danger_pill_button_style(
    p: RaycastPalette,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color, text_color) = match status {
            button::Status::Disabled => (
                Color {
                    a: 0.45,
                    ..p.error_bg
                },
                Color {
                    a: 0.45,
                    ..p.error_border
                },
                Color {
                    a: 0.45,
                    ..p.error_text
                },
            ),
            button::Status::Hovered | button::Status::Pressed => (
                if p.mode == ThemeMode::Dark {
                    rgb8(0x36, 0x1D, 0x1D)
                } else {
                    rgb8(0xFE, 0xE2, 0xE2)
                },
                p.error_border,
                p.error_text,
            ),
            button::Status::Active => (p.error_bg, p.error_border, p.error_text),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

pub fn checkbox_style(p: RaycastPalette) -> impl Fn(&Theme, checkbox::Status) -> checkbox::Style {
    move |_theme, status| {
        let (is_checked, is_hovered, is_disabled) = match status {
            checkbox::Status::Active { is_checked } => (is_checked, false, false),
            checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
            checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
        };

        let check_icon_color = if p.mode == ThemeMode::Dark {
            rgb8(0x0D, 0x0D, 0x0D)
        } else {
            rgb8(0xFF, 0xFF, 0xFF)
        };

        let (bg, border_color, icon_color) = if is_checked {
            (p.text_primary, p.text_primary, check_icon_color)
        } else {
            (
                p.capsule_bg,
                if is_hovered {
                    p.focus_rim
                } else {
                    p.interactive_rim
                },
                Color::TRANSPARENT,
            )
        };

        let alpha = if is_disabled { 0.45 } else { 1.0 };

        checkbox::Style {
            background: Background::Color(Color {
                a: bg.a * alpha,
                ..bg
            }),
            icon_color,
            border: Border {
                color: Color {
                    a: border_color.a * alpha,
                    ..border_color
                },
                width: 1.5,
                radius: 5.0.into(),
            },
            text_color: Some(p.text_primary),
        }
    }
}

pub fn lang_pill_badge_style(p: RaycastPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        text_color: Some(p.lang_pill_text),
        background: Some(Background::Color(p.lang_pill_bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        shadow: Shadow::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_neutral(c: Color) -> bool {
        (c.r - c.g).abs() < 1e-6 && (c.g - c.b).abs() < 1e-6
    }

    fn channel_lum(c: f32) -> f32 {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(c: Color) -> f32 {
        0.2126 * channel_lum(c.r) + 0.7152 * channel_lum(c.g) + 0.0722 * channel_lum(c.b)
    }

    fn contrast_ratio(a: Color, b: Color) -> f32 {
        let l1 = relative_luminance(a);
        let l2 = relative_luminance(b);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn dark_monochrome_tokens_maintain_pure_neutral_rgb_equality() {
        let neutral_colors = [
            DARK_PALETTE.win_bg_top,
            DARK_PALETTE.win_bg_mid,
            DARK_PALETTE.win_bg_bottom,
            DARK_PALETTE.win_border,
            DARK_PALETTE.pane_bg,
            DARK_PALETTE.pane_border,
            DARK_PALETTE.divider,
            DARK_PALETTE.arrow_disc,
            DARK_PALETTE.lang_pill_bg,
            DARK_PALETTE.lang_pill_text,
            DARK_PALETTE.text_primary,
            DARK_PALETTE.text_source,
            DARK_PALETTE.text_muted,
            DARK_PALETTE.row_hover,
            DARK_PALETTE.row_active,
            DARK_PALETTE.capsule_bg,
            DARK_PALETTE.interactive_rim,
            DARK_PALETTE.keycap_bg,
            DARK_PALETTE.focus_rim,
        ];
        for color in neutral_colors {
            assert!(is_neutral(color), "Non-neutral color found: {color:?}");
        }
    }

    #[test]
    fn dark_and_light_text_tokens_satisfy_wcag_aa_contrast() {
        assert!(contrast_ratio(DARK_PALETTE.text_primary, DARK_PALETTE.win_bg_mid) >= 4.5);
        assert!(contrast_ratio(DARK_PALETTE.text_source, DARK_PALETTE.win_bg_mid) >= 4.5);
        assert!(contrast_ratio(DARK_PALETTE.text_muted, DARK_PALETTE.win_bg_mid) >= 4.5);
        assert!(contrast_ratio(DARK_PALETTE.lang_pill_text, DARK_PALETTE.lang_pill_bg) >= 4.5);

        assert!(contrast_ratio(LIGHT_PALETTE.text_primary, LIGHT_PALETTE.win_bg_mid) >= 4.5);
        assert!(contrast_ratio(LIGHT_PALETTE.text_source, LIGHT_PALETTE.win_bg_mid) >= 4.5);
        assert!(contrast_ratio(LIGHT_PALETTE.text_muted, LIGHT_PALETTE.win_bg_mid) >= 4.5);
        assert!(contrast_ratio(LIGHT_PALETTE.lang_pill_text, LIGHT_PALETTE.lang_pill_bg) >= 4.5);
    }

    #[test]
    fn shell_and_surface_tokens_are_fully_opaque() {
        for p in [DARK_PALETTE, LIGHT_PALETTE] {
            for color in [
                p.win_bg_top,
                p.win_bg_mid,
                p.win_bg_bottom,
                p.win_border,
                p.pane_bg,
                p.pane_border,
                p.divider,
                p.arrow_disc,
                p.capsule_bg,
                p.row_hover,
                p.row_active,
                p.keycap_bg,
            ] {
                assert!((color.a - 1.0).abs() < 1e-6, "Non-opaque token: {color:?}");
            }
        }
    }

    #[test]
    fn palette_selector_returns_matching_theme_mode() {
        assert_eq!(palette_for(ThemeMode::Dark).mode, ThemeMode::Dark);
        assert_eq!(palette_for(ThemeMode::Light).mode, ThemeMode::Light);
    }

    #[test]
    fn pick_list_and_checkbox_styles_stay_monochrome_in_dark_and_light() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let p = palette_for(mode);
            let menu_style = pick_list_menu_style(p)(&Theme::Dark);
            assert!(is_neutral(menu_style.text_color));
            assert!(is_neutral(menu_style.selected_text_color));
            if let Background::Color(bg) = menu_style.background {
                assert!(is_neutral(bg));
            }
            if let Background::Color(sel) = menu_style.selected_background {
                assert!(is_neutral(sel));
            }

            let checked =
                checkbox_style(p)(&Theme::Dark, checkbox::Status::Active { is_checked: true });
            assert!(is_neutral(checked.icon_color));
            assert!(is_neutral(checked.border.color));

            let danger = danger_pill_button_style(p)(&Theme::Dark, button::Status::Active);
            assert_eq!(danger.text_color, p.error_text);
            assert_eq!(danger.border.color, p.error_border);
        }
    }
}
