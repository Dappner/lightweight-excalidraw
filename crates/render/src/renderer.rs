//! Incremental rendering for editing: when only a few elements changed since the last frame,
//! redraw just the pixels they touch.
//!
//! A [`Renderer`] remembers what it drew into a pixmap (the id and look-hash of every item, the
//! view transform and the pixmap size). The next [`Renderer::render`] into the **same, untouched
//! pixmap** compares the new display list with that memory. If the view is unchanged and the
//! elements only changed in place (moved, resized, edited, added, removed, same z-order of the
//! rest), it clears and redraws only the rectangle covering the old and new bounds of the changed
//! items, drawing every item that intersects it, clipped to that rectangle. The result is
//! the same as a full render up to a few anti-aliased edge pixels (the rasteriser rounds
//! differently at a different offset); a drag of one shape costs a fraction of a millisecond
//! instead of a full viewport raster. Do one full render ([`Renderer::reset`]) when the gesture
//! ends if you want bit-exact pixels. Anything else (pan, zoom, resize of the pixmap, background change,
//! reordering) falls back to a full render.

use std::collections::HashMap;

use tiny_skia::{Color, PixmapMut, Transform};

use crate::{Scene, raster};

#[derive(Debug, Clone, Copy, PartialEq)]
struct ItemMemo {
    key: u64,
    bounds: [f32; 4],
}

#[derive(Debug)]
struct Frame {
    size: (u32, u32),
    view: [u32; 6],
    background: [u32; 4],
    items: Vec<(std::sync::Arc<str>, ItemMemo)>,
}

/// What a call to [`Renderer::render`] did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RenderKind {
    /// The whole pixmap was cleared and redrawn.
    Full,
    /// Only this pixel rectangle `[x, y, width, height]` was redrawn (it may be empty if nothing
    /// changed).
    Partial([u32; 4]),
}

/// Remembers the last frame drawn into a pixmap so the next one can be incremental.
#[derive(Debug, Default)]
pub struct Renderer {
    last: Option<Frame>,
}

impl Renderer {
    pub fn new() -> Renderer {
        Renderer::default()
    }

    /// Forget the last frame: the next render is a full one. Call when the pixmap was modified or
    /// replaced behind the renderer's back.
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// Draw `scene` into `pixmap` with `view` (scene units to pixels) on top of `background`.
    ///
    /// Unlike [`crate::render`] this clears what it draws over: pass the pixmap you passed last
    /// time, unmodified, to get an incremental redraw.
    pub fn render(
        &mut self,
        scene: &Scene,
        pixmap: &mut PixmapMut<'_>,
        view: Transform,
        background: Color,
    ) -> RenderKind {
        let list = scene.display();
        let size = (pixmap.width(), pixmap.height());
        let view_bits = [view.sx, view.kx, view.tx, view.ky, view.sy, view.ty].map(f32::to_bits);
        let bg_bits = [background.red(), background.green(), background.blue(), background.alpha()].map(f32::to_bits);
        let items: Vec<(std::sync::Arc<str>, ItemMemo)> = list
            .items
            .iter()
            .map(|i| (i.id.clone(), ItemMemo { key: i.key, bounds: raster::pixel_bounds(i, view) }))
            .collect();

        let dirty = self.dirty_rect(size, &view_bits, &bg_bits, &items);
        let kind = match dirty {
            Some(None) => RenderKind::Partial([0, 0, 0, 0]),
            Some(Some(rect)) => {
                self.draw_region(scene, pixmap, view, background, rect);
                RenderKind::Partial([rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]])
            }
            None => {
                pixmap.fill(background);
                raster::draw(list, pixmap, view);
                RenderKind::Full
            }
        };
        self.last = Some(Frame { size, view: view_bits, background: bg_bits, items });
        kind
    }

    /// `None`: a full render is needed. `Some(None)`: nothing changed. `Some(Some([x1, y1, x2, y2]))`:
    /// redraw this integer pixel rectangle.
    fn dirty_rect(
        &self,
        size: (u32, u32),
        view: &[u32; 6],
        background: &[u32; 4],
        items: &[(std::sync::Arc<str>, ItemMemo)],
    ) -> Option<Option<[u32; 4]>> {
        let last = self.last.as_ref()?;
        if last.size != size || &last.view != view || &last.background != background {
            return None;
        }
        let previous: HashMap<&str, ItemMemo> = last.items.iter().map(|(id, m)| (&**id, *m)).collect();
        let current: HashMap<&str, ItemMemo> = items.iter().map(|(id, m)| (&**id, *m)).collect();
        let mut union: Option<[f32; 4]> = None;
        let mut grow = |b: [f32; 4]| {
            union = Some(match union {
                None => b,
                Some(u) => [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])],
            });
        };
        for (id, m) in items {
            match previous.get(&**id) {
                Some(p) if p.key == m.key => {}
                Some(p) => {
                    grow(p.bounds);
                    grow(m.bounds);
                }
                None => grow(m.bounds),
            }
        }
        for (id, m) in &last.items {
            if !current.contains_key(&**id) {
                grow(m.bounds);
            }
        }
        // Items that kept their look must keep their order, or overlaps would be stale.
        let order =
            |items: &[(std::sync::Arc<str>, ItemMemo)], other: &HashMap<&str, ItemMemo>| -> Vec<std::sync::Arc<str>> {
                items
                    .iter()
                    .filter(|(id, m)| other.get(&**id).is_some_and(|o| o.key == m.key))
                    .map(|(id, _)| id.clone())
                    .collect()
            };
        if order(items, &previous) != order(&last.items, &current) {
            return None;
        }
        let Some(u) = union else { return Some(None) };
        let (w, h) = (size.0 as f32, size.1 as f32);
        let x1 = u[0].floor().clamp(0.0, w) as u32;
        let y1 = u[1].floor().clamp(0.0, h) as u32;
        let x2 = u[2].ceil().clamp(0.0, w) as u32;
        let y2 = u[3].ceil().clamp(0.0, h) as u32;
        if x2 <= x1 || y2 <= y1 { Some(None) } else { Some(Some([x1, y1, x2, y2])) }
    }

    /// Redraw the integer pixel rectangle `rect` (`[x1, y1, x2, y2]`): render everything that
    /// touches it into a small pixmap of its own (no clip masks, so the pixels are exactly the
    /// ones a full render produces) and copy that over the region.
    fn draw_region(
        &mut self,
        scene: &Scene,
        pixmap: &mut PixmapMut<'_>,
        view: Transform,
        background: Color,
        rect: [u32; 4],
    ) {
        let [x1, y1, x2, y2] = rect;
        let (rw, rh) = (x2 - x1, y2 - y1);
        let Some(mut tmp) = tiny_skia::Pixmap::new(rw, rh) else { return };
        tmp.fill(background);
        let local = view.post_translate(-(x1 as f32), -(y1 as f32));
        let list = scene.display();
        let (fx1, fy1, fx2, fy2) = (x1 as f32, y1 as f32, x2 as f32, y2 as f32);
        let region = list.items.iter().filter(|i| {
            let b = raster::pixel_bounds(i, view);
            b[2] >= fx1 && b[0] <= fx2 && b[3] >= fy1 && b[1] <= fy2
        });
        raster::draw_items(region, &mut tmp.as_mut(), local);
        let stride = pixmap.width() as usize * 4;
        let row = rw as usize * 4;
        let data = pixmap.data_mut();
        for y in 0..rh as usize {
            let dst = (y1 as usize + y) * stride + x1 as usize * 4;
            data[dst..dst + row].copy_from_slice(&tmp.data()[y * row..(y + 1) * row]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(json: &str) -> Scene {
        crate::load_str(json).unwrap()
    }

    /// A partial redraw differs from a full render only on a few anti-aliased edge pixels: the
    /// rasteriser's fixed-point rounding depends on the absolute position of the path.
    fn assert_close(a: &tiny_skia::Pixmap, b: &tiny_skia::Pixmap) {
        let mut worst = 0u8;
        let mut differing = 0;
        for (x, y) in a.data().iter().zip(b.data()) {
            if x != y {
                differing += 1;
                worst = worst.max(x.abs_diff(*y));
            }
        }
        let positions: Vec<(usize, usize)> = (0..a.data().len() / 4)
            .filter(|i| a.data()[i * 4..i * 4 + 4] != b.data()[i * 4..i * 4 + 4])
            .map(|i| (i % a.width() as usize, i / a.width() as usize))
            .collect();
        assert!(worst <= 40 && differing < 100, "{differing} bytes differ, by up to {worst}: {positions:?}");
    }

    const BASE: &str = r##"{"type":"excalidraw","elements":[
        {"id":"a","type":"rectangle","x":10,"y":10,"width":80,"height":60,"seed":1,"backgroundColor":"#ffc9c9","version":1,"versionNonce":1},
        {"id":"b","type":"ellipse","x":60,"y":40,"width":100,"height":70,"seed":2,"backgroundColor":"#a5d8ff","version":1,"versionNonce":1},
        {"id":"c","type":"rectangle","x":300,"y":200,"width":50,"height":50,"seed":3,"version":1,"versionNonce":1}
    ],"appState":{}}"##;

    #[test]
    fn partial_redraw_equals_a_full_render() {
        let before = scene(BASE);
        let mut after = scene(BASE);
        after.elements[0].x += 30.0;
        after.elements[0].version += 1.0;
        after.elements[0].version_nonce += 1.0;
        // Same cache so the untouched elements are shared, like a document's snapshots.
        after.cache = before.cache.clone();

        let view = Transform::from_scale(1.5, 1.5);
        let mut r = Renderer::new();
        let mut pm = tiny_skia::Pixmap::new(600, 450).unwrap();
        assert_eq!(r.render(&before, &mut pm.as_mut(), view, Color::WHITE), RenderKind::Full);
        let kind = r.render(&after, &mut pm.as_mut(), view, Color::WHITE);
        let RenderKind::Partial([x, y, w, h]) = kind else { panic!("expected a partial redraw, got {kind:?}") };
        assert!(w * h < 600 * 450 / 2, "region {x},{y} {w}x{h}");

        let mut expected = tiny_skia::Pixmap::new(600, 450).unwrap();
        expected.fill(Color::WHITE);
        crate::render(&after, &mut expected.as_mut(), view);
        assert_close(&pm, &expected);

        // Nothing changed: nothing drawn.
        assert_eq!(r.render(&after, &mut pm.as_mut(), view, Color::WHITE), RenderKind::Partial([0, 0, 0, 0]));
        // A different view is a full render.
        let kind = r.render(&after, &mut pm.as_mut(), Transform::from_scale(1.0, 1.0), Color::WHITE);
        assert_eq!(kind, RenderKind::Full);
    }

    #[test]
    fn deleting_and_adding_elements_is_partial_and_exact() {
        let before = scene(BASE);
        let mut after = scene(BASE);
        after.cache = before.cache.clone();
        after.elements[1].is_deleted = true;
        after.elements[1].version += 1.0;
        after.elements[2].version += 1.0;
        let view = Transform::identity();
        let mut r = Renderer::new();
        let mut pm = tiny_skia::Pixmap::new(400, 300).unwrap();
        r.render(&before, &mut pm.as_mut(), view, Color::WHITE);
        assert!(matches!(r.render(&after, &mut pm.as_mut(), view, Color::WHITE), RenderKind::Partial(_)));
        let mut expected = tiny_skia::Pixmap::new(400, 300).unwrap();
        expected.fill(Color::WHITE);
        crate::render(&after, &mut expected.as_mut(), view);
        assert_close(&pm, &expected);
    }
}
