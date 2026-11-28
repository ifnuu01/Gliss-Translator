//! Embedded monochrome vector SVG icons for `glossa-native`.

use iced::widget::svg;

const LOGO_G_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path fill="currentColor" fill-rule="evenodd" clip-rule="evenodd" d="M6.5 3H19.5L16.7 6.2H7.8L5.8 8.5V15.5L7.8 17.8H16.2V13.6H11.6L13.8 10.6H19.5V19.2L17.2 21H6.5L2.8 16.8V7.2L6.5 3Z"/></svg>"#;

const SWAP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6h9M9.5 3.5L12.5 6l-3 2.5M12.5 10.5h-9M6.5 8L3.5 10.5 6.5 13"/></svg>"#;

const PIN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round"><path d="M5.25 2.5h5.5"/><path d="M6.25 2.5v3.4L4.25 8v1h7.5V8l-2-2.1V2.5"/><path d="M8 9v4.5"/></svg>"#;

const PIN_FILLED_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="currentColor"><path d="M5 2a.75.75 0 0 0 0 1.5h.5v2.88L3.72 8.16A.75.75 0 0 0 4.25 9.5h3v4.25a.75.75 0 0 0 1.5 0V9.5h3a.75.75 0 0 0 .53-1.34L10.5 6.38V3.5h.5A.75.75 0 0 0 11 2H5Z"/></svg>"#;

const BOOKMARK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"><path d="M4 2.5h8a1 1 0 011 1v10l-5-3-5 3v-10a1 1 0 011-1z"/></svg>"#;

const WORDBOOK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M3 3.5h10M3 8h10M3 12.5h6"/></svg>"#;

const SETTINGS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2Z"/><path d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z"/></svg>"#;

const MINIMIZE_BAR_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M3.25 8h9.5"/></svg>"#;

const COMPACT_TOGGLE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round"><path d="M3.5 6.25h9"/><path d="M3.5 9.75h5.5"/></svg>"#;

const SPEAKER_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6.2h2.6L9 3.5v9L5.6 9.8H3z"/><path d="M11.2 5.4a3.6 3.6 0 0 1 0 5.2"/><path d="M13 3.7a6 6 0 0 1 0 8.6"/></svg>"#;

const CLOSE_X_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M4 4l8 8M12 4l-8 8"/></svg>"#;

const TRASH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.8 4.2h10.4"/><path d="M6 2.5h4"/><path d="M4.2 4.2l.6 8.5a1 1 0 0 0 1 .9h4.4a1 1 0 0 0 1-.9l.6-8.5"/></svg>"#;

const SEARCH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55" stroke-linecap="round"><circle cx="7" cy="7" r="4.2"/><path d="M10.2 10.2L13.5 13.5"/></svg>"#;

const CHEVRON_LEFT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3.5L5.5 8L10 12.5"/></svg>"#;

const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6L8 10.5L12.5 6"/></svg>"#;

const CHECK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3.2 8.4l3 3.1 6.6-6.8"/></svg>"#;

const ALERT_TRIANGLE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.2L14.2 13H1.8L8 2.2Z"/><path d="M8 6.3v3.2M8 11.4h.01"/></svg>"#;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    LogoG,
    Swap,
    Pin,
    PinFilled,
    Bookmark,
    Wordbook,
    Settings,
    MinimizeBar,
    CompactToggle,
    Speaker,
    CloseX,
    Trash,
    Search,
    ChevronLeft,
    ChevronDown,
    Check,
    AlertTriangle,
}

impl IconKind {
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [IconKind; 17] = [
        Self::LogoG,
        Self::Swap,
        Self::Pin,
        Self::PinFilled,
        Self::Bookmark,
        Self::Wordbook,
        Self::Settings,
        Self::MinimizeBar,
        Self::CompactToggle,
        Self::Speaker,
        Self::CloseX,
        Self::Trash,
        Self::Search,
        Self::ChevronLeft,
        Self::ChevronDown,
        Self::Check,
        Self::AlertTriangle,
    ];

    pub const fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::LogoG => LOGO_G_SVG,
            Self::Swap => SWAP_SVG,
            Self::Pin => PIN_SVG,
            Self::PinFilled => PIN_FILLED_SVG,
            Self::Bookmark => BOOKMARK_SVG,
            Self::Wordbook => WORDBOOK_SVG,
            Self::Settings => SETTINGS_SVG,
            Self::MinimizeBar => MINIMIZE_BAR_SVG,
            Self::CompactToggle => COMPACT_TOGGLE_SVG,
            Self::Speaker => SPEAKER_SVG,
            Self::CloseX => CLOSE_X_SVG,
            Self::Trash => TRASH_SVG,
            Self::Search => SEARCH_SVG,
            Self::ChevronLeft => CHEVRON_LEFT_SVG,
            Self::ChevronDown => CHEVRON_DOWN_SVG,
            Self::Check => CHECK_SVG,
            Self::AlertTriangle => ALERT_TRIANGLE_SVG,
        }
    }

    pub fn handle(self) -> svg::Handle {
        svg::Handle::from_memory(self.svg_bytes())
    }
}

pub fn tinted_svg<'a>(kind: IconKind, size: f32, color: iced::Color) -> svg::Svg<'a> {
    svg(kind.handle())
        .width(size)
        .height(size)
        .style(move |_theme, _status| svg::Style { color: Some(color) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_icons_are_valid_svg_payloads() {
        for kind in IconKind::ALL {
            let text = std::str::from_utf8(kind.svg_bytes()).expect("valid utf8 svg");
            assert!(text.starts_with("<svg "), "{kind:?} missing <svg");
            assert!(text.contains("xmlns=\"http://www.w3.org/2000/svg\""), "{kind:?} missing xmlns");
            assert!(text.contains("viewBox="), "{kind:?} missing viewBox");
            assert!(text.ends_with("</svg>"), "{kind:?} missing </svg>");
            let _ = kind.handle();
        }
    }
}
