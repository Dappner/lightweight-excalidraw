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
//! ends if you want bit-exact pixels. Anything else (pan, zoom, resize of the pixmap, background,
//! theme or grid change, reordering) falls back to a full render.
//!
//! This is the editor's canvas: [`CanvasOptions`] add what excalidraw.com's canvas has and an
//! export doesn't, the theme and the grid. Frame names are left out: excalidraw.com shows them
//! as HTML labels over the canvas (`renderFrameNames`), 14px on screen at any zoom, so the app
//! draws them over the pixmap ([`crate::Scene`] exports still carry them as text).

use std::collections::HashMap;

use tiny_skia::{Color, PixmapMut, Transform};

use crate::{Scene, grid::Grid, raster, theme::Theme};

/// How the canvas is drawn beyond the scene itself.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CanvasOptions {
    pub theme: Theme,
    /// The grid, drawn over the background and under the elements, when grid mode is on.
    pub grid: Option<Grid>,
}

impl CanvasOptions {
    fn look(&self) -> raster::Look {
        raster::Look { theme: self.theme }
    }

    /// Everything but the scene that decides the pixels.
    fn bits(&self, background: Color) -> [u32; 9] {
        let b = [background.red(), background.green(), background.blue(), background.alpha()].map(f32::to_bits);
        let g = self.grid.map_or([u32::MAX; 3], |g| g.bits());
        [b[0], b[1], b[2], b[3], u32::from(self.theme.is_dark()), g[0], g[1], g[2], u32::from(self.grid.is_some())]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ItemMemo {
    key: u64,
    bounds: [f32; 4],
}

#[derive(Debug)]
struct Frame {
    size: (u32, u32),
    view: [u32; 6],
    background: [u32; 9],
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

/// The part of a frame that differs from the one before it. See [`Renderer::patch`].
#[derive(Debug)]
pub struct Patch {
    /// The pixel rectangle `[x, y, width, height]` that changed; empty if nothing did.
    pub rect: [u32; 4],
    /// Its pixels; `None` when the rectangle is empty.
    pub pixels: Option<tiny_skia::Pixmap>,
}

/// Remembers the last frame drawn into a pixmap so the next one can be incremental.
#[derive(Debug, Default)]
pub struct Renderer {
    last: Option<Frame>,
    cache: crate::raster_cache::RasterCache,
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

    /// Discard rasterized elements when switching documents.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Reduce the element cache when the render worker becomes idle.
    pub fn trim_cache(&mut self) {
        self.cache.trim();
    }

    /// Draw `scene` into `pixmap` with `view` (scene units to pixels) on top of its background
    /// ([`Scene::canvas_background`] in the theme of `opts`) and the grid.
    ///
    /// Unlike [`crate::render`] this clears what it draws over: pass the pixmap you passed last
    /// time, unmodified, to get an incremental redraw.
    pub fn render(
        &mut self,
        scene: &Scene,
        pixmap: &mut PixmapMut<'_>,
        view: Transform,
        opts: &CanvasOptions,
    ) -> RenderKind {
        let size = (pixmap.width(), pixmap.height());
        if let Some(patch) = self.patch(scene, size, view, opts) {
            let [x, y, w, h] = patch.rect;
            if let Some(pixels) = &patch.pixels {
                let stride = size.0 as usize * 4;
                let row = w as usize * 4;
                let data = pixmap.data_mut();
                for line in 0..h as usize {
                    let dst = (y as usize + line) * stride + x as usize * 4;
                    data[dst..dst + row].copy_from_slice(&pixels.data()[line * row..(line + 1) * row]);
                }
            }
            return RenderKind::Partial(patch.rect);
        }
        let background = scene.canvas_background(opts.theme);
        pixmap.fill(background);
        if let Some(grid) = &opts.grid {
            crate::grid::draw(pixmap, view, grid, opts.theme);
        }
        self.cache.prepare(view);
        crate::tiles::draw(scene, pixmap, view, opts.look(), &self.cache);
        self.last = Some(self.memo(scene, size, view, opts));
        RenderKind::Full
    }

    /// The incremental redraw alone, for a caller that keeps no pixmap between frames: the pixels
    /// that changed since the last frame of the same `size` and `view`, to be copied over what
    /// that frame left. `None` when the frame can't be incremental (see the module docs): then
    /// [`Renderer::render`] into a pixmap of `size` draws the whole frame, and the next call here
    /// builds on it.
    pub fn patch(&mut self, scene: &Scene, size: (u32, u32), view: Transform, opts: &CanvasOptions) -> Option<Patch> {
        let last = self.last.as_ref()?;
        if last.size != size
            || last.view != view_bits(view)
            || last.background != opts.bits(scene.canvas_background(opts.theme))
        {
            return None;
        }
        let frame = self.memo(scene, size, view, opts);
        let dirty = self.dirty_rect(size, &frame.items)?;
        self.last = Some(frame);
        if dirty.is_some() {
            self.cache.prepare(view);
        }
        Some(match dirty {
            None => Patch { rect: [0, 0, 0, 0], pixels: None },
            Some(rect) => Patch {
                rect: [rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]],
                pixels: draw_region(scene, view, opts, rect, &self.cache),
            },
        })
    }

    /// What a frame of `scene` looks like, to compare the next one with.
    fn memo(&self, scene: &Scene, size: (u32, u32), view: Transform, opts: &CanvasOptions) -> Frame {
        let items = canvas_items(scene.display())
            .map(|i| (i.id.clone(), ItemMemo { key: i.key, bounds: raster::pixel_bounds(i, view) }))
            .collect();
        Frame { size, view: view_bits(view), background: opts.bits(scene.canvas_background(opts.theme)), items }
    }

    /// `None`: a full render is needed. `Some(None)`: nothing changed. `Some(Some([x1, y1, x2, y2]))`:
    /// redraw this integer pixel rectangle.
    fn dirty_rect(&self, size: (u32, u32), items: &[(std::sync::Arc<str>, ItemMemo)]) -> Option<Option<[u32; 4]>> {
        let last = self.last.as_ref()?;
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
}

fn view_bits(view: Transform) -> [u32; 6] {
    [view.sx, view.kx, view.tx, view.ky, view.sy, view.ty].map(f32::to_bits)
}

/// The pixels of the integer rectangle `rect` (`[x1, y1, x2, y2]`): everything that touches it,
/// rendered into a small pixmap of its own with the same canvas layers as a full frame.
fn draw_region(
    scene: &Scene,
    view: Transform,
    opts: &CanvasOptions,
    rect: [u32; 4],
    cache: &crate::raster_cache::RasterCache,
) -> Option<tiny_skia::Pixmap> {
    let [x1, y1, x2, y2] = rect;
    let mut tmp = tiny_skia::Pixmap::new(x2 - x1, y2 - y1)?;
    tmp.fill(scene.canvas_background(opts.theme));
    let local = view.post_translate(-(x1 as f32), -(y1 as f32));
    if let Some(grid) = &opts.grid {
        crate::grid::draw(&mut tmp.as_mut(), local, grid, opts.theme);
    }
    crate::tiles::draw(scene, &mut tmp.as_mut(), local, opts.look(), cache);
    Some(tmp)
}

/// The items the canvas draws: all but the frame names.
fn canvas_items(list: &crate::display::DisplayList) -> impl Iterator<Item = &crate::display::Item> {
    list.items.iter().filter(|i| !i.frame_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHT: CanvasOptions = CanvasOptions { theme: Theme::Light, grid: None };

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
        assert_eq!(r.render(&before, &mut pm.as_mut(), view, &LIGHT), RenderKind::Full);
        let kind = r.render(&after, &mut pm.as_mut(), view, &LIGHT);
        let RenderKind::Partial([x, y, w, h]) = kind else { panic!("expected a partial redraw, got {kind:?}") };
        assert!(w * h < 600 * 450 / 2, "region {x},{y} {w}x{h}");

        let mut expected = tiny_skia::Pixmap::new(600, 450).unwrap();
        expected.fill(Color::WHITE);
        crate::render(&after, &mut expected.as_mut(), view);
        assert_close(&pm, &expected);

        // Nothing changed: nothing drawn.
        assert_eq!(r.render(&after, &mut pm.as_mut(), view, &LIGHT), RenderKind::Partial([0, 0, 0, 0]));
        // A different view is a full render.
        let kind = r.render(&after, &mut pm.as_mut(), Transform::from_scale(1.0, 1.0), &LIGHT);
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
        r.render(&before, &mut pm.as_mut(), view, &LIGHT);
        assert!(matches!(r.render(&after, &mut pm.as_mut(), view, &LIGHT), RenderKind::Partial(_)));
        let mut expected = tiny_skia::Pixmap::new(400, 300).unwrap();
        expected.fill(Color::WHITE);
        crate::render(&after, &mut expected.as_mut(), view);
        assert_close(&pm, &expected);
    }

    /// A dark canvas with the grid: a partial redraw matches the full frame (the grid's dashes
    /// are anchored in scene space), and a change of theme or grid is a full render.
    #[test]
    fn theme_and_grid_partial_redraws_match_and_changes_redraw_everything() {
        let before = scene(BASE);
        let mut after = scene(BASE);
        after.elements[0].x += 30.0;
        after.elements[0].version += 1.0;
        after.cache = before.cache.clone();
        let opts = CanvasOptions { theme: Theme::Dark, grid: Some(Grid { size: 20.0, step: 5, zoom: 1.5 }) };
        let view = Transform::from_row(1.5, 0.0, 0.0, 1.5, 7.0, 3.0);
        let mut r = Renderer::new();
        let mut pm = tiny_skia::Pixmap::new(600, 450).unwrap();
        assert_eq!(r.render(&before, &mut pm.as_mut(), view, &opts), RenderKind::Full);
        // The background is #ffffff through the theme filter.
        assert_eq!(pm.pixel(599, 449).unwrap().demultiply().red(), 0x12);
        assert!(matches!(r.render(&after, &mut pm.as_mut(), view, &opts), RenderKind::Partial(_)));
        let mut expected = tiny_skia::Pixmap::new(600, 450).unwrap();
        let mut fresh = Renderer::new();
        fresh.render(&after, &mut expected.as_mut(), view, &opts);
        assert_close(&pm, &expected);

        let light = CanvasOptions { theme: Theme::Light, ..opts };
        assert_eq!(r.render(&after, &mut pm.as_mut(), view, &light), RenderKind::Full);
        assert_eq!(r.render(&after, &mut pm.as_mut(), view, &LIGHT), RenderKind::Full, "the grid went away");
    }

    /// The editor's frame names are HTML labels on excalidraw.com, not canvas: the canvas has
    /// the frame's outline (filtered in the dark theme) and no name.
    #[test]
    fn the_canvas_leaves_frame_names_to_the_app() {
        let s = scene(
            r##"{"type":"excalidraw","elements":[{"id":"f","type":"frame","x":20,"y":40,"width":200,"height":100,
            "seed":1,"name":"MMMMMMMM","strokeColor":"#bbb","strokeWidth":2,"roughness":0}],"appState":{}}"##,
        );
        for theme in [Theme::Light, Theme::Dark] {
            let mut pm = tiny_skia::Pixmap::new(260, 160).unwrap();
            Renderer::new().render(&s, &mut pm.as_mut(), Transform::identity(), &CanvasOptions { theme, grid: None });
            let background = pm.pixel(0, 0).unwrap();
            assert!(
                (20..120).flat_map(|x| (20..37).map(move |y| (x, y))).all(|(x, y)| pm.pixel(x, y) == Some(background)),
                "no name above the frame ({theme:?})"
            );
            if theme == Theme::Dark {
                let outline = pm.pixel(120, 40).unwrap().demultiply();
                // #bbbbbb through the filter: 0.93 - 0.86 * 187 / 255 = 0.3; * 255 = 76.4 -> 76.
                assert_eq!([outline.red(), outline.green(), outline.blue()], [76, 76, 76]);
            }
        }
        // An export draws it.
        let mut pm = tiny_skia::Pixmap::new(260, 160).unwrap();
        crate::render(&s, &mut pm.as_mut(), Transform::identity());
        assert!(
            (20..120).flat_map(|x| (20..37).map(move |y| (x, y))).any(|(x, y)| pm.pixel(x, y).unwrap().alpha() > 0)
        );
    }

    /// Embedded photos are not inverted: on the dark canvas a white image stays light (white
    /// through `IMAGE_INVERT_FILTER` and the canvas filter is #ededed) while a white rectangle
    /// goes dark (#121212). The light theme draws the image as it is.
    #[test]
    fn dark_images_keep_their_colours() {
        use base64::Engine;
        let mut png = tiny_skia::Pixmap::new(8, 8).unwrap();
        png.fill(Color::from_rgba8(255, 0, 0, 255));
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.encode_png().unwrap())
        );
        let s = scene(&format!(
            r##"{{"type":"excalidraw","elements":[
            {{"id":"i","type":"image","x":10,"y":10,"width":40,"height":40,"seed":1,"fileId":"f","status":"saved","scale":[1,1]}},
            {{"id":"r","type":"rectangle","x":60,"y":10,"width":40,"height":40,"seed":2,"backgroundColor":"#ffffff","fillStyle":"solid","strokeColor":"transparent","roughness":0}}],
            "appState":{{"viewBackgroundColor":"#ffffff"}},
            "files":{{"f":{{"mimeType":"image/png","id":"f","dataURL":"{url}"}}}}}}"##
        ));
        let px = |pm: &tiny_skia::Pixmap, x, y| {
            let p = pm.pixel(x, y).unwrap().demultiply();
            [p.red(), p.green(), p.blue()]
        };
        for (theme, image, rect) in
            [(Theme::Light, [255, 0, 0], [255, 255, 255]), (Theme::Dark, [173, 74, 74], [18, 18, 18])]
        {
            let mut pm = tiny_skia::Pixmap::new(120, 60).unwrap();
            Renderer::new().render(&s, &mut pm.as_mut(), Transform::identity(), &CanvasOptions { theme, grid: None });
            assert_eq!(px(&pm, 30, 30), image, "{theme:?} image");
            assert_eq!(px(&pm, 80, 30), rect, "{theme:?} rectangle");
        }
        // The export's dark mode draws images the same way.
        let opts = crate::ExportOptions { theme: Theme::Dark, padding: 0.0, ..Default::default() };
        let pm = crate::render_to_pixmap(&s, &opts).unwrap();
        assert_eq!(px(&pm, 20, 20), [173, 74, 74]);
        let svg = crate::render_to_svg(&s, &opts);
        assert!(svg.contains(r#"filter="invert(93%) hue-rotate(180deg)""#), "the root is filtered");
        assert!(svg.contains(r#"filter="invert(100%) hue-rotate(180deg) saturate(1.25)""#), "images are reverted");
        assert!(!crate::render_to_svg(&s, &Default::default()).contains("filter="));
    }
}
