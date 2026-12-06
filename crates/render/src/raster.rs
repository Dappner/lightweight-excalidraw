//! The `tiny-skia` backend: paints a [`DisplayList`] into a pixmap.

use tiny_skia::{LineCap, LineJoin, Mask, Paint, PixmapMut, Stroke, StrokeDash, Transform};

use crate::{
    color::Rgba,
    display::{DisplayList, ImagePaint, Item, StyledPath},
    theme::{FRAME_NAME_DARK, Theme},
};

/// How colours are painted: the theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    pub theme: Theme,
}

impl Look {
    fn color(self, c: Rgba) -> Rgba {
        self.theme.canvas(c)
    }

    /// The colour of a path of `item`: a dark export's frame names are `nameColorDarkTheme`
    /// (`addFrameLabelsAsTextElements`), filtered like the rest.
    fn item_color(self, item: &Item, c: Rgba) -> Rgba {
        if item.frame_label && self.theme.is_dark() {
            return self.color(Rgba { a: c.a, ..FRAME_NAME_DARK });
        }
        self.color(c)
    }
}

pub fn draw(list: &DisplayList, pixmap: &mut PixmapMut<'_>, view: Transform, look: Look) {
    draw_items(list.items.iter(), pixmap, view, look);
}

/// Draw `items` in order, skipping those outside the pixmap.
pub fn draw_items<'a>(items: impl Iterator<Item = &'a Item>, pixmap: &mut PixmapMut<'_>, view: Transform, look: Look) {
    let (pw, ph) = (pixmap.width() as f32, pixmap.height() as f32);
    let items: Vec<&Item> = items.filter(|item| visible(item, view, pw, ph)).collect();
    // The images among them are decoded first, side by side.
    let images: Vec<_> = items
        .iter()
        .filter_map(|item| {
            let image = item.image.as_ref()?;
            Some((image.source.as_ref()?, look.theme.is_dark(), image.scale(view.pre_concat(item.transform))))
        })
        .collect();
    crate::image::warm(&images);
    for item in items {
        let transform = view.pre_concat(item.transform);
        let mask = item_mask(pixmap.width(), pixmap.height(), item, view, transform);
        if let Some(image) = &item.image {
            draw_image(pixmap, image, transform, item.opacity, mask.as_ref(), look);
        }
        for path in item.paths.iter() {
            draw_path(pixmap, path, transform, item.opacity, mask.as_ref(), |c| look.item_color(item, c));
        }
    }
}

/// The pixmap-space bounds of an item: `[min_x, min_y, max_x, max_y]`.
pub fn pixel_bounds(item: &Item, view: Transform) -> [f32; 4] {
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
    [min_x, min_y, max_x, max_y]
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

/// The mask an item needs: its frame clip (scene space) combined with the knock-out hole (item
/// space). `None` if it needs neither.
fn item_mask(width: u32, height: u32, item: &Item, view: Transform, transform: Transform) -> Option<Mask> {
    if item.clip.is_none() && item.knockout.is_none() {
        return None;
    }
    let mut mask: Option<Mask> = None;
    if let Some(clip) = item.clip {
        let path = tiny_skia::PathBuilder::from_rect(clip);
        match &mut mask {
            Some(m) => m.intersect_path(&path, tiny_skia::FillRule::Winding, true, view),
            None => {
                let mut m = Mask::new(width, height)?;
                m.fill_path(&path, tiny_skia::FillRule::Winding, true, view);
                mask = Some(m);
            }
        }
    }
    if let Some(hole) = item.knockout {
        let mut m = match mask {
            Some(m) => m,
            None => {
                let mut m = Mask::new(width, height)?;
                let full = tiny_skia::Rect::from_xywh(0.0, 0.0, width as f32, height as f32)?;
                m.fill_path(
                    &tiny_skia::PathBuilder::from_rect(full),
                    tiny_skia::FillRule::Winding,
                    false,
                    Transform::identity(),
                );
                m
            }
        };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.push_rect(tiny_skia::Rect::from_ltrb(-1.0e5, -1.0e5, 1.0e5, 1.0e5)?);
        pb.push_rect(hole);
        m.intersect_path(&pb.finish()?, tiny_skia::FillRule::EvenOdd, true, transform);
        mask = Some(m);
    }
    mask
}

fn paint_for(color: Rgba, opacity: f32) -> Paint<'static> {
    let c = color.to_skia();
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(tiny_skia::Color::from_rgba(c.red(), c.green(), c.blue(), c.alpha() * opacity).unwrap_or(c));
    paint
}

fn draw_path(
    pixmap: &mut PixmapMut<'_>,
    sp: &StyledPath,
    transform: Transform,
    opacity: f32,
    mask: Option<&Mask>,
    color: impl Fn(Rgba) -> Rgba,
) {
    if let Some((c, rule)) = sp.fill {
        let paint = paint_for(color(c), opacity);
        pixmap.fill_path(&sp.path, &paint, rule, transform, mask);
    }
    if let Some(stroke) = &sp.stroke {
        let paint = paint_for(color(stroke.color), opacity);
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

/// A rounded rectangle path `(0, 0, w, h)` with corner radius `r` (a plain rectangle for `r == 0`).
pub(crate) fn rounded_rect_path(w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.0 {
        pb.push_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, w, h)?);
    } else {
        // cubic approximation of a quarter circle
        let k = r * 0.552_284_8;
        pb.move_to(r, 0.0);
        pb.line_to(w - r, 0.0);
        pb.cubic_to(w - r + k, 0.0, w, r - k, w, r);
        pb.line_to(w, h - r);
        pb.cubic_to(w, h - r + k, w - r + k, h, w - r, h);
        pb.line_to(r, h);
        pb.cubic_to(r - k, h, 0.0, h - r + k, 0.0, h - r);
        pb.line_to(0.0, r);
        pb.cubic_to(0.0, r - k, r - k, 0.0, r, 0.0);
        pb.close();
    }
    pb.finish()
}

/// Maps image pixels to element-local coordinates, including the crop and mirroring.
pub(crate) fn image_transform(image: &ImagePaint, pixmap_size: (u32, u32)) -> Transform {
    let (pw, ph) = (pixmap_size.0 as f32, pixmap_size.1 as f32);
    // The crop is in the image's natural size, which the decoded pixels may not have.
    let (nw, nh) = image.crop_natural.unwrap_or((pw, ph));
    let [cx, cy, cw, ch] =
        image.crop.map_or([0.0, 0.0, pw, ph], |[x, y, w, h]| [x * pw / nw, y * ph / nh, w * pw / nw, h * ph / nh]);
    let (sx, sy) = (image.width / cw.max(1e-6), image.height / ch.max(1e-6));
    let to_local = Transform::from_row(sx, 0.0, 0.0, sy, -cx * sx, -cy * sy);
    let (fx, fy) = (if image.flip.0 { -1.0 } else { 1.0 }, if image.flip.1 { -1.0 } else { 1.0 });
    let flip = Transform::from_translate(image.width / 2.0, image.height / 2.0)
        .pre_scale(fx, fy)
        .pre_translate(-image.width / 2.0, -image.height / 2.0);
    flip.pre_concat(to_local)
}

fn draw_image(
    pixmap: &mut PixmapMut<'_>,
    image: &ImagePaint,
    transform: Transform,
    opacity: f32,
    mask: Option<&Mask>,
    look: Look,
) {
    let Some(path) = rounded_rect_path(image.width, image.height, image.radius) else { return };
    match image.pixels(look.theme, transform) {
        None => {
            // Excalidraw's canvas placeholder colour (filtered in the dark theme like the canvas).
            let paint = paint_for(look.color(Rgba { r: 0xE7, g: 0xE7, b: 0xE7, a: 255 }), opacity);
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, mask);
        }
        Some(pm) => {
            let shader_transform = image_transform(image, (pm.width(), pm.height()));
            let paint = Paint {
                anti_alias: true,
                shader: tiny_skia::Pattern::new(
                    tiny_skia::Pixmap::as_ref(&pm),
                    tiny_skia::SpreadMode::Pad,
                    tiny_skia::FilterQuality::Bicubic,
                    opacity,
                    shader_transform,
                ),
                ..Paint::default()
            };
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, transform, mask);
        }
    }
}
