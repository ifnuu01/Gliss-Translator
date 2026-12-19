//! Native Windows shell actors, tray integration, global hotkeys, and selection pipeline.

pub mod bridge;
pub mod hotkeys;
pub mod runtime;
pub mod selection_pipeline;
pub mod tray;

use serde::Serialize;
use windows::Win32::UI::WindowsAndMessaging::WM_USER;

use gliss_core::config::{Direction, EdgeDockConfig, ShortcutConfig};

pub(crate) const MAIN_WINDOW_LABEL: &str = "main";

pub(crate) const EVENT_OPEN_TRANSLATE: &str = "gliss://open-translate";
pub(crate) const EVENT_OPEN_WORDBOOK: &str = "gliss://open-wordbook";
pub(crate) const EVENT_OPEN_SETTINGS: &str = "gliss://open-settings";
pub(crate) const EVENT_CHECK_UPDATES: &str = "gliss://check-updates";
pub(crate) const EVENT_ELEVATED_RESTRICTED: &str = "gliss://elevated-restricted";
pub(crate) const EVENT_WORD_SAVED: &str = "gliss://word-saved";
pub(crate) const EVENT_STATUS_WARNING: &str = "gliss://status-warning";
pub(crate) const EVENT_WINDOW_ANIMATE_IN: &str = "gliss://window-animate-in";
pub(crate) const EVENT_WINDOW_ANIMATE_OUT: &str = "gliss://window-animate-out";
pub(crate) const EVENT_CONFIG_UPDATED: &str = "gliss://config-updated";

pub(crate) const WM_PLATFORM_COMMAND: u32 = WM_USER + 101;
pub(crate) const IDLE_SUSPEND_POLL_SECS: u64 = 15;
pub(crate) const HIDE_ANIMATION_DELAY_MS: u64 = 130;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenTranslatePayload {
    pub(crate) text: Option<String>,
    pub(crate) direction: Option<Direction>,
    pub(crate) open_empty_notice: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StatusWarningPayload {
    pub(crate) message: String,
}

pub(crate) enum PlatformCommand {
    UpdateEdgeDock(EdgeDockConfig),
    UpdateShortcuts(ShortcutConfig),
    Shutdown,
}
