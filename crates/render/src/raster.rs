//! The `tiny-skia` backend: paints a [`DisplayList`] into a pixmap.

use tiny_skia::{LineCap, LineJoin, Mask, Paint, PixmapMut, Stroke, StrokeDash, Transform};

use crate::{
    color::Rgba,
    display::{DisplayList, Item, StyledPath},
};

pub fn draw(list: &DisplayList, pixmap: &mut PixmapMut<'_>, view: Transform) {
    let (pw, ph) = (pixmap.width() as f32, pixmap.height() as f32);
    for item in &list.items {
        if !visible(item, view, pw, ph) {
            continue;
        }
        let transform = view.pre_concat(item.transform);
        let mask = item.knockout.and_then(|hole| knockout_mask(pixmap.width(), pixmap.height(), hole, transform));
        for path in &item.paths {
            draw_path(pixmap, path, transform, item.opacity, mask.as_ref());
        }
    }
}

fn visible(item: &Item, view: Transform, pw: f32, ph: f32) -> bool {
    let b = item.bounds;
    let corners = [(b.min_x, b.min_y), (b.max_x, b.min_y), (b.max_x, b.max_y), (b.min_x, b.max_y)];
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in corners {
        let tx = view.sx * x + view.kx * y + view.tx;
        let ty = view.ky * x + view.sy * y + view.ty;
        min_x = min_x.min(tx);
        min_y = min_y.min(ty);
        max_x = max_x.max(tx);
        max_y = max_y.max(ty);
    }
    max_x >= 0.0 && max_y >= 0.0 && min_x <= pw && min_y <= ph
}

/// A mask that is opaque everywhere except `hole`.
fn knockout_mask(width: u32, height: u32, hole: tiny_skia::Rect, transform: Transform) -> Option<Mask> {
    let mut mask = Mask::new(width, height)?;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.push_rect(tiny_skia::Rect::from_ltrb(-1.0e6, -1.0e6, 1.0e6, 1.0e6)?);
    pb.push_rect(hole);
    let path = pb.finish()?;
    // The outer rectangle is in pixel space of the element; the hole too, so both go through
    // the same transform.
    mask.fill_path(&path, tiny_skia::FillRule::EvenOdd, true, transform);
    Some(mask)
}

fn paint_for(color: Rgba, opacity: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let c = color.to_skia();
    paint.set_color(tiny_skia::Color::from_rgba(c.red(), c.green(), c.blue(), c.alpha() * opacity).unwrap_or(c));
    paint
}

fn draw_path(pixmap: &mut PixmapMut<'_>, sp: &StyledPath, transform: Transform, opacity: f32, mask: Option<&Mask>) {
    if let Some((color, rule)) = sp.fill {
        let paint = paint_for(color, opacity);
        pixmap.fill_path(&sp.path, &paint, rule, transform, mask);
    }
    if let Some(stroke) = &sp.stroke {
        let paint = paint_for(stroke.color, opacity);
        let dash = stroke.dash.as_ref().and_then(|d| StrokeDash::new(d.clone(), 0.0));
        let style = Stroke {
            width: stroke.width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            dash,
            ..Stroke::default()
        };
        pixmap.stroke_path(&sp.path, &paint, &style, transform, mask);
    }
}
