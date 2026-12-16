//! Translate visible display paths (including glyph outlines) into logical Rune points.
//! The front end excludes images and frames. Arrow label knockouts are not yet supported.

use excalidraw_render::{
    Theme,
    color::Rgba,
    tiny_skia::{self, PathSegment, Transform},
};

/// Convert the visible canvas items of `scene` under `view` into the canvas background colour and
/// a Rune shape in point units. `width` and `height` describe the canvas size used for culling,
/// matching `Scene::visible_canvas_items`.
pub fn paint(scene: &excalidraw_render::Scene, view: Transform, width: u32, height: u32) -> (rune::Color, rune::Shape) {
    let bg = scene.canvas_background(Theme::Light).to_color_u8();
    let background = rune::Color::srgba_u8(bg.red(), bg.green(), bg.blue(), bg.alpha());
    let zoom = view.sx.hypot(view.ky);
    let mut shape = rune::Shape::with_capacity(64);

    if !zoom.is_finite() || zoom <= 0.0 {
        return (background, shape);
    }

    for item in scene.visible_canvas_items(view, width, height) {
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

            let path = convert_path(&styled.path, transform);

            if let Some((color, rule)) = fill {
                let rule = match rule {
                    tiny_skia::FillRule::Winding => rune::FillRule::NonZero,
                    tiny_skia::FillRule::EvenOdd => rune::FillRule::EvenOdd,
                };
                shape = shape.fill_path_with(&path, rule, color_with_opacity(color, opacity));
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
