#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clipboard;
mod components;
mod icons;
mod theme;
mod tts;
mod views;
mod win32_bridge;

use iced::{window, Size};

use app::{
    GlossaNativeApp, COMPACT_HEIGHT_PX, INITIAL_WIDTH_PX, MAX_HEIGHT_PX, MAX_WIDTH_PX,
    MIN_HEIGHT_PX, MIN_WIDTH_PX,
};

fn main() -> iced::Result {
    iced::application(
        GlossaNativeApp::title,
        GlossaNativeApp::update,
        GlossaNativeApp::view,
    )
    .subscription(GlossaNativeApp::subscription)
    .theme(GlossaNativeApp::theme)
    .style(GlossaNativeApp::app_style)
    .window(window::Settings {
        size: Size::new(INITIAL_WIDTH_PX, COMPACT_HEIGHT_PX),
        min_size: Some(Size::new(MIN_WIDTH_PX, MIN_HEIGHT_PX)),
        max_size: Some(Size::new(MAX_WIDTH_PX, MAX_HEIGHT_PX)),
        decorations: false,
        transparent: false,
        resizable: true,
        visible: false,
        exit_on_close_request: false,
        platform_specific: window::settings::PlatformSpecific {
            undecorated_shadow: false,
            ..Default::default()
        },
        ..Default::default()
    })
    .run_with(GlossaNativeApp::bootstrap)
}
