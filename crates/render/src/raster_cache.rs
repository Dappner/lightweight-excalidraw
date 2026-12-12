//! Bounded device-pixel coverage for reusable canvas paths.
//!
//! Keep each paint's coverage separately, so overlap, draw order, and the pixels already on
//! the canvas all participate in the same opaque source blend as a direct tiny-skia draw.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, OnceLock, RwLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use tiny_skia::{FillRule, LineCap, LineJoin, Mask, Path, PathStroker, PixmapMut, Stroke, StrokeDash, Transform};

use crate::{
    color::Rgba,
    display::{Item, StyledPath, transformed_bounds},
    raster::Look,
    theme::Theme,
};

const SHARDS: usize = 8;
const SHARD_BYTES: usize = 512 * 1024;
const IDLE_SHARD_BYTES: usize = SHARD_BYTES / 4;
const SHARD_ENTRIES: usize = 256;
const MAX_ENTRY_PIXELS: usize = 96 * 1024;
const MAX_PAINTS: usize = 2;

// DrawTiler splits larger surfaces at 4095px, retransforming paths per piece. Keep the direct
// rasterizer for such surfaces and for unbounded device coordinates.
const MAX_CANVAS_SIDE: u32 = 4095;

#[derive(Debug, Default)]
pub(crate) struct RasterCache {
    shards: [RwLock<Shard>; SHARDS],
    view: Option<[u32; 6]>,
    frame: u64,
    active: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Key {
    paths: usize,
    transform: [u32; 6],
    theme: Theme,
    frame_label: bool,
}

#[derive(Debug, Default)]
struct Shard {
    entries: HashMap<Key, Arc<Entry>>,
    bytes: usize,
}

#[derive(Debug)]
struct Entry {
    // Prevent the address in Key from being reused after the geometry is dropped.
    paths: Weak<Vec<StyledPath>>,
    used: AtomicU64,
    plan: Plan,
    pixels: OnceLock<Coverage>,
}

#[derive(Debug)]
struct Coverage {
    /// Top-left in pixels relative to the integer part of the translation.
    origin: [i32; 2],
    layers: Vec<Layer>,
}

#[derive(Debug)]
struct Layer {
    color: [u8; 4],
    samples: Samples,
}

#[derive(Debug)]
enum Samples {
    Dense(Mask),
    Sparse { spans: Vec<Span>, alpha: Vec<u8> },
}

#[derive(Debug)]
struct Span {
    x: u16,
    y: u16,
    start: u32,
    end: u32,
}

impl RasterCache {
    /// Only fill the cache at a scale and phase seen on consecutive frames. Zooming or
    /// moving by fractional pixels keeps using the direct rasterizer.
    pub(crate) fn prepare(&mut self, view: Transform) {
        let bits = transform_bits(view.post_translate(-view.tx.floor(), -view.ty.floor()));
        self.active = self.view == Some(bits);
        self.view = Some(bits);
        self.frame += 1;
    }

    /// Draw an eligible item, or let the caller use the direct path. Pixels live at the
    /// device scale and subpixel phase they were drawn at, and can be reused at integer offsets.
    pub(crate) fn draw(&self, item: &Item, pixmap: &mut PixmapMut<'_>, transform: Transform, look: Look) -> bool {
        if !self.active
            || item.opacity != 1.0
            || item.image.is_some()
            || item.clip.is_some()
            || item.knockout.is_some()
            || item.paths.is_empty()
            || item.paths.len() > MAX_PAINTS
            || pixmap.width() > MAX_CANVAS_SIDE
            || pixmap.height() > MAX_CANVAS_SIDE
            || !transform.is_finite()
            || transform.tx.abs() > MAX_CANVAS_SIDE as f32
            || transform.ty.abs() > MAX_CANVAS_SIDE as f32
        {
            return false;
        }
        let shift = [transform.tx.floor() as i32, transform.ty.floor() as i32];
        let phase = transform.post_translate(-shift[0] as f32, -shift[1] as f32);
        let key = Key {
            paths: Arc::as_ptr(&item.paths) as usize,
            transform: transform_bits(phase),
            theme: look.theme,
            frame_label: item.frame_label,
        };
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        let shard = &self.shards[hash.finish() as usize % SHARDS];

        // Read hits never take the exclusive shard lock. Only workers drawing the same cold
        // entry may wait on each other's raster work.
        let hit = shard.read().unwrap_or_else(|e| e.into_inner()).entries.get(&key).cloned();
        let entry = if let Some(hit) = hit {
            hit
        } else {
            let Some(plan) = Plan::new(item, phase) else { return false };
            if !plan.fits(pixmap, shift) {
                return false;
            }
            let mut shard = shard.write().unwrap_or_else(|e| e.into_inner());
            if let Some(hit) = shard.entries.get(&key) {
                hit.clone()
            } else {
                let bytes = plan.bytes();
                if shard.bytes + bytes > SHARD_BYTES || shard.entries.len() == SHARD_ENTRIES {
                    shard.evict(SHARD_BYTES * 3 / 4, SHARD_ENTRIES * 3 / 4);
                }
                let entry = Arc::new(Entry {
                    paths: Arc::downgrade(&item.paths),
                    used: AtomicU64::new(self.frame),
                    plan,
                    pixels: OnceLock::new(),
                });
                shard.bytes += bytes;
                shard.entries.insert(key, entry.clone());
                entry
            }
        };
        if !entry.plan.fits(pixmap, shift) {
            return false;
        }
        if entry.used.load(Ordering::Relaxed) != self.frame {
            entry.used.store(self.frame, Ordering::Relaxed);
        }
        let coverage = entry.pixels.get_or_init(|| entry.plan.rasterize(item, phase, look));
        coverage.draw(pixmap, shift);
        true
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn trim(&mut self) {
        for shard in &mut self.shards {
            let shard = shard.get_mut().unwrap_or_else(|e| e.into_inner());
            shard.evict(IDLE_SHARD_BYTES, SHARD_ENTRIES / 4);
            shard.entries.shrink_to_fit();
        }
    }
}

fn transform_bits(transform: Transform) -> [u32; 6] {
    [transform.sx, transform.kx, transform.ky, transform.sy, transform.tx, transform.ty].map(f32::to_bits)
}

impl Shard {
    fn evict(&mut self, bytes: usize, entries: usize) {
        self.entries.retain(|_, entry| {
            if entry.paths.strong_count() > 0 {
                true
            } else {
                self.bytes -= entry.plan.bytes();
                false
            }
        });
        if self.bytes <= bytes && self.entries.len() <= entries {
            return;
        }
        let mut oldest: Vec<_> =
            self.entries.iter().map(|(key, entry)| (entry.used.load(Ordering::Relaxed), *key)).collect();
        oldest.sort_unstable_by_key(|&(used, _)| used);
        for (_, key) in oldest {
            if self.bytes <= bytes && self.entries.len() <= entries {
                break;
            }
            self.bytes -= self.entries.remove(&key).unwrap().plan.bytes();
        }
    }
}

#[derive(Debug)]
struct Plan {
    // [left, top, width, height] in device space with only the subpixel translation.
    origin: [i32; 2],
    size: [u32; 2],
    paints: usize,
}

impl Plan {
    fn new(item: &Item, phase: Transform) -> Option<Self> {
        let mut paints = 0;
        let mut bounds = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
        for layer in item.paths.iter() {
            let mut margin = 1.0;
            if let Some((color, _)) = layer.fill {
                if color.a != 255 {
                    return None;
                }
                paints += 1;
            }
            if let Some(stroke) = &layer.stroke {
                let sx = phase.sx.abs() + phase.ky.abs() * 0.5;
                let sy = phase.sy.abs() + phase.kx.abs() * 0.5;
                let stretch = sx.max(sy);
                if stroke.color.a != 255 || !stroke.width.is_finite() || stroke.width * stretch <= 1.0 {
                    return None;
                }
                // Round caps and joins extend by at most half a local stroke width in each
                // direction. Include a device pixel for antialiasing.
                margin += stroke.width * (phase.sx.abs() + phase.kx.abs()).max(phase.sy.abs() + phase.ky.abs()) * 0.5;
                paints += 1;
            }
            let b = transformed_bounds(layer.path.bounds(), phase, margin);
            bounds = [bounds[0].min(b.min_x), bounds[1].min(b.min_y), bounds[2].max(b.max_x), bounds[3].max(b.max_y)];
        }
        if paints == 0 || paints > MAX_PAINTS || bounds.iter().any(|b| b.abs() > MAX_CANVAS_SIDE as f32) {
            return None;
        }
        let [x1, y1, x2, y2] = [bounds[0].floor(), bounds[1].floor(), bounds[2].ceil(), bounds[3].ceil()];
        let size = [(x2 - x1) as u32, (y2 - y1) as u32];
        let pixels = size[0] as usize * size[1] as usize * paints;
        (pixels > 0 && pixels <= MAX_ENTRY_PIXELS && size.into_iter().all(|side| side <= MAX_CANVAS_SIDE))
            .then_some(Self { origin: [x1 as i32, y1 as i32], size, paints })
    }

    fn fits(&self, pixmap: &PixmapMut<'_>, shift: [i32; 2]) -> bool {
        // Tiny-skia clips curves before supersampling. A path crossing the viewport or a
        // band boundary must be drawn with that boundary as its clip.
        let [x, y] = [self.origin[0] + shift[0], self.origin[1] + shift[1]];
        x >= 0 && y >= 0 && x as u32 + self.size[0] <= pixmap.width() && y as u32 + self.size[1] <= pixmap.height()
    }

    fn bytes(&self) -> usize {
        // Charge the maximum each entry can retain and overhead for the table slot and holder.
        self.size[0] as usize * self.size[1] as usize * self.paints + 384
    }

    fn rasterize(&self, item: &Item, phase: Transform, look: Look) -> Coverage {
        let [width, height] = self.size;
        let local = phase.post_translate(-self.origin[0] as f32, -self.origin[1] as f32);
        let mut layers = Vec::with_capacity(self.paints);
        let mut add = |path: &Path, rule, color| {
            let mut mask = Mask::new(width, height).unwrap();
            mask.fill_path(path, rule, true, local);
            layers.push(Layer::from_mask(mask, look.item_color(item, color)));
        };
        for layer in item.paths.iter() {
            if let Some((color, rule)) = layer.fill {
                add(&layer.path, rule, color);
            }
            if let Some(stroke) = &layer.stroke {
                let scale = PathStroker::compute_resolution_scale(&phase);
                let style = Stroke {
                    width: stroke.width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                let dash = stroke.dash.as_ref().and_then(|d| StrokeDash::new(d.clone(), 0.0));
                let dashed;
                let path = if let Some(dash) = &dash {
                    let Some(path) = layer.path.dash(dash, scale) else { continue };
                    dashed = path;
                    &dashed
                } else {
                    &layer.path
                };
                if let Some(path) = path.stroke(&style, scale) {
                    add(&path, FillRule::Winding, stroke.color);
                }
            }
        }
        Coverage { origin: self.origin, layers }
    }
}

impl Coverage {
    fn draw(&self, pixmap: &mut PixmapMut<'_>, shift: [i32; 2]) {
        let origin = [self.origin[0] + shift[0], self.origin[1] + shift[1]];
        let stride = pixmap.width() as usize;
        let start = origin[1] as usize * stride + origin[0] as usize;
        let pixels = &mut pixmap.data_mut().as_chunks_mut::<4>().0[start..];
        for layer in &self.layers {
            layer.draw(pixels, stride);
        }
    }
}

impl Layer {
    fn from_mask(mask: Mask, color: Rgba) -> Self {
        let samples = Self::sparse(&mask).unwrap_or(Samples::Dense(mask));
        Self { color: [color.r, color.g, color.b, 255], samples }
    }

    fn sparse(mask: &Mask) -> Option<Samples> {
        let mut spans = Vec::new();
        let mut alpha = Vec::new();
        let width = mask.width() as usize;

        for (y, row) in mask.data().chunks_exact(width).enumerate() {
            let mut x = 0;
            while x < width {
                let Some(skip) = row[x..].iter().position(|&a| a != 0) else { break };
                x += skip;
                let len = row[x..].iter().position(|&a| a == 0).unwrap_or(width - x);
                let bytes = alpha.len() + len + (spans.len() + 1) * std::mem::size_of::<Span>();
                if bytes > mask.data().len() {
                    return None;
                }
                let start = alpha.len() as u32;
                alpha.extend_from_slice(&row[x..x + len]);
                spans.push(Span { x: x as u16, y: y as u16, start, end: alpha.len() as u32 });
                x += len;
            }
        }
        spans.shrink_to_fit();
        alpha.shrink_to_fit();
        Some(Samples::Sparse { spans, alpha })
    }

    fn draw(&self, pixels: &mut [[u8; 4]], stride: usize) {
        match &self.samples {
            Samples::Dense(mask) => {
                let width = mask.width() as usize;
                for (y, row) in mask.data().chunks_exact(width).enumerate() {
                    let pos = y * stride;
                    blend(&mut pixels[pos..pos + width], row, self.color);
                }
            }
            Samples::Sparse { spans, alpha } => {
                for span in spans {
                    let pos = usize::from(span.y) * stride + usize::from(span.x);
                    let row = &alpha[span.start as usize..span.end as usize];
                    blend(&mut pixels[pos..pos + row.len()], row, self.color);
                }
            }
        }
    }
}

fn blend(pixels: &mut [[u8; 4]], coverage: &[u8], color: [u8; 4]) {
    for (dst, &alpha) in pixels.iter_mut().zip(coverage) {
        match alpha {
            0 => {}
            255 => *dst = color,
            a => {
                // tiny-skia's opaque solid Source stage interpolates destination and paint
                // using its 8-bit coverage and div255 approximation.
                let a = u16::from(a);
                for (d, s) in dst.iter_mut().zip(color) {
                    *d = ((u16::from(*d) * (255 - a) + u16::from(s) * a + 255) >> 8) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::{Color, Pixmap};

    use super::*;

    fn warm(cache: &mut RasterCache, view: Transform) {
        cache.prepare(view);
        cache.prepare(view);
    }

    #[test]
    fn opaque_text_and_stroke_match_tiny_skia_over_existing_pixels() {
        let scene = crate::load_str(
            r##"{"type":"excalidraw","elements":[
              {"id":"a","type":"rectangle","x":16.5,"y":15.5,"width":90,"height":35,"seed":1,
                "fillStyle":"solid","backgroundColor":"#ffc9c9","strokeColor":"#5f3dc4"},
              {"id":"b","type":"text","x":30,"y":25,"width":90,"height":35,"text":"Hello!","fontFamily":5,
                "fontSize":20,"strokeColor":"#006e35"}
            ],"appState":{}}"##,
        )
        .unwrap();
        let mut cache = RasterCache::default();
        let view = Transform::from_scale(1.25, 1.25);
        warm(&mut cache, view);
        let items = &scene.display().items;
        for (theme, x, y) in
            [(Theme::Light, 0., 0.), (Theme::Light, -10., 21.), (Theme::Light, 22., 10.), (Theme::Dark, 0., 0.)]
        {
            let look = Look { theme };
            let view = view.post_translate(x, y);
            cache.prepare(view);
            let mut actual = Pixmap::new(180, 110).unwrap();
            actual.fill(Color::from_rgba8(25, 90, 160, 190));
            let mut expected = actual.clone();
            crate::raster::draw_items(items.iter(), &mut expected.as_mut(), view, look);
            for item in items {
                assert!(
                    cache.draw(item, &mut actual.as_mut(), view.pre_concat(item.transform), look),
                    "item {} at {x},{y}",
                    item.id,
                );
            }
            let errors = actual.data().iter().zip(expected.data()).filter(|(a, b)| a != b).count();
            assert_eq!(errors, 0, "{theme:?} view offset {x},{y}");
        }
    }

    #[test]
    fn moving_the_view_by_whole_pixels_reuses_entries_and_zoom_defers_population() {
        let scene = crate::load_str(
            r##"{"type":"excalidraw","elements":[
              {"id":"a","type":"rectangle","x":17,"y":23,"width":90,"height":35,"seed":1}
            ],"appState":{}}"##,
        )
        .unwrap();
        let item = &scene.display().items[0];
        let mut cache = RasterCache::default();
        let mut dst = Pixmap::new(300, 200).unwrap();
        let draw = |cache: &RasterCache, dst: &mut Pixmap, view: Transform| {
            cache.draw(item, &mut dst.as_mut(), view.pre_concat(item.transform), Look::default())
        };
        let count = |cache: &RasterCache| cache.shards.iter().map(|s| s.read().unwrap().entries.len()).sum::<usize>();
        let view = Transform::identity();
        cache.prepare(view);
        assert!(!draw(&cache, &mut dst, view));
        cache.prepare(view);
        assert!(draw(&cache, &mut dst, view));
        assert_eq!(count(&cache), 1);
        let pan = view.post_translate(12., 5.);
        cache.prepare(pan);
        assert!(draw(&cache, &mut dst, pan));
        assert_eq!(count(&cache), 1);
        let clipped = view.post_translate(-20., 0.);
        cache.prepare(clipped);
        assert!(!draw(&cache, &mut dst, clipped));
        assert_eq!(count(&cache), 1);

        let zoom = view.post_scale(2., 2.);
        cache.prepare(zoom);
        assert!(!draw(&cache, &mut dst, zoom));
        assert_eq!(count(&cache), 1);
        cache.prepare(zoom);
        assert!(draw(&cache, &mut dst, zoom));
        assert_eq!(count(&cache), 2);
        cache.clear();
        assert_eq!(count(&cache), 0);
    }

    #[test]
    fn pack_the_coverage_inside_the_charged_bytes() {
        let mut narrow = Mask::new(2, 1024).unwrap();
        narrow.data_mut().iter_mut().step_by(2).for_each(|alpha| *alpha = 255);
        assert!(matches!(Layer::from_mask(narrow, Rgba::BLACK).samples, Samples::Dense(_)));

        let mut wide = Mask::new(256, 1024).unwrap();
        wide.data_mut().iter_mut().step_by(256).for_each(|alpha| *alpha = 255);
        let bytes = wide.data().len();
        let Samples::Sparse { spans, alpha } = Layer::from_mask(wide, Rgba::BLACK).samples else {
            panic!("one short span per row fits in the coverage budget");
        };
        assert!(spans.capacity() * std::mem::size_of::<Span>() + alpha.capacity() <= bytes);
    }

    #[test]
    fn resident_coverages_fit_the_active_and_idle_budgets() {
        let scene = crate::load_str(
            r##"{"type":"excalidraw","elements":[
              {"id":"a","type":"rectangle","x":30,"y":30,"width":190,"height":160,"seed":1}
            ],"appState":{}}"##,
        )
        .unwrap();
        let base = &scene.display().items[0];
        let items: Vec<_> = (0..160).map(|_| Item { paths: Arc::new((*base.paths).clone()), ..base.clone() }).collect();
        let mut cache = RasterCache::default();
        let view = Transform::identity();
        let mut dst = Pixmap::new(300, 240).unwrap();
        warm(&mut cache, view);
        for item in &items {
            assert!(cache.draw(item, &mut dst.as_mut(), item.transform, Look::default()));
        }
        let check = |cache: &RasterCache, bytes| {
            let mut count = 0;
            for shard in &cache.shards {
                let shard = shard.read().unwrap();
                assert!(shard.bytes <= bytes);
                assert_eq!(shard.bytes, shard.entries.values().map(|entry| entry.plan.bytes()).sum::<usize>());
                count += shard.entries.len();
            }
            count
        };
        let active = check(&cache, SHARD_BYTES);
        assert!(active > 0 && active < items.len());
        cache.trim();
        assert!(check(&cache, IDLE_SHARD_BYTES) < active);
        drop(items);
        cache.trim();
        assert_eq!(check(&cache, 0), 0);
    }
}
