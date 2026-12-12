//! The `tiny-skia` backend: paints a [`DisplayList`] into a pixmap.

use std::collections::{HashMap, hash_map::Entry};

use tiny_skia::{
    FillRule, IntRect, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, PixmapMut, Rect, Stroke, StrokeDash,
    Transform,
};

use crate::{
    color::Rgba,
    display::{DisplayList, ImagePaint, Item, StyledPath, transformed_bounds},
    raster_cache::RasterCache,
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
    pub(crate) fn item_color(self, item: &Item, c: Rgba) -> Rgba {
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
    warm_images(&items, view, look, false);
    for item in items {
        let transform = view.pre_concat(item.transform);
        let mask = item_mask(pixmap.width(), pixmap.height(), item, view, transform);
        draw_item(item, pixmap, transform, mask.as_ref(), look);
    }
}

pub(crate) fn warm_images(items: &[&Item], view: Transform, look: Look, tiled: bool) {
    // The images among them are decoded first, side by side.
    let images: Vec<_> = items
        .iter()
        .filter_map(|item| {
            let image = item.image.as_ref()?;
            Some((image.source.as_ref()?, look.theme.is_dark(), image.scale(view.pre_concat(item.transform))))
        })
        .collect();
    crate::image::warm(&images, tiled);
}

/// Draw canvas items after culling and warming their images.
pub(crate) fn draw_visible(
    items: &[&Item],
    pixmap: &mut PixmapMut<'_>,
    view: Transform,
    look: Look,
    cache: Option<&RasterCache>,
) {
    let size = (pixmap.width(), pixmap.height());
    let mut clips = FrameMasks::new(size);
    let mut scratch = Vec::new();
    for &item in items {
        let transform = view.pre_concat(item.transform);
        if cache.is_some_and(|cache| cache.draw(item, pixmap, transform, look)) {
            continue;
        }
        if item.clip.is_none() && item.knockout.is_none() {
            draw_item(item, pixmap, transform, None, look);
            continue;
        }
        let Some(region) = pixel_rect(pixel_bounds(item, view), size) else { continue };
        let mut frame = None;
        if let Some(clip) = item.clip {
            let b = transformed_bounds(clip, view, 0.0);
            let bounds = [b.min_x, b.min_y, b.max_x, b.max_y];
            let inside = view.kx == 0.0
                && view.ky == 0.0
                && b.min_x <= region.left() as f32
                && b.min_y <= region.top() as f32
                && b.max_x >= region.right() as f32
                && b.max_y >= region.bottom() as f32;
            if !inside {
                let Some(frame_region) = pixel_rect(bounds, size) else { continue };
                let Some(overlap) = region.intersect(&frame_region) else { continue };
                // Keep the drawing region at the item bounds so the rasterizer can flatten
                // its curves before the frame mask clips them.
                frame = Some((clip, frame_region, overlap));
            }
        }
        let local = transform.post_translate(-(region.x() as f32), -(region.y() as f32));
        let mut mask = Mask::new(region.width(), region.height()).expect("non-empty mask region");
        if let Some((clip, frame_region, overlap)) = frame {
            clips.fill_item(&mut mask, region, clip, frame_region, overlap, view);
        }
        if let Some(path) = item.knockout.and_then(knockout_path) {
            if frame.is_some() {
                mask.intersect_path(&path, FillRule::EvenOdd, true, local);
            } else {
                mask.fill_path(&path, FillRule::EvenOdd, true, local);
            }
        } else if frame.is_none() {
            // Preserve tiny-skia's masked blend for children wholly inside their frame.
            mask.data_mut().fill(255);
        }
        draw_in_region(pixmap, region, &mut scratch, |target| {
            draw_item(item, target, local, Some(&mask), look);
        });
    }
}

fn draw_item(item: &Item, pixmap: &mut PixmapMut<'_>, transform: Transform, mask: Option<&Mask>, look: Look) {
    if let Some(image) = &item.image {
        draw_image(pixmap, image, transform, item.opacity, mask, look);
    }
    for path in item.paths.iter() {
        draw_path(pixmap, path, transform, item.opacity, mask, |c| look.item_color(item, c));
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

pub(crate) fn visible(item: &Item, view: Transform, pw: f32, ph: f32) -> bool {
    let [min_x, min_y, max_x, max_y] = pixel_bounds(item, view);
    max_x >= 0.0 && max_y >= 0.0 && min_x <= pw && min_y <= ph
}

fn pixel_rect([left, top, right, bottom]: [f32; 4], (width, height): (u32, u32)) -> Option<IntRect> {
    // Leave room for antialiasing even at a zoom where the scene-space bounds margin is subpixel.
    IntRect::from_ltrb(
        (left.floor() as i32).saturating_sub(2).max(0),
        (top.floor() as i32).saturating_sub(2).max(0),
        (right.ceil() as i32).saturating_add(2).min(width as i32),
        (bottom.ceil() as i32).saturating_add(2).min(height as i32),
    )
}

/// Frame mask coverage shared by siblings in this draw. Keep the total at most one byte per
/// destination pixel even if many overlapping frames each cover the whole viewport.
struct FrameMasks {
    cached: HashMap<[u32; 4], Mask>,
    remaining: usize,
}

impl FrameMasks {
    fn new((width, height): (u32, u32)) -> Self {
        Self { cached: HashMap::new(), remaining: width as usize * height as usize }
    }

    fn fill_item(
        &mut self,
        mask: &mut Mask,
        region: IntRect,
        clip: Rect,
        frame: IntRect,
        overlap: IntRect,
        view: Transform,
    ) {
        let key = [clip.left(), clip.top(), clip.right(), clip.bottom()].map(f32::to_bits);
        let area = frame.width() as usize * frame.height() as usize;
        let frame_mask = match self.cached.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) if area <= self.remaining => {
                self.remaining -= area;
                let mut frame_mask = Mask::new(frame.width(), frame.height()).expect("non-empty frame region");
                fill_frame_mask(&mut frame_mask, clip, frame, view);
                entry.insert(frame_mask)
            }
            Entry::Vacant(_) => {
                fill_frame_mask(mask, clip, region, view);
                return;
            }
        };
        let width = overlap.width() as usize;
        let frame_width = frame.width() as usize;
        let item_width = mask.width() as usize;
        let src = (overlap.y() - frame.y()) as usize * frame_width + (overlap.x() - frame.x()) as usize;
        let dst = (overlap.y() - region.y()) as usize * item_width + (overlap.x() - region.x()) as usize;
        for y in 0..overlap.height() as usize {
            let src = src + y * frame_width;
            let dst = dst + y * item_width;
            mask.data_mut()[dst..dst + width].copy_from_slice(&frame_mask.data()[src..src + width]);
        }
    }
}

fn fill_frame_mask(mask: &mut Mask, clip: Rect, region: IntRect, view: Transform) {
    let local = view.post_translate(-(region.x() as f32), -(region.y() as f32));
    mask.fill_path(&PathBuilder::from_rect(clip), FillRule::Winding, true, local);
}

/// tiny-skia needs packed rows for both the mask and destination. Copy the bounded region for
/// a narrow mask, preserving the destination colors for each fill and stroke's masked blend.
fn draw_in_region(
    pixmap: &mut PixmapMut<'_>,
    region: IntRect,
    scratch: &mut Vec<u8>,
    draw: impl FnOnce(&mut PixmapMut<'_>),
) {
    let stride = pixmap.width() as usize * 4;
    let row_bytes = region.width() as usize * 4;
    let start = region.y() as usize * stride + region.x() as usize * 4;
    let len = region.height() as usize * row_bytes;
    let data = pixmap.data_mut();
    if stride == row_bytes {
        draw(&mut PixmapMut::from_bytes(&mut data[start..start + len], region.width(), region.height()).unwrap());
        return;
    }
    if scratch.len() < len {
        scratch.resize(len, 0);
    }
    let scratch = &mut scratch[..len];
    for (y, row) in scratch.chunks_exact_mut(row_bytes).enumerate() {
        let offset = start + y * stride;
        row.copy_from_slice(&data[offset..offset + row_bytes]);
    }
    draw(&mut PixmapMut::from_bytes(scratch, region.width(), region.height()).unwrap());
    for (y, row) in scratch.chunks_exact(row_bytes).enumerate() {
        let offset = start + y * stride;
        data[offset..offset + row_bytes].copy_from_slice(row);
    }
}

/// The mask an item needs: its frame clip (scene space) combined with the knock-out hole (item
/// space). `None` if it needs neither.
fn item_mask(width: u32, height: u32, item: &Item, view: Transform, transform: Transform) -> Option<Mask> {
    if item.clip.is_none() && item.knockout.is_none() {
        return None;
    }
    let mut mask = Mask::new(width, height)?;
    if let Some(clip) = item.clip {
        let path = PathBuilder::from_rect(clip);
        mask.fill_path(&path, FillRule::Winding, true, view);
    }
    if let Some(hole) = item.knockout {
        let path = knockout_path(hole)?;
        // intersect_path allocates and multiplies a second viewport-sized mask. Without
        // a frame clip the base is fully opaque, so the hole path alone is the result.
        if item.clip.is_some() {
            mask.intersect_path(&path, FillRule::EvenOdd, true, transform);
        } else {
            mask.fill_path(&path, FillRule::EvenOdd, true, transform);
        }
    }
    Some(mask)
}

fn knockout_path(hole: Rect) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.push_rect(Rect::from_ltrb(-1.0e5, -1.0e5, 1.0e5, 1.0e5)?);
    pb.push_rect(hole);
    pb.finish()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_canvas_masks_match_frame_and_knockout_coverage() {
        let scene = crate::load_str(include_str!("../../../tests/fixtures/synthetic/frames.excalidraw")).unwrap();
        let mut items: Vec<_> = scene.display().items.iter().filter(|item| item.clip.is_some()).cloned().collect();
        // Make the arrow cross a label hole at the edge of its frame, then along the same path
        // without the frame. A translucent arrow exercises blending over the other children.
        let arrow = items.iter_mut().find(|item| &*item.id == "e124").unwrap();
        arrow.knockout = Rect::from_xywh(240.0, 30.0, 48.0, 25.0);
        arrow.opacity = 0.8;
        let mut standalone = arrow.clone();
        standalone.transform = standalone.transform.post_translate(0.0, 110.0);
        standalone.bounds.min_y += 110.0;
        standalone.bounds.max_y += 110.0;
        standalone.clip = None;
        items.push(standalone);
        let look = Look { theme: Theme::Dark };
        let visible: Vec<_> = items.iter().collect();
        for view in [
            Transform::identity(),
            Transform::from_scale(1.375, 1.375).post_translate(-160.25, -100.75),
            Transform::from_scale(0.625, 0.625).post_rotate(17.0).post_translate(10.375, -16.25),
        ] {
            let mut reference = tiny_skia::Pixmap::new(480, 250).unwrap();
            reference.fill(tiny_skia::Color::from_rgba8(30, 40, 50, 255));
            let mut bounded = reference.clone();
            draw_items(items.iter(), &mut reference.as_mut(), view, look);
            draw_visible(&visible, &mut bounded.as_mut(), view, look, None);
            let mut max_delta = 0;
            let mut different = 0;
            for (a, b) in reference.pixels().iter().zip(bounded.pixels()) {
                if a != b {
                    different += 1;
                    max_delta = max_delta.max(
                        a.red().abs_diff(b.red()).max(a.green().abs_diff(b.green())).max(a.blue().abs_diff(b.blue())),
                    );
                }
            }
            // The rasterizer can round a few antialiased edge pixels differently at a new origin.
            assert!(different < 100 && max_delta <= 40, "{view:?}: {different} pixels differ by up to {max_delta}");
        }
    }

    #[test]
    fn siblings_take_coverage_from_the_same_frame_mask() {
        let clip = Rect::from_xywh(60.25, 90.25, 120.0, 160.0).unwrap();
        let size = (300, 250);
        let view = Transform::from_translate(-10.0, -20.0);
        let frame = pixel_rect([50.25, 70.25, 170.25, 230.25], size).unwrap();
        let mut clips = FrameMasks::new(size);
        for (x, y) in [(49, 69), (165, 227)] {
            let rect = IntRect::from_xywh(x, y, 6, 6).unwrap();
            let mut from_cache = Mask::new(rect.width(), rect.height()).unwrap();
            clips.fill_item(&mut from_cache, rect, clip, frame, rect, view);
            let mut fresh = Mask::new(rect.width(), rect.height()).unwrap();
            fill_frame_mask(&mut fresh, clip, rect, view);
            assert_eq!(from_cache.data(), fresh.data());
        }
        assert_eq!(clips.cached.len(), 1);
        assert_eq!(
            clips.remaining,
            size.0 as usize * size.1 as usize - frame.width() as usize * frame.height() as usize
        );
    }
}
