//! The view transform: where the canvas looks into the scene.
//!
//! Coordinates are *scene* units (Excalidraw canvas units) and *canvas* points (egui points,
//! relative to the canvas' top-left corner). A scene point `p` is drawn at `(p - scroll) * zoom`.

use eframe::egui::{Pos2, Rect, Vec2, pos2};

/// Zooming out stops here, so a drawing can't shrink to a speck and get lost (excalidraw.com
/// stops at 10%).
pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 32.0;
/// How much ⌘+ and ⌘− change the zoom.
pub const ZOOM_STEP: f32 = 1.25;
/// Fitting a small drawing doesn't blow it up past actual size.
const MAX_FIT_ZOOM: f32 = 1.0;
/// Breathing room around a fitted drawing, in points.
const FIT_PADDING: f32 = 40.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    /// Points per scene unit.
    pub zoom: f32,
    /// The scene point at the canvas' top-left corner.
    pub scroll: Vec2,
}

impl Default for View {
    fn default() -> Self {
        Self { zoom: 1.0, scroll: Vec2::ZERO }
    }
}

impl View {
    pub fn scene_to_canvas(&self, p: Pos2) -> Pos2 {
        ((p.to_vec2() - self.scroll) * self.zoom).to_pos2()
    }

    pub fn canvas_to_scene(&self, p: Pos2) -> Pos2 {
        (p.to_vec2() / self.zoom + self.scroll).to_pos2()
    }

    /// Moves the drawing by `delta` canvas points, as if dragged by hand.
    pub fn pan_by(&mut self, delta: Vec2) {
        self.scroll -= delta / self.zoom;
    }

    /// Multiplies the zoom by `factor` (within limits), keeping the scene point under `anchor`
    /// where it is.
    pub fn zoom_about(&mut self, anchor: Pos2, factor: f32) {
        self.zoom_to(anchor, self.zoom * factor);
    }

    /// Sets the zoom (within limits), keeping the scene point under `anchor` where it is.
    pub fn zoom_to(&mut self, anchor: Pos2, zoom: f32) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll += anchor.to_vec2() / self.zoom - anchor.to_vec2() / zoom;
        self.zoom = zoom;
    }

    /// The view that shows `scene` (scene units) whole, centred in a canvas of `canvas` points.
    pub fn fit(scene: Rect, canvas: Vec2) -> Self {
        let avail = (canvas - Vec2::splat(2.0 * FIT_PADDING)).max(Vec2::splat(1.0));
        let zoom = (avail.x / scene.width().max(1.0)).min(avail.y / scene.height().max(1.0));
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM.min(MAX_FIT_ZOOM));
        Self { zoom, scroll: scene.center().to_vec2() - canvas / (2.0 * zoom) }
    }

    /// The scene rectangle a canvas of `canvas` points shows.
    pub fn visible_scene(&self, canvas: Vec2) -> Rect {
        Rect::from_min_size(self.scroll.to_pos2(), canvas / self.zoom)
    }

    /// Maps scene units to the pixels of a pixmap whose top-left is `margin` points above and
    /// left of the canvas' top-left, at `ppp` pixels per point.
    pub fn pixmap_transform(&self, margin: f32, ppp: f32) -> tiny_skia::Transform {
        let s = self.zoom * ppp;
        tiny_skia::Transform::from_row(
            s,
            0.0,
            0.0,
            s,
            (margin - self.scroll.x * self.zoom) * ppp,
            (margin - self.scroll.y * self.zoom) * ppp,
        )
    }
}

/// The scene rectangle (in scene units) covered by a pixmap drawn for `view` with `margin`
/// points around a canvas of `canvas` points.
pub fn covered_scene(view: &View, canvas: Vec2, margin: f32) -> Rect {
    Rect::from_min_max(
        view.canvas_to_scene(pos2(-margin, -margin)),
        view.canvas_to_scene(pos2(canvas.x + margin, canvas.y + margin)),
    )
}

/// Where a texture rendered for `shown` (covering a canvas of `canvas` points plus `margin`
/// on every side) lands on the canvas now that the view is `now`.
pub fn texture_rect(shown: &View, now: &View, canvas: Vec2, margin: f32) -> Rect {
    let covered = covered_scene(shown, canvas, margin);
    Rect::from_min_size(now.scene_to_canvas(covered.min), covered.size() * now.zoom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    fn close(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn scene_and_canvas_round_trip() {
        let view = View { zoom: 2.5, scroll: vec2(-120.0, 340.0) };
        let p = pos2(77.0, -13.0);
        assert!(close(view.canvas_to_scene(view.scene_to_canvas(p)), p));
        assert!(close(view.scene_to_canvas(view.scroll.to_pos2()), Pos2::ZERO));
    }

    #[test]
    fn zooming_keeps_the_anchor_fixed() {
        let mut view = View { zoom: 1.0, scroll: vec2(10.0, 20.0) };
        let anchor = pos2(300.0, 200.0);
        let under = view.canvas_to_scene(anchor);
        for factor in [1.25, 1.25, 0.5, 3.0, 0.1] {
            view.zoom_about(anchor, factor);
            assert!(close(view.canvas_to_scene(anchor), under), "factor {factor}");
        }
    }

    #[test]
    fn zoom_is_clamped_and_still_anchored() {
        let mut view = View::default();
        let anchor = pos2(50.0, 80.0);
        let under = view.canvas_to_scene(anchor);
        view.zoom_about(anchor, 1e6);
        assert_eq!(view.zoom, MAX_ZOOM);
        assert!(close(view.canvas_to_scene(anchor), under));
        view.zoom_about(anchor, 1e-9);
        assert_eq!(view.zoom, MIN_ZOOM);
        assert!(close(view.canvas_to_scene(anchor), under));
    }

    #[test]
    fn pan_moves_the_drawing_with_the_hand() {
        let mut view = View { zoom: 2.0, scroll: vec2(100.0, 100.0) };
        let p = pos2(150.0, 150.0);
        let before = view.scene_to_canvas(p);
        view.pan_by(vec2(30.0, -10.0));
        assert!(close(view.scene_to_canvas(p), before + vec2(30.0, -10.0)));
    }

    #[test]
    fn fit_centres_the_scene_and_leaves_padding() {
        let scene = Rect::from_min_max(pos2(100.0, 50.0), pos2(1100.0, 550.0));
        let canvas = vec2(1000.0, 600.0);
        let view = View::fit(scene, canvas);
        // Width-limited: (1000 - 80) / 1000.
        assert!((view.zoom - 0.92).abs() < 1e-4);
        assert!(close(view.scene_to_canvas(scene.center()), pos2(500.0, 300.0)));
        let on_canvas = Rect::from_min_max(view.scene_to_canvas(scene.min), view.scene_to_canvas(scene.max));
        assert!(on_canvas.min.x >= FIT_PADDING - 1e-3 && on_canvas.max.x <= canvas.x - FIT_PADDING + 1e-3);
        assert!(on_canvas.min.y >= FIT_PADDING - 1e-3 && on_canvas.max.y <= canvas.y - FIT_PADDING + 1e-3);
    }

    #[test]
    fn fit_does_not_blow_up_small_drawings() {
        let scene = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0));
        assert_eq!(View::fit(scene, vec2(1000.0, 800.0)).zoom, MAX_FIT_ZOOM);
        // A degenerate scene doesn't divide by zero.
        let point = Rect::from_min_max(pos2(5.0, 5.0), pos2(5.0, 5.0));
        assert!(View::fit(point, vec2(1000.0, 800.0)).zoom.is_finite());
    }

    #[test]
    fn actual_size_about_the_centre_keeps_the_centre() {
        let mut view = View::fit(Rect::from_min_max(pos2(0.0, 0.0), pos2(4000.0, 3000.0)), vec2(800.0, 600.0));
        let centre = pos2(400.0, 300.0);
        let under = view.canvas_to_scene(centre);
        view.zoom_to(centre, 1.0);
        assert_eq!(view.zoom, 1.0);
        assert!(close(view.canvas_to_scene(centre), under));
    }

    #[test]
    fn pixmap_transform_maps_scene_points_to_device_pixels() {
        let view = View { zoom: 2.0, scroll: vec2(10.0, 20.0) };
        let (margin, ppp) = (16.0, 2.0);
        let t = view.pixmap_transform(margin, ppp);
        let mut pt = [tiny_skia::Point::from_xy(15.0, 30.0)];
        t.map_points(&mut pt);
        // Canvas point ((15-10)*2, (30-20)*2) = (10, 20); plus the margin; times ppp.
        assert!((pt[0].x - (10.0 + margin) * ppp).abs() < 1e-3);
        assert!((pt[0].y - (20.0 + margin) * ppp).abs() < 1e-3);
    }

    #[test]
    fn a_stale_texture_lands_where_its_content_now_is() {
        let canvas = vec2(800.0, 600.0);
        let margin = 100.0;
        let shown = View { zoom: 1.0, scroll: vec2(50.0, 50.0) };
        // Same view: the texture starts one margin up and left of the canvas.
        let rect = texture_rect(&shown, &shown, canvas, margin);
        assert!(close(rect.min, pos2(-margin, -margin)));
        assert!((rect.width() - (canvas.x + 2.0 * margin)).abs() < 1e-3);

        // Panned by hand: the texture moves with the content.
        let mut panned = shown;
        panned.pan_by(vec2(40.0, 0.0));
        let rect = texture_rect(&shown, &panned, canvas, margin);
        assert!(close(rect.min, pos2(-margin + 40.0, -margin)));

        // Zoomed about a point: the content under that point stays put, so the texture is
        // scaled about it.
        let mut zoomed = shown;
        let anchor = pos2(400.0, 300.0);
        zoomed.zoom_about(anchor, 2.0);
        let rect = texture_rect(&shown, &zoomed, canvas, margin);
        assert!((rect.width() - 2.0 * (canvas.x + 2.0 * margin)).abs() < 1e-2);
        let expected_min = anchor + (pos2(-margin, -margin) - anchor) * 2.0;
        assert!(close(rect.min, expected_min));
    }

    #[test]
    fn covered_scene_matches_the_texture_rect_at_the_same_view() {
        let view = View { zoom: 0.5, scroll: vec2(-30.0, 12.0) };
        let canvas = vec2(640.0, 480.0);
        let covered = covered_scene(&view, canvas, 64.0);
        let rect = texture_rect(&view, &view, canvas, 64.0);
        assert!(close(view.scene_to_canvas(covered.min), rect.min));
        assert!(close(view.scene_to_canvas(covered.max), rect.max));
    }
}
