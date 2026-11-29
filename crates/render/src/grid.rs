//! The canvas grid, drawn under the elements like `strokeGrid` in Excalidraw's
//! `renderer/staticScene.ts`. Canvas chrome: never part of an export.

use tiny_skia::{LineCap, Paint, PathBuilder, PixmapMut, Stroke, StrokeDash, Transform};

use crate::{color::Rgba, theme::Theme};

/// `DEFAULT_GRID_SIZE`.
pub const DEFAULT_GRID_SIZE: f64 = 20.0;
/// `DEFAULT_GRID_STEP`.
pub const DEFAULT_GRID_STEP: u32 = 5;

/// `GridLineColor` in the light theme; the dark theme filters them like the rest of the canvas.
const BOLD: Rgba = Rgba { r: 0xdd, g: 0xdd, b: 0xdd, a: 255 };
const REGULAR: Rgba = Rgba { r: 0xe5, g: 0xe5, b: 0xe5, a: 255 };

/// A grid to draw: `appState.gridSize` and `gridStep`, and the view's zoom (`appState.zoom`, screen
/// points per scene unit), which decides line widths and hides the thin lines when zoomed out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Scene units between lines.
    pub size: f32,
    /// Every `step`-th line is bold; 1 draws no bold lines.
    pub step: u32,
    pub zoom: f32,
}

impl Grid {
    pub(crate) fn bits(&self) -> [u32; 3] {
        [self.size.to_bits(), self.step, self.zoom.to_bits()]
    }
}

/// Strokes `grid` into `pixmap`. `view` maps scene units to pixels (scale and translation only),
/// so it is `zoom * pixels per point` pixels per unit.
///
/// As in `strokeGrid`: a bold line every `step` lines, solid, `min(1, 4 * zoom)` points wide; the
/// others `min(1, zoom)` points wide, dashed `3w` on and `w + 2` off (in points), and left out
/// once the cells are under 10 points. At 100% the lines land on whole pixels so they are crisp.
/// The dashes start at scene multiples of their period, so they stay put while panning (and a
/// partial redraw of a region matches the full frame).
pub(crate) fn draw(pixmap: &mut PixmapMut<'_>, view: Transform, grid: &Grid, theme: Theme) {
    let size = f64::from(grid.size);
    let zoom = f64::from(grid.zoom);
    let s = f64::from(view.sx);
    if !(size > 0.0 && zoom > 0.0 && s > 0.0) {
        return;
    }
    let (tx, ty) = (f64::from(view.tx), f64::from(view.ty));
    let (w, h) = (f64::from(pixmap.width()), f64::from(pixmap.height()));
    let to_scene = |px: f64, t: f64| (px - t) / s;
    let (min_x, max_x) = (to_scene(0.0, tx), to_scene(w, tx));
    let (min_y, max_y) = (to_scene(0.0, ty), to_scene(h, ty));
    let crisp = grid.zoom == 1.0;

    for bold in [false, true] {
        if !bold && size * zoom < 10.0 {
            continue;
        }
        // `lineWidth = min(1 / zoom, isBold ? 4 : 1)` scene units.
        let line = (1.0 / zoom).min(if bold { 4.0 } else { 1.0 });
        let width_px = line * s;
        // `lineDash = [lineWidth * 3, spaceWidth + (lineWidth + spaceWidth)]`, `spaceWidth = 1 / zoom`.
        let dash = [line * 3.0, 1.0 / zoom + line + 1.0 / zoom];
        let period = dash[0] + dash[1];
        let mut pb = PathBuilder::new();
        let mut lines = |from: f64, to: f64, along_min: f64, along_max: f64, t: f64, t_other: f64, vertical: bool| {
            let first = (from / size).floor() as i64;
            let last = (to / size).ceil() as i64;
            // Dashed lines start on a multiple of the dash period (solid ones anywhere).
            let start = if bold { along_min - 1.0 } else { (along_min / period).floor() * period - period };
            let (a, b) = (start * s + t_other, (along_max + 1.0) * s + t_other);
            for k in first..=last {
                let is_bold = grid.step > 1 && k.rem_euclid(i64::from(grid.step)) == 0;
                if is_bold != bold {
                    continue;
                }
                let mut p = k as f64 * size * s + t;
                if crisp {
                    // `context.translate(0.5)` at 100%: a 1-pixel line covers one whole pixel.
                    p = (p - width_px / 2.0).round() + width_px / 2.0;
                }
                let p = p as f32;
                if vertical {
                    pb.move_to(p, a as f32);
                    pb.line_to(p, b as f32);
                } else {
                    pb.move_to(a as f32, p);
                    pb.line_to(b as f32, p);
                }
            }
        };
        lines(min_x, max_x, min_y, max_y, tx, ty, true);
        lines(min_y, max_y, min_x, max_x, ty, tx, false);
        let Some(path) = pb.finish() else { continue };
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color(theme.canvas(if bold { BOLD } else { REGULAR }).to_skia());
        let stroke = Stroke {
            width: width_px as f32,
            line_cap: LineCap::Butt,
            dash: if bold { None } else { StrokeDash::new(dash.iter().map(|d| (d * s) as f32).collect(), 0.0) },
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(grid: Grid, theme: Theme, view: Transform, w: u32, h: u32) -> tiny_skia::Pixmap {
        let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
        pm.fill(theme.canvas(Rgba::WHITE).to_skia());
        draw(&mut pm.as_mut(), view, &grid, theme);
        pm
    }

    fn px(pm: &tiny_skia::Pixmap, x: u32, y: u32) -> [u8; 3] {
        let p = pm.pixel(x, y).unwrap();
        [p.red(), p.green(), p.blue()]
    }

    #[test]
    fn bold_lines_every_step_and_dashed_thin_lines_between_at_100_percent() {
        let grid = Grid { size: 20.0, step: 5, zoom: 1.0 };
        // Scene origin at pixel (10, 10).
        let pm = render(grid, Theme::Light, Transform::from_translate(10.0, 10.0), 240, 240);
        // The bold line through scene x = 0 and x = 100 covers exactly pixel column 10 and 110
        // (crisp at 100%), solid along its length.
        for y in [0, 3, 50, 77, 239] {
            assert_eq!(px(&pm, 10, y), [0xdd; 3], "bold at y {y}");
            assert_eq!(px(&pm, 110, y), [0xdd; 3]);
        }
        assert_eq!(px(&pm, 9, 55), [0xff; 3]);
        assert_eq!(px(&pm, 11, 55), [0xff; 3]);
        // A thin line at x = 20 (column 30): dashed 3 on, 3 off.
        let column: Vec<bool> = (13..37).map(|y| px(&pm, 30, y) == [0xe5; 3]).collect();
        assert!(column.iter().any(|&on| on) && column.iter().any(|&on| !on), "{column:?}");
        let runs = column.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(runs >= 6, "3 on, 3 off along the line: {column:?}");
    }

    #[test]
    fn thin_lines_disappear_below_10_points_and_widths_follow_the_zoom() {
        // Zoom 0.4: cells are 8 points, so only the bold lines (every 100 units = 40 points) remain.
        let grid = Grid { size: 20.0, step: 5, zoom: 0.4 };
        let pm = render(grid, Theme::Light, Transform::from_scale(0.4, 0.4), 200, 200);
        let painted: Vec<u32> = (0..200).filter(|&x| px(&pm, x, 100) != [0xff; 3]).collect();
        // Lines at 0, 40, 80, 120, 160 (1 point wide: min(1, 4 * 0.4) = 1), each a pixel or two.
        assert!(painted.iter().all(|x| x % 40 <= 1 || x % 40 == 39), "{painted:?}");
        assert!(painted.iter().any(|&x| x == 40 || x == 39 || x == 41));
        // At 2x pixels per point and 100%, a bold line is 2 whole pixels wide.
        let grid = Grid { size: 20.0, step: 5, zoom: 1.0 };
        let pm = render(grid, Theme::Light, Transform::from_row(2.0, 0.0, 0.0, 2.0, 10.0, 10.0), 100, 100);
        assert_eq!(px(&pm, 8, 55), [0xff; 3]);
        assert_eq!(px(&pm, 9, 55), [0xdd; 3]);
        assert_eq!(px(&pm, 10, 55), [0xdd; 3]);
        assert_eq!(px(&pm, 11, 55), [0xff; 3]);
    }

    #[test]
    fn the_dark_grid_is_the_light_one_through_the_theme_filter() {
        let grid = Grid { size: 20.0, step: 5, zoom: 1.0 };
        let pm = render(grid, Theme::Dark, Transform::from_translate(10.0, 10.0), 120, 120);
        assert_eq!(px(&pm, 10, 50), [0x2f; 3]);
        assert_eq!(px(&pm, 55, 55), [0x12; 3], "background");
    }
}
