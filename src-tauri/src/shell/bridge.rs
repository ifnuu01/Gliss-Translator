//! `PlatformBridge` implementation, window hide-sequence guard, and compact-mode geometry.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tauri::{Manager, PhysicalPosition, PhysicalSize, Position, Size};

use gliss_core::config::{EdgeDockConfig, ShortcutConfig, ThemeMode};
use gliss_core::ipc::PlatformBridge;
use gliss_core::platform::window_shell::{
    monitor_metrics_for_point, scale_dip_px, DwmShellStyle, PointPx, RectPx,
};

use crate::platform::window_shell::apply_dwm_to_webview_window;

use super::runtime::ShellRuntime;
use super::{PlatformCommand, MAIN_WINDOW_LABEL};

/// Advances the monotonic window-hide sequence counter and returns the new token.
///
/// Any show or newer hide bumps this counter, cancelling previously scheduled delayed hides.
pub(crate) fn bump_hide_seq(hide_seq: &AtomicU64) -> u64 {
    hide_seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
}

/// Returns `true` only when `expected_seq` is still the active hide sequence token.
pub(crate) fn should_commit_delayed_hide(hide_seq: &AtomicU64, expected_seq: u64) -> bool {
    hide_seq.load(Ordering::Acquire) == expected_seq
}

/// Computes the target physical window height and top Y coordinate when toggling Compact Mode.
///
/// - Entering compact mode (`compact == true`) shrinks the bottom edge upward by 148 DIP (min 340 DIP)
///   while keeping `current_y` fixed.
/// - Leaving compact mode (`compact == false`) expands downward by 148 DIP (clamped to `[488..820]` DIP),
///   shifting `new_y` upward only if expanding would overflow `work_area.bottom`.
pub fn compute_compact_window_height(
    current_h: i32,
    current_y: i32,
    work_area: RectPx,
    dpi: u32,
    compact: bool,
) -> (i32, i32) {
    let expanded_min_h = scale_dip_px(488, dpi);
    let compact_h = scale_dip_px(340, dpi);
    let max_h = scale_dip_px(820, dpi);
    let delta_h = scale_dip_px(148, dpi);

    if compact {
        let new_h = (current_h - delta_h).max(compact_h);
        (new_h, current_y)
    } else {
        let new_h = (current_h + delta_h).max(expanded_min_h).min(max_h);
        let new_y = if current_y + new_h > work_area.bottom {
            (work_area.bottom - new_h).max(work_area.top)
        } else {
            current_y
        };
        (new_h, new_y)
    }
}

impl PlatformBridge for ShellRuntime {
    fn on_edge_dock_updated(&self, cfg: &EdgeDockConfig) {
        self.send_platform_command(PlatformCommand::UpdateEdgeDock(cfg.clone()));
    }

    fn on_shortcuts_updated(&self, shortcuts: &ShortcutConfig) {
        self.send_platform_command(PlatformCommand::UpdateShortcuts(shortcuts.clone()));
    }

    fn on_pinned_changed(&self, pinned: bool) {
        let current_origin = self
            .app()
            .get_webview_window(MAIN_WINDOW_LABEL)
            .and_then(|win| win.outer_position().ok())
            .map(|pos| PointPx::new(pos.x, pos.y));
        self.set_pinned_state(pinned, current_origin);

        let runtime_coord = Arc::clone(self.coordinator());
        self.run_on_main_window(move |window| {
            let _ = window.set_always_on_top(pinned);
            if pinned && current_origin.is_none() {
                if let Ok(pos) = window.outer_position() {
                    let mut guard = runtime_coord
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if guard.is_pinned() && guard.pinned_origin().is_none() {
                        guard.record_user_origin(PointPx::new(pos.x, pos.y));
                    }
                }
            }
        });
    }

    fn on_minimize_to_edge_dock(&self) {
        self.hide_explicit();
    }

    fn on_theme_changed(&self, theme: ThemeMode) {
        let style = DwmShellStyle {
            dark_mode: theme == ThemeMode::Dark,
            ..Default::default()
        };
        self.run_on_main_window(move |window| {
            let _ = apply_dwm_to_webview_window(&window, style);
        });
    }

    fn on_set_compact_mode(&self, compact: bool) {
        self.run_on_main_window(move |window| {
            let Ok(size) = window.outer_size() else {
                return;
            };
            let Ok(pos) = window.outer_position() else {
                return;
            };
            let probe = PointPx::new(
                pos.x + (size.width as i32) / 2,
                pos.y + (size.height as i32) / 2,
            );
            let Ok(metrics) = monitor_metrics_for_point(probe) else {
                return;
            };
            let (new_h, new_y) = compute_compact_window_height(
                size.height as i32,
                pos.y,
                metrics.work_area,
                metrics.dpi,
                compact,
            );
            let _ = window.set_size(Size::Physical(PhysicalSize::new(
                size.width,
                new_h.max(1) as u32,
            )));
            if new_y != pos.y {
                let _ =
                    window.set_position(Position::Physical(PhysicalPosition::new(pos.x, new_y)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::HIDE_ANIMATION_DELAY_MS;
    use gliss_core::platform::window_shell::{
        compute_popup_anchor, AnchorTrigger, BlurAction, PopupAnchorRequest, SizePx,
        WindowCoordinator,
    };

    #[test]
    fn hide_seq_commits_delayed_hide_when_uninterrupted() {
        let hide_seq = AtomicU64::new(0);
        let hide_token = bump_hide_seq(&hide_seq);
        assert_eq!(hide_token, 1);
        assert!(should_commit_delayed_hide(&hide_seq, hide_token));
        assert_eq!(HIDE_ANIMATION_DELAY_MS, 130);
    }

    #[test]
    fn hide_seq_cancels_pending_hide_when_reopened_mid_fade() {
        let hide_seq = AtomicU64::new(0);
        let pending_hide = bump_hide_seq(&hide_seq);
        assert!(should_commit_delayed_hide(&hide_seq, pending_hide));

        // User re-opens popup within 130ms; position_and_show_main bumps hide_seq.
        let reopen_token = bump_hide_seq(&hide_seq);
        assert!(reopen_token > pending_hide);
        assert!(!should_commit_delayed_hide(&hide_seq, pending_hide));
    }

    #[test]
    fn hide_seq_supersedes_older_hide_tokens() {
        let hide_seq = AtomicU64::new(0);
        let first_hide = bump_hide_seq(&hide_seq);
        let second_hide = bump_hide_seq(&hide_seq);

        assert!(!should_commit_delayed_hide(&hide_seq, first_hide));
        assert!(should_commit_delayed_hide(&hide_seq, second_hide));
    }

    #[test]
    fn compact_window_height_shrinks_upward_keeping_top_fixed() {
        let work = RectPx::new(0, 0, 1920, 1040);
        let (new_h, new_y) = compute_compact_window_height(488, 200, work, 96, true);
        assert_eq!(new_h, 340);
        assert_eq!(new_y, 200);

        let (tall_h, tall_y) = compute_compact_window_height(640, 150, work, 96, true);
        assert_eq!(tall_h, 492);
        assert_eq!(tall_y, 150);

        let (floor_h, floor_y) = compute_compact_window_height(380, 150, work, 96, true);
        assert_eq!(floor_h, 340);
        assert_eq!(floor_y, 150);
    }

    #[test]
    fn compact_window_height_expands_downward_and_clamps_above_taskbar() {
        let work = RectPx::new(0, 0, 1920, 1040);

        let (exp_h, exp_y) = compute_compact_window_height(340, 200, work, 96, false);
        assert_eq!(exp_h, 488);
        assert_eq!(exp_y, 200);

        let (clamped_h, clamped_y) = compute_compact_window_height(340, 700, work, 96, false);
        assert_eq!(clamped_h, 488);
        assert_eq!(clamped_y, 1040 - 488);
        assert!(clamped_y + clamped_h <= work.bottom);

        let (max_h, _) = compute_compact_window_height(780, 40, work, 96, false);
        assert_eq!(max_h, 820);

        let work_hidpi = RectPx::new(0, 0, 2880, 1560);
        let (hidpi_h, hidpi_y) = compute_compact_window_height(510, 200, work_hidpi, 144, false);
        assert_eq!(hidpi_h, scale_dip_px(488, 144));
        assert_eq!(hidpi_y, 200);
    }

    #[test]
    fn pinned_z_order_state_stays_visible_across_blur_and_captures_main_thread_origin() {
        let mut coordinator = WindowCoordinator::new(0);
        assert!(!coordinator.on_explicit_show());
        assert!(coordinator.is_visible());

        coordinator.set_pinned(true, None);
        assert!(coordinator.is_pinned());
        assert_eq!(coordinator.pinned_origin(), None);

        let captured_origin = PointPx::new(420, 260);
        if coordinator.is_pinned() && coordinator.pinned_origin().is_none() {
            coordinator.record_user_origin(captured_origin);
        }
        assert_eq!(coordinator.pinned_origin(), Some(captured_origin));

        assert_eq!(coordinator.on_blur(1_000), BlurAction::KeepVisiblePinned);
        assert_eq!(coordinator.on_blur(2_500), BlurAction::KeepVisiblePinned);
        assert!(coordinator.is_visible());
        assert!(coordinator.is_pinned());

        let anchor = compute_popup_anchor(PopupAnchorRequest {
            pinned: coordinator.is_pinned(),
            pinned_origin: coordinator.pinned_origin(),
            trigger: AnchorTrigger::Cursor {
                cursor: PointPx::new(900, 700),
            },
            popup_size: SizePx::new(680, 488),
            work_area: RectPx::new(0, 0, 1920, 1040),
            dpi: 96,
        });
        assert_eq!(anchor, captured_origin);

        coordinator.set_pinned(false, None);
        assert!(!coordinator.is_pinned());
        assert_eq!(coordinator.on_blur(3_000), BlurAction::Hide);
        assert!(!coordinator.is_visible());
    }
}
