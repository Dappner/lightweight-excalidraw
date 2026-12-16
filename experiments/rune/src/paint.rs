//! Translate visible display paths (including glyph outlines) into logical Rune points.
//! The front end excludes images and frames. Arrow label knockouts are not yet supported.

use excalidraw_render::{
    Theme,
    color::Rgba,
    tiny_skia::{self, PathSegment, Transform},
};

use super::State;

/// One overscanned viewport. Rebuild on edits, large zoom changes or leaving the padded region.
pub struct Geometry {
    revision: u64,
    pub generation: u64,
    base: Transform,
    size: (f32, f32),
    pub background: rune::Color,
    pub shape: rune::LiveShape,
}

impl Geometry {
    pub fn new(s: &State, generation: u64) -> Self {
        let base = s.transform();
        let size = s.viewport.get();
        let (background, shape) = paint(&s.scene, base, size);
        Self { revision: s.doc.revision(), generation, base, size, background, shape: rune::LiveShape::new(shape) }
    }

    pub fn camera(&self, s: &State) -> [f32; 3] {
        let k = s.zoom / self.base.sx;
        [k, s.pan[0] - self.base.tx * k, s.pan[1] - self.base.ty * k]
    }

    pub fn covers(&self, s: &State) -> bool {
        let [k, x, y] = self.camera(s);
        let (w, h) = self.size;
        let (vw, vh) = s.viewport.get();
        self.revision == s.doc.revision()
            && (0.67..=1.5).contains(&k)
            && x <= 0.5 * w * k
            && y <= 0.5 * h * k
            && x + 1.5 * w * k >= vw
            && y + 1.5 * h * k >= vh
    }
}

fn paint(scene: &excalidraw_render::Scene, view: Transform, (w, h): (f32, f32)) -> (rune::Color, rune::Shape) {
    let bg = scene.canvas_background(Theme::Light).to_color_u8();
    let background = rune::Color::srgba_u8(bg.red(), bg.green(), bg.blue(), bg.alpha());
    let zoom = view.sx.hypot(view.ky);
    let mut shape = rune::Shape::with_capacity(64);

    if !zoom.is_finite() || zoom <= 0.0 {
        return (background, shape);
    }

    // Large unrotated solid panels are a single rounded box instead of hundreds
    // of overlapping triangle bounds. Keep the seeded sketch outline unchanged.
    let panels: std::collections::HashMap<_, _> = scene
        .elements
        .iter()
        .filter(|e| {
            !e.is_deleted
                && e.kind == "rectangle"
                && e.angle == 0.
                && e.fill_style == "solid"
                && e.width * e.height >= 100_000.
        })
        .map(|e| (e.id.as_str(), e))
        .collect();
    let padded = view.post_translate(w * 0.5, h * 0.5);
    for item in scene.visible_canvas_items(padded, (2. * w).ceil() as u32, (2. * h).ceil() as u32) {
        let opacity = if item.opacity.is_finite() { item.opacity.clamp(0.0, 1.0) } else { 0.0 };
        if opacity <= 0.0 {
            continue;
        }
        let transform = view.pre_concat(item.transform);
        for styled in item.paths.iter() {
            let fill = styled.fill.filter(|(c, _)| c.a != 0);
            let stroke = styled.stroke.as_ref().filter(|s| s.color.a != 0 && s.width.is_finite() && s.width > 0.0);
            if fill.is_none() && stroke.is_none() {
                continue;
            }

            if let (Some((color, _)), Some(e)) = (fill, panels.get(item.id.as_ref())) {
                let radius = excalidraw_render::corner_radius(e.width.min(e.height), e) as f32 * zoom;
                shape = shape.rounded_rect(
                    [transform.tx, transform.ty, e.width as f32 * zoom, e.height as f32 * zoom],
                    radius,
                    color_with_opacity(color, opacity),
                );
                if stroke.is_none() {
                    continue;
                }
            }
            let path = convert_path(&styled.path, transform);

            if let Some((color, rule)) = fill
                && !panels.contains_key(item.id.as_ref())
            {
                let rule = match rule {
                    tiny_skia::FillRule::Winding => rune::FillRule::NonZero,
                    tiny_skia::FillRule::EvenOdd => rune::FillRule::EvenOdd,
                };
                shape = shape.fill_area(&rune::Area::new(&path, rule), color_with_opacity(color, opacity));
            }

            if let Some(stroke) = stroke {
                let width = stroke.width * zoom;
                if !width.is_finite() || width <= 0.0 {
                    continue;
                }
                let color = color_with_opacity(stroke.color, opacity);
                shape = if let Some(dash) = &stroke.dash {
                    let dashes: Vec<_> = dash.iter().map(|v| v * zoom).collect();
                    let style = rune::StrokeStyle::new()
                        .with_cap(rune::LineCap::Round)
                        .with_join(rune::LineJoin::Round)
                        .with_dash_array(dashes);
                    shape.stroke_path_styled(&path, width, &style, color)
                } else {
                    shape.stroke_path(&path, width, rune::LineCap::Round, color)
                };
            }
        }
    }

    (background, shape)
}

fn color_with_opacity(c: Rgba, opacity: f32) -> rune::Color {
    let alpha = f32::from(c.a) / 255.0 * opacity;
    rune::Color::srgb_u8(c.r, c.g, c.b).alpha(alpha.clamp(0.0, 1.0))
}

fn convert_path(path: &tiny_skia::Path, transform: Transform) -> rune::Path {
    let map = |p: tiny_skia::Point| -> [f32; 2] {
        [p.x * transform.sx + p.y * transform.kx + transform.tx, p.x * transform.ky + p.y * transform.sy + transform.ty]
    };
    let mut out = rune::Path::new();
    for segment in path.segments() {
        out = match segment {
            PathSegment::MoveTo(p) => out.move_to(map(p)),
            PathSegment::LineTo(p) => out.line_to(map(p)),
            PathSegment::QuadTo(c, p) => out.quad_to(map(c), map(p)),
            PathSegment::CubicTo(c1, c2, p) => out.cubic_to(map(c1), map(c2), map(p)),
            PathSegment::Close => out.close(),
        };
    }
    out
}
