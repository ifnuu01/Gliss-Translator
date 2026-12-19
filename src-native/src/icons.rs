//! Resolution-independent monochrome vector icons for `gliss-native`.
//!
//! Rasterizes all 18 vector icons at `32x32` (`4x4` subpixel AA)
//! and caches them per `(IconKind, rgba32)` into `iced::widget::image::Handle`.
//! Unlike `iced::widget::svg` and `iced::widget::canvas` in `iced_tiny_skia 0.13`,
//! `Image::Raster` scales and translates cleanly by `scale_factor` at `144 DPI` (`150%`)
//! without double-DPI displacement or clip-box cropping.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{OnceLock, PoisonError, RwLock};

use iced::widget::image;
use iced::{Color, Element};

const RASTER_PX: u32 = 32;
const SUBPIXELS: usize = 4;

#[allow(
    dead_code,
    reason = "complete icon catalog mirrored across WebView and native editions"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    ReturnArrow,
}

impl IconKind {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "test exhaustion list for all 18 rasterized icons")
    )]
    pub const ALL: [IconKind; 18] = [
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
        Self::ReturnArrow,
    ];

    pub const fn view_box(self) -> f32 {
        match self {
            Self::LogoG | Self::Settings => 24.0,
            _ => 16.0,
        }
    }
}

const MONOLITH_G_VERTICES: [(f32, f32); 17] = [
    (6.5, 3.0),
    (19.5, 3.0),
    (16.7, 6.2),
    (7.8, 6.2),
    (5.8, 8.5),
    (5.8, 15.5),
    (7.8, 17.8),
    (16.2, 17.8),
    (16.2, 13.6),
    (11.6, 13.6),
    (13.8, 10.6),
    (19.5, 10.6),
    (19.5, 19.2),
    (17.2, 21.0),
    (6.5, 21.0),
    (2.8, 16.8),
    (2.8, 7.2),
];

const PIN_FILLED_VERTICES: [(f32, f32); 15] = [
    (5.0, 2.0),
    (11.0, 2.0),
    (11.0, 3.5),
    (10.5, 3.5),
    (10.5, 6.38),
    (12.28, 8.16),
    (12.0, 9.5),
    (8.75, 9.5),
    (8.75, 13.75),
    (7.25, 13.75),
    (7.25, 9.5),
    (4.0, 9.5),
    (3.72, 8.16),
    (5.5, 6.38),
    (5.5, 3.5),
];

fn color_key(c: Color) -> u32 {
    let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a = (c.a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

fn point_in_polygon(px: f32, py: f32, verts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = verts.len();
    let mut j = n - 1;
    for (i, &(xi, yi)) in verts.iter().enumerate() {
        let (xj, yj) = verts[j];
        let crosses = (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi;
        if crosses {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn dist_sq_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-8 {
        let ex = px - ax;
        let ey = py - ay;
        return ex * ex + ey * ey;
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = ax + t * dx;
    let proj_y = ay + t * dy;
    let ex = px - proj_x;
    let ey = py - proj_y;
    ex * ex + ey * ey
}

fn on_polyline(px: f32, py: f32, pts: &[(f32, f32)], closed: bool, half_stroke: f32) -> bool {
    let r2 = half_stroke * half_stroke;
    for pair in pts.windows(2) {
        if dist_sq_segment(px, py, pair[0].0, pair[0].1, pair[1].0, pair[1].1) <= r2 {
            return true;
        }
    }
    if closed && pts.len() >= 2 {
        let first = pts[0];
        let last = pts[pts.len() - 1];
        if dist_sq_segment(px, py, last.0, last.1, first.0, first.1) <= r2 {
            return true;
        }
    }
    false
}

fn on_circle_ring(px: f32, py: f32, cx: f32, cy: f32, radius: f32, half_stroke: f32) -> bool {
    let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
    (d - radius).abs() <= half_stroke
}

fn on_arc(
    px: f32,
    py: f32,
    center: (f32, f32),
    radius: f32,
    min_angle: f32,
    max_angle: f32,
    half_stroke: f32,
) -> bool {
    let (cx, cy) = center;
    let dx = px - cx;
    let dy = py - cy;
    let angle = dy.atan2(dx);
    if angle >= min_angle && angle <= max_angle {
        let d = (dx * dx + dy * dy).sqrt();
        return (d - radius).abs() <= half_stroke;
    }
    // Round caps at arc endpoints
    let r2 = half_stroke * half_stroke;
    for end_a in [min_angle, max_angle] {
        let ex = cx + radius * end_a.cos();
        let ey = cy + radius * end_a.sin();
        if (px - ex).powi(2) + (py - ey).powi(2) <= r2 {
            return true;
        }
    }
    false
}

fn sample_icon_hit(kind: IconKind, x: f32, y: f32) -> bool {
    match kind {
        IconKind::LogoG => point_in_polygon(x, y, &MONOLITH_G_VERTICES),
        IconKind::Swap => {
            on_polyline(x, y, &[(3.5, 6.0), (12.5, 6.0)], false, 0.85)
                || on_polyline(x, y, &[(9.5, 3.5), (12.5, 6.0), (9.5, 8.5)], false, 0.85)
                || on_polyline(x, y, &[(12.5, 10.5), (3.5, 10.5)], false, 0.85)
                || on_polyline(x, y, &[(6.5, 8.0), (3.5, 10.5), (6.5, 13.0)], false, 0.85)
        }
        IconKind::Pin => {
            on_polyline(x, y, &[(5.25, 2.5), (10.75, 2.5)], false, 0.78)
                || on_polyline(
                    x,
                    y,
                    &[
                        (6.25, 2.5),
                        (6.25, 5.9),
                        (4.25, 8.0),
                        (4.25, 9.0),
                        (11.75, 9.0),
                        (11.75, 8.0),
                        (9.75, 5.9),
                        (9.75, 2.5),
                    ],
                    false,
                    0.78,
                )
                || on_polyline(x, y, &[(8.0, 9.0), (8.0, 13.5)], false, 0.78)
        }
        IconKind::PinFilled => point_in_polygon(x, y, &PIN_FILLED_VERTICES),
        IconKind::Bookmark => on_polyline(
            x,
            y,
            &[
                (4.0, 2.5),
                (12.0, 2.5),
                (12.0, 13.5),
                (8.0, 10.5),
                (4.0, 13.5),
            ],
            true,
            0.82,
        ),
        IconKind::Wordbook => {
            on_polyline(x, y, &[(3.0, 3.5), (13.0, 3.5)], false, 0.85)
                || on_polyline(x, y, &[(3.0, 8.0), (13.0, 8.0)], false, 0.85)
                || on_polyline(x, y, &[(3.0, 12.5), (9.0, 12.5)], false, 0.85)
        }
        IconKind::Settings => {
            const TEETH: usize = 8;
            let mut gear_pts = [(0.0f32, 0.0f32); TEETH * 4];
            for (i, slot) in gear_pts.iter_mut().enumerate() {
                let angle = (i as f32 / (TEETH * 4) as f32) * 2.0 * PI - PI * 0.5;
                let phase = i % 4;
                let r = if phase == 0 || phase == 1 { 9.5 } else { 7.0 };
                *slot = (12.0 + r * angle.cos(), 12.0 + r * angle.sin());
            }
            on_polyline(x, y, &gear_pts, true, 0.95) || on_circle_ring(x, y, 12.0, 12.0, 3.1, 0.95)
        }
        IconKind::MinimizeBar => on_polyline(x, y, &[(3.25, 8.0), (12.75, 8.0)], false, 0.85),
        IconKind::CompactToggle => {
            on_polyline(x, y, &[(3.5, 6.25), (12.5, 6.25)], false, 0.82)
                || on_polyline(x, y, &[(3.5, 9.75), (9.0, 9.75)], false, 0.82)
        }
        IconKind::Speaker => {
            on_polyline(
                x,
                y,
                &[
                    (3.0, 6.2),
                    (5.6, 6.2),
                    (9.0, 3.5),
                    (9.0, 12.5),
                    (5.6, 9.8),
                    (3.0, 9.8),
                ],
                true,
                0.78,
            ) || on_arc(x, y, (9.6, 8.0), 2.4, -0.75, 0.75, 0.78)
                || on_arc(x, y, (9.6, 8.0), 4.5, -0.8, 0.8, 0.78)
        }
        IconKind::CloseX => {
            on_polyline(x, y, &[(4.0, 4.0), (12.0, 12.0)], false, 0.85)
                || on_polyline(x, y, &[(12.0, 4.0), (4.0, 12.0)], false, 0.85)
        }
        IconKind::Trash => {
            on_polyline(x, y, &[(2.8, 4.2), (13.2, 4.2)], false, 0.78)
                || on_polyline(x, y, &[(6.0, 2.5), (10.0, 2.5)], false, 0.78)
                || on_polyline(
                    x,
                    y,
                    &[(4.2, 4.2), (4.8, 13.0), (11.2, 13.0), (11.8, 4.2)],
                    false,
                    0.78,
                )
        }
        IconKind::Search => {
            on_circle_ring(x, y, 6.8, 6.8, 4.1, 0.82)
                || on_polyline(x, y, &[(9.9, 9.9), (13.4, 13.4)], false, 0.82)
        }
        IconKind::ChevronLeft => {
            on_polyline(x, y, &[(10.0, 3.5), (5.5, 8.0), (10.0, 12.5)], false, 0.85)
        }
        IconKind::ChevronDown => {
            on_polyline(x, y, &[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)], false, 0.85)
        }
        IconKind::Check => on_polyline(x, y, &[(3.2, 8.4), (6.2, 11.5), (12.8, 4.7)], false, 0.9),
        IconKind::AlertTriangle => {
            on_polyline(x, y, &[(8.0, 2.2), (14.2, 13.0), (1.8, 13.0)], true, 0.82)
                || on_polyline(x, y, &[(8.0, 6.2), (8.0, 9.4)], false, 0.82)
                || ((x - 8.0).powi(2) + (y - 11.4).powi(2) <= 0.85 * 0.85)
        }
        IconKind::ReturnArrow => {
            on_polyline(x, y, &[(12.4, 3.8), (12.4, 9.8), (3.8, 9.8)], false, 0.85)
                || on_polyline(x, y, &[(6.6, 7.0), (3.8, 9.8), (6.6, 12.6)], false, 0.85)
        }
    }
}

fn rasterize_icon(kind: IconKind, color: Color) -> image::Handle {
    let vb = kind.view_box();
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let base_a = color.a.clamp(0.0, 1.0);

    let mut rgba = vec![0u8; (RASTER_PX * RASTER_PX * 4) as usize];
    let inv_samples = 1.0 / ((SUBPIXELS * SUBPIXELS) as f32);

    for py in 0..RASTER_PX {
        for px in 0..RASTER_PX {
            let mut hits = 0u32;
            for sy in 0..SUBPIXELS {
                let vy =
                    ((py as f32) + (sy as f32 + 0.5) / SUBPIXELS as f32) * (vb / RASTER_PX as f32);
                for sx in 0..SUBPIXELS {
                    let vx = ((px as f32) + (sx as f32 + 0.5) / SUBPIXELS as f32)
                        * (vb / RASTER_PX as f32);
                    if sample_icon_hit(kind, vx, vy) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let coverage = (hits as f32) * inv_samples;
                let a = (coverage * base_a * 255.0).round().clamp(0.0, 255.0) as u8;
                let idx = ((py * RASTER_PX + px) * 4) as usize;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }
    }

    image::Handle::from_rgba(RASTER_PX, RASTER_PX, rgba)
}

fn cached_icon_handle(kind: IconKind, color: Color) -> image::Handle {
    static CACHE: OnceLock<RwLock<HashMap<(IconKind, u32), image::Handle>>> = OnceLock::new();
    let map = CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    let key = (kind, color_key(color));

    if let Some(handle) = map.read().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return handle.clone();
    }

    let mut guard = map.write().unwrap_or_else(PoisonError::into_inner);
    guard
        .entry(key)
        .or_insert_with(|| rasterize_icon(kind, color))
        .clone()
}

/// Renders a crisp, DPI-safe monochrome vector icon from cached supersampled RGBA.
pub fn tinted_svg<'a, Message: 'a>(
    kind: IconKind,
    size: f32,
    color: Color,
) -> Element<'a, Message> {
    image(cached_icon_handle(kind, color))
        .width(size)
        .height(size)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_18_vector_icons_rasterize_with_non_empty_coverage() {
        assert_eq!(IconKind::ALL.len(), 18);
        for kind in IconKind::ALL {
            assert!(kind.view_box() > 0.0, "{kind:?} invalid view_box");
            let mut hit_count = 0usize;
            let vb = kind.view_box();
            for y in 0..32 {
                for x in 0..32 {
                    let vx = (x as f32 + 0.5) * (vb / 32.0);
                    let vy = (y as f32 + 0.5) * (vb / 32.0);
                    if sample_icon_hit(kind, vx, vy) {
                        hit_count += 1;
                    }
                }
            }
            assert!(hit_count > 0, "{kind:?} produced empty raster coverage");
            let _elem: Element<'static, ()> = tinted_svg(kind, 16.0, Color::WHITE);
        }
        assert_eq!(MONOLITH_G_VERTICES.len(), 17);
    }

    #[test]
    fn cached_icon_handle_reuses_handle_on_read_fast_path() {
        let first = cached_icon_handle(IconKind::LogoG, Color::WHITE);
        let second = cached_icon_handle(IconKind::LogoG, Color::WHITE);
        assert_eq!(first.id(), second.id());
    }
}
