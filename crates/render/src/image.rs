//! Embedded images (`image` elements with a `fileId` into `files`).

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use base64::Engine;
use tiny_skia::Pixmap;

use crate::{
    display::{EncodedImage, ImagePaint},
    model::Element,
    shape::{Built, ShapeContext, box_bounds, corner_radius},
};

/// Decode a `data:` URL into pixels plus the verified original bytes. Supports PNG and JPEG;
/// anything else (SVG, WebP, GIF, broken data) returns `None`.
pub fn decode_data_url(data_url: &str) -> Option<(Pixmap, EncodedImage)> {
    let bytes = payload(data_url)?;
    let (pixmap, mime) = decode_image(&bytes)?;
    Some((pixmap, EncodedImage { mime, bytes: bytes.into() }))
}

/// The most pixels an image may have and still be decoded (400 MB as RGBA). The size is read from
/// the file's header first, so a small file that claims to be enormous costs nothing.
pub const MAX_IMAGE_PIXELS: u64 = 100_000_000;

/// Decode the bytes of a PNG or JPEG file: the pixels (premultiplied, as tiny-skia keeps them) and
/// the MIME type of what the bytes actually are, whatever the file was called. `None` for anything
/// else, broken data, or more than [`MAX_IMAGE_PIXELS`].
pub fn decode_image(bytes: &[u8]) -> Option<(Pixmap, &'static str)> {
    let (mime, ..) = sniff(bytes)?;
    Some((decode(bytes, 0)?.0, mime))
}

/// What the header says the bytes are: the MIME type and the size in pixels. `None` for anything
/// but PNG and JPEG, a header cut short, or more than [`MAX_IMAGE_PIXELS`]. Decodes no pixels.
fn sniff(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let fits = |w: u32, h: u32| w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_IMAGE_PIXELS;
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        // The IHDR chunk comes first: width and height, big-endian, at bytes 16 and 20.
        let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let (w, h) = (side(16)?, side(20)?);
        return fits(w, h).then_some(("image/png", w, h));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut decoder = jpeg_decoder::Decoder::new(bytes);
        decoder.read_info().ok()?;
        let info = decoder.info()?;
        let (w, h) = (u32::from(info.width), u32::from(info.height));
        return fits(w, h).then_some(("image/jpeg", w, h));
    }
    None
}

/// The pixels at mip `level` or finer (level 0 is the image as stored, each level halves both
/// sides, rounding up), and the level they are at. A JPEG is decoded straight to a smaller size
/// where its format allows, so a large photo shown small never exists at full size.
fn decode(bytes: &[u8], level: u8) -> Option<(Pixmap, u8)> {
    let (mime, w, h) = sniff(bytes)?;
    if mime == "image/png" {
        return Some((Pixmap::decode_png(bytes).ok()?, 0));
    }
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    let mut at = 0;
    if level > 0 {
        // The decoder scales by eighths; it picks the smallest size that is at least this one.
        let side = |v: u32| (mip_side(v, level.min(3))).min(u32::from(u16::MAX)) as u16;
        let (sw, _) = decoder.scale(side(w), side(h)).ok()?;
        at = (0..=3).find(|l| mip_side(w, *l) == u32::from(sw)).unwrap_or(0);
    } else {
        decoder.read_info().ok()?;
    }
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let mut pixmap = Pixmap::new(u32::from(info.width), u32::from(info.height))?;
    let (dst, _) = pixmap.data_mut().as_chunks_mut::<4>();
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            let (src, _) = pixels.as_chunks::<3>();
            for (d, s) in dst.iter_mut().zip(src) {
                *d = [s[0], s[1], s[2], 255];
            }
        }
        jpeg_decoder::PixelFormat::L8 => {
            for (d, s) in dst.iter_mut().zip(pixels.iter()) {
                *d = [*s, *s, *s, 255];
            }
        }
        jpeg_decoder::PixelFormat::L16 => {
            let (src, _) = pixels.as_chunks::<2>();
            for (d, s) in dst.iter_mut().zip(src) {
                *d = [s[0], s[0], s[0], 255];
            }
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            let (src, _) = pixels.as_chunks::<4>();
            for (d, s) in dst.iter_mut().zip(src) {
                // jpeg-decoder returns Adobe-style inverted CMYK: the channels are already K-scaled.
                let k = f32::from(s[3]) / 255.0;
                let c = |v: u8| (f32::from(v) * k).round() as u8;
                *d = [c(s[0]), c(s[1]), c(s[2]), 255];
            }
        }
    }
    Some((pixmap, at))
}

/// A side of `v` pixels at mip `level`.
fn mip_side(v: u32, level: u8) -> u32 {
    (0..level).fold(v, |v, _| v.div_ceil(2)).max(1)
}

/// `pixmap` at half the size (rounded up): each pixel the average of the up to four it covers.
/// The pixels are premultiplied, so averaging them is the right filter for transparency too.
fn halve(pixmap: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = Pixmap::new(hw as u32, hh as u32)?;
    let src = pixmap.data();
    for (y, row) in out.data_mut().chunks_exact_mut(hw * 4).enumerate() {
        let top = &src[2 * y * w * 4..][..w * 4];
        let bottom = &src[(2 * y + 1).min(h - 1) * w * 4..][..w * 4];
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (a, b) = (2 * x * 4, (2 * x + 1).min(w - 1) * 4);
            for c in 0..4 {
                let sum =
                    u16::from(top[a + c]) + u16::from(top[b + c]) + u16::from(bottom[a + c]) + u16::from(bottom[b + c]);
                px[c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    Some(out)
}

/// `pixmap`, which is at mip level `from`, at level `to` (coarser or the same).
fn reduce(mut pixmap: Pixmap, from: u8, to: u8) -> Option<Pixmap> {
    for _ in from..to {
        pixmap = halve(&pixmap)?;
    }
    Some(pixmap)
}

/// [`reduce`] of pixels that stay where they are.
fn reduced(pixmap: &Pixmap, from: u8, to: u8) -> Option<Pixmap> {
    if from < to { reduce(halve(pixmap)?, from + 1, to) } else { Some(pixmap.clone()) }
}

/// An embedded image file the renderer can draw: its header has been read, its pixels are decoded
/// when they are first drawn, at the size they are drawn at.
///
/// The decoded pixels live in a process-wide cache, not here, and are a cache in the full sense:
/// an image shown at a quarter of its size is held at a quarter of its size, an image that is no
/// longer on the canvas is dropped once the cache is over its budget ([`trim_cache`]), and
/// everything comes back from the file's data when it is needed again. The file's data itself is
/// the scene's `dataURL` text, shared, never copied.
pub struct ImageSource {
    id: u64,
    data_url: Arc<str>,
    /// The format the bytes are in, whatever the file says.
    pub mime: &'static str,
    /// Size in pixels as stored.
    pub natural: (u32, u32),
    /// Whether the data decodes, once that is known.
    decodes: OnceLock<bool>,
}

impl std::fmt::Debug for ImageSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageSource")
            .field("id", &self.id)
            .field("mime", &self.mime)
            .field("natural", &self.natural)
            .finish()
    }
}

impl ImageSource {
    /// Reads the header of a `data:` URL's image. `None` for anything but base64 PNG or JPEG data
    /// and for sizes over [`MAX_IMAGE_PIXELS`].
    pub fn open(data_url: &Arc<str>) -> Option<Arc<ImageSource>> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (mime, w, h) = sniff(&payload(data_url)?)?;
        Some(Arc::new(ImageSource {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            data_url: data_url.clone(),
            mime,
            natural: (w, h),
            decodes: OnceLock::new(),
        }))
    }

    /// Whether the file's data decodes (a header alone does not say). Decodes it to find out,
    /// unless it has been drawn already.
    pub fn decodes(&self) -> bool {
        *self
            .decodes
            .get_or_init(|| payload(&self.data_url).and_then(|bytes| decode(&bytes, self.max_level())).is_some())
    }

    /// A canonical `data:<mime>;base64,<bytes>` URL of the file (only base64 characters after the
    /// header, the MIME type of what the bytes are): never the file's own `data:` URL text.
    pub fn canonical_data_url(&self) -> Option<String> {
        let bytes = payload(&self.data_url)?;
        Some(EncodedImage { mime: self.mime, bytes: bytes.into() }.data_url())
    }

    /// The coarsest mip level worth keeping: both sides stay at least 16 pixels.
    fn max_level(&self) -> u8 {
        let short = self.natural.0.min(self.natural.1);
        (0..16).take_while(|l| short >> (l + 1) >= 16).count() as u8
    }

    /// The mip level to draw from when one image pixel covers `scale` device pixels.
    fn level_for(&self, scale: f32) -> u8 {
        if scale > 0.0 && scale < 1.0 { ((1.0 / scale).log2().floor() as u8).min(self.max_level()) } else { 0 }
    }

    /// Whether [`ImageSource::pixels`] would answer without decoding anything.
    fn ready(&self, dark: bool, scale: f32) -> bool {
        let want = self.level_for(scale);
        self.decodes.get() == Some(&false) || lock().entries.get(&(self.id, dark)).is_some_and(|e| e.level <= want)
    }

    /// The pixels to draw when one image pixel covers `scale` device pixels: the image as stored
    /// when it is drawn at its own size or larger, a mip of it when it is drawn smaller (never
    /// coarser than what is drawn: one pixel of the result covers at most one device pixel).
    /// `dark`: through the dark theme's image filter. `None` when the data does not decode.
    pub fn pixels(&self, dark: bool, scale: f32) -> Option<Arc<Pixmap>> {
        if self.decodes.get() == Some(&false) {
            return None;
        }
        let want = self.level_for(scale);
        let key = (self.id, dark);
        let light = {
            let mut cache = lock();
            let frame = cache.frame;
            if let Some(entry) = cache.entries.get_mut(&key)
                && entry.level <= want
            {
                entry.want(want, frame);
                return Some(entry.pixmap.clone());
            }
            // The light pixels, if they are fine enough, are what the dark ones are made from.
            cache
                .entries
                .get(&(self.id, false))
                .filter(|e| dark && e.level <= want)
                .map(|e| (e.pixmap.clone(), e.level))
        };
        // Decoding happens outside the lock: another thread drawing other images doesn't wait.
        let decoded = match light {
            Some((pixmap, level)) => reduced(&pixmap, level, want),
            None => {
                let decoded = payload(&self.data_url).and_then(|bytes| decode(&bytes, want));
                let _ = self.decodes.set(decoded.is_some());
                decoded.and_then(|(pixmap, level)| reduce(pixmap, level, want))
            }
        };
        let mut pixmap = decoded?;
        if dark {
            crate::theme::filter_pixmap(&mut pixmap, crate::theme::image_filter);
        }
        let pixmap = Arc::new(pixmap);
        let mut cache = lock();
        let frame = cache.frame;
        cache.entries.insert(key, Entry { pixmap: pixmap.clone(), level: want, wanted: want, frame });
        Some(pixmap)
    }
}

#[cfg(test)]
impl ImageSource {
    /// The mip level and size in bytes of the pixels held for this image.
    fn held(&self, dark: bool) -> Option<(u8, usize)> {
        lock().entries.get(&(self.id, dark)).map(|e| (e.level, e.bytes()))
    }
}

/// Decodes the images a frame is about to draw (`(image, dark, scale)` as [`ImageSource::pixels`]
/// takes them) that are not in the cache at the size they are needed, several at a time: opening
/// a board of screenshots, or zooming into one, waits for the slowest image, not for all of them.
pub(crate) fn warm(wanted: &[(&Arc<ImageSource>, bool, f32)], tiled: bool) {
    // One decode per image and theme, at the finest size it is drawn at.
    let mut missing: Vec<(&Arc<ImageSource>, bool, f32)> = Vec::new();
    for &(source, dark, scale) in wanted {
        match missing.iter_mut().find(|(s, d, _)| s.id == source.id && *d == dark) {
            Some(known) => known.2 = known.2.max(scale),
            None => missing.push((source, dark, scale)),
        }
    }
    missing.retain(|(source, dark, scale)| !source.ready(*dark, *scale));
    // One image may span several tiles. Decode it once before workers race to draw it.
    match missing.as_slice() {
        [] => return,
        [(source, dark, scale)] => {
            // Serial draws decode on first use, which can be a smaller mip than a
            // later use of this image in the same export.
            if tiled {
                source.pixels(*dark, *scale);
            }
            return;
        }
        _ => {}
    }
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(missing.len()).min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((source, dark, scale)) = missing.get(next.fetch_add(1, Ordering::Relaxed)) {
                    source.pixels(*dark, *scale);
                }
            });
        }
    });
}

impl Drop for ImageSource {
    fn drop(&mut self) {
        let mut cache = lock();
        cache.entries.remove(&(self.id, false));
        cache.entries.remove(&(self.id, true));
    }
}

/// The bytes a base64 `data:` URL holds.
fn payload(data_url: &str) -> Option<Vec<u8>> {
    let (header, payload) = data_url.strip_prefix("data:")?.split_once(',')?;
    if !header.contains(";base64") {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()
}

struct Entry {
    pixmap: Arc<Pixmap>,
    /// The mip level `pixmap` is at.
    level: u8,
    /// The finest level asked for during `frame`.
    wanted: u8,
    /// The frame (see [`begin_frame`]) the pixels were last drawn in.
    frame: u64,
}

impl Entry {
    fn want(&mut self, level: u8, frame: u64) {
        self.wanted = if self.frame == frame { self.wanted.min(level) } else { level };
        self.frame = frame;
    }

    fn bytes(&self) -> usize {
        self.pixmap.data().len()
    }
}

/// Decoded pixels by image and theme.
#[derive(Default)]
struct Cache {
    entries: HashMap<(u64, bool), Entry>,
    frame: u64,
}

fn lock() -> std::sync::MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Marks the start of a frame that draws everything on the canvas. [`trim_cache`] takes the images
/// drawn since the last call as the ones in view, and what they were drawn at as what they need.
pub fn begin_frame() {
    lock().frame += 1;
}

/// Brings the decoded pixels down to what the canvas shows: an image in view that is held finer
/// than it is drawn is reduced to the size it is drawn at, and of the images not in view (off the
/// canvas, another tab, the other theme) the most recently drawn are kept up to `idle_budget`
/// bytes and the rest dropped. Nothing is lost: pixels are decoded again when they are drawn.
///
/// Call it when the view has come to rest, not on every frame: zooming in then decodes each image
/// once, not once per step.
pub fn trim_cache(idle_budget: usize) {
    let mut cache = lock();
    let frame = cache.frame;
    let mut idle: Vec<((u64, bool), u64, usize)> =
        cache.entries.iter().filter(|(_, e)| e.frame != frame).map(|(k, e)| (*k, e.frame, e.bytes())).collect();
    idle.sort_by_key(|(_, frame, _)| std::cmp::Reverse(*frame));
    let mut kept = 0;
    for (key, _, bytes) in idle {
        kept += bytes;
        if kept > idle_budget {
            cache.entries.remove(&key);
        }
    }
    for entry in cache.entries.values_mut().filter(|e| e.frame == frame && e.wanted > e.level) {
        if let Some(pixmap) = reduced(&entry.pixmap, entry.level, entry.wanted) {
            entry.pixmap = Arc::new(pixmap);
            entry.level = entry.wanted;
        }
    }
}

/// Bytes of decoded pixels held right now.
pub fn cache_bytes() -> usize {
    lock().entries.values().map(Entry::bytes).sum()
}

pub fn build_image(el: &Element, ctx: &ShapeContext) -> Option<Built> {
    let source = el.file_id.as_deref().and_then(|id| ctx.scene.files.get(id)).and_then(|file| file.image());
    let radius = if el.roundness.is_some() { corner_radius(el.width.min(el.height), el) } else { 0.0 };
    let scale = el.scale.unwrap_or([1.0, 1.0]);
    let paint = ImagePaint {
        source,
        width: el.width as f32,
        height: el.height as f32,
        crop: el.crop.map(|c| [c.x as f32, c.y as f32, c.width as f32, c.height as f32]),
        crop_natural: el.crop.map(|c| (c.natural_width as f32, c.natural_height as f32)),
        radius: radius as f32,
        flip: (scale[0] < 0.0, scale[1] < 0.0),
    };
    Some(Built {
        paths: Vec::new(),
        knockout: None,
        image: Some(paint),
        origin: (el.x, el.y),
        angle: el.angle,
        center: (el.width / 2.0, el.height / 2.0),
        opacity: el.opacity_fraction(),
        export_bounds: box_bounds(el),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_png_and_jpeg_data_urls() {
        let text = include_str!("../../../tests/fixtures/synthetic/images.excalidraw");
        let scene = crate::load_str(text).unwrap();
        for (id, (w, h)) in [("png1", (160, 100)), ("jpg1", (120, 120))] {
            let url = scene.files[id].data_url.as_deref().unwrap();
            let (pixmap, encoded) = decode_data_url(url).unwrap_or_else(|| panic!("{id} did not decode"));
            assert_eq!((pixmap.width(), pixmap.height()), (w, h), "{id}");
            assert_eq!(encoded.data_url(), url, "{id}: the canonical URL of a normal data URL is the same");
        }
    }

    #[test]
    fn svg_embeds_a_canonical_url_not_the_files_text() {
        let text = include_str!("../../../tests/fixtures/synthetic/images.excalidraw");
        let url = crate::load_str(text).unwrap().files["png1"].data_url.clone().unwrap();
        let payload = url.split_once(',').unwrap().1;
        // Still a decodable PNG, but the header breaks out of the `href` attribute.
        let evil = format!("data:image/png\\\"/><script>alert(1)</script><x a=\\\";base64,{payload}");
        let scene = crate::load_str(&text.replace(&*url, &evil)).unwrap();
        let svg = crate::render_to_svg(&scene, &crate::ExportOptions::default());
        assert!(!svg.contains("<script"), "markup from the file reached the SVG");
        assert!(svg.contains(&format!("href=\"data:image/png;base64,{payload}\"")));
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_data_url("data:image/png;base64,AAAA").is_none());
        assert!(decode_data_url("not a data url").is_none());
    }

    #[test]
    fn an_image_claiming_to_be_enormous_is_not_decoded() {
        // A PNG signature and an IHDR chunk for 20000 x 20000 pixels (1.6 GB as RGBA).
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend(b"IHDR");
        png.extend(20000u32.to_be_bytes());
        png.extend(20000u32.to_be_bytes());
        assert!(decode_image(&png).is_none());
        assert!(decode_image(&png[..18]).is_none(), "cut off inside the header");
    }

    /// Tests that start frames and trim the cache hold this: both act on every image in the process.
    static FRAMES: Mutex<()> = Mutex::new(());

    /// A scene with one 256 x 192 PNG (smooth gradients with a hard-edged square) shown `width` wide.
    fn photo_scene(width: f64) -> crate::Scene {
        let mut png = Pixmap::new(256, 192).unwrap();
        for (i, p) in png.pixels_mut().iter_mut().enumerate() {
            let (x, y) = ((i % 256) as u32, (i / 256) as u32);
            let inside = (64..160).contains(&x) && (48..120).contains(&y);
            let (r, g, b) = if inside { (20, 40, 200) } else { (x as u8, (y + 30) as u8, 255 - x as u8) };
            *p = tiny_skia::ColorU8::from_rgba(r, g, b, 255).premultiply();
        }
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.encode_png().unwrap())
        );
        crate::load_str(&format!(
            r##"{{"type":"excalidraw","elements":[{{"id":"i","type":"image","x":0,"y":0,"width":{width},"height":{},
            "seed":1,"fileId":"f","status":"saved","scale":[1,1]}}],"appState":{{"viewBackgroundColor":"#ffffff"}},
            "files":{{"f":{{"mimeType":"image/png","id":"f","dataURL":"{url}"}}}}}}"##,
            width * 0.75
        ))
        .unwrap()
    }

    fn draw(scene: &crate::Scene, scale: f32, theme: crate::Theme) -> Pixmap {
        let mut pm = Pixmap::new((64.0 * scale) as u32, (48.0 * scale) as u32).unwrap();
        let opts = crate::CanvasOptions { theme, grid: None };
        crate::Renderer::new().render(scene, &mut pm.as_mut(), tiny_skia::Transform::from_scale(scale, scale), &opts);
        pm
    }

    #[test]
    fn tiled_draws_predecode_one_shared_image_at_the_finest_visible_scale() {
        let _guard = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        let scene = photo_scene(64.0);
        let source = scene.files["f"].image().unwrap();
        let wanted = [(&source, false, 0.25), (&source, false, 1.0)];
        warm(&wanted, false);
        assert_eq!(source.held(false), None, "serial draws still decode on first use");
        warm(&wanted, true);
        assert_eq!(source.held(false), Some((0, 256 * 192 * 4)));
    }

    #[test]
    fn an_image_drawn_small_is_held_small_and_looks_like_the_whole_one_scaled_down() {
        let _guard = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        // 256 pixels shown 64 wide: a quarter of its size, two mip levels down.
        let scene = photo_scene(64.0);
        let source = scene.files["f"].image().unwrap();
        assert_eq!(source.natural, (256, 192));
        assert_eq!(source.held(false), None, "nothing is decoded until it is drawn");

        let small = draw(&scene, 1.0, crate::Theme::Light);
        assert_eq!(source.held(false), Some((2, 64 * 48 * 4)), "a sixteenth of the pixels");

        // The reference: drawn at its own size from every pixel, then averaged down.
        let whole = draw(&scene, 4.0, crate::Theme::Light);
        assert_eq!(source.held(false), Some((0, 256 * 192 * 4)), "drawn larger, it is decoded finer");
        let reference = reduce(whole, 0, 2).unwrap();
        let (mut worst, mut sum) = (0, 0u64);
        for (a, b) in small.data().iter().zip(reference.data()) {
            worst = worst.max(a.abs_diff(*b));
            sum += u64::from(a.abs_diff(*b));
        }
        let mean = sum as f64 / small.data().len() as f64;
        assert!(worst <= 8 && mean < 0.5, "differs by up to {worst}, {mean:.2} on average");
    }

    #[test]
    fn the_cache_follows_what_is_on_the_canvas() {
        let _guard = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
        let scene = photo_scene(64.0);
        let source = scene.files["f"].image().unwrap();

        // Zoomed in, then back out: the fine pixels serve the small drawing until the view rests.
        begin_frame();
        draw(&scene, 4.0, crate::Theme::Light);
        begin_frame();
        draw(&scene, 1.0, crate::Theme::Light);
        assert_eq!(source.held(false).map(|h| h.0), Some(0));
        trim_cache(usize::MAX);
        assert_eq!(source.held(false), Some((2, 64 * 48 * 4)), "at rest, what the canvas shows");

        // The dark theme has its own pixels, made from the light ones; the light ones are idle then.
        begin_frame();
        let dark = draw(&scene, 1.0, crate::Theme::Dark);
        assert_eq!(source.held(true).map(|h| h.0), Some(2));
        let (c, blue) = (dark.pixel(28, 20).unwrap(), crate::color::Rgba { r: 20, g: 40, b: 200, a: 255 });
        let expected = crate::theme::image_filter(blue);
        assert_eq!((c.red(), c.green(), c.blue()), (expected.r, expected.g, expected.b), "the square, filtered");
        trim_cache(usize::MAX);
        assert!(source.held(false).is_some(), "idle pixels stay within the budget");
        trim_cache(0);
        assert_eq!((source.held(false), source.held(true).map(|h| h.0)), (None, Some(2)), "and go beyond it");

        // Off the canvas altogether: nothing is held, and it comes back when it is drawn.
        begin_frame();
        trim_cache(0);
        assert_eq!(source.held(true), None);
        draw(&scene, 1.0, crate::Theme::Dark);
        assert!(source.held(true).is_some());
    }

    #[test]
    fn every_element_and_snapshot_shares_one_image_and_dropping_the_scene_frees_it() {
        let scene = photo_scene(64.0);
        let source = scene.files["f"].image().unwrap();
        let snapshot = scene.clone();
        assert!(Arc::ptr_eq(&source, &snapshot.files["f"].image().unwrap()));
        draw(&snapshot, 1.0, crate::Theme::Light);
        let id = source.id;
        assert!(lock().entries.contains_key(&(id, false)));
        drop((scene, snapshot, source));
        assert!(!lock().entries.contains_key(&(id, false)), "the pixels go with the last scene");
    }

    #[test]
    fn a_jpeg_is_decoded_straight_to_the_size_it_is_drawn_at() {
        let text = include_str!("../../../tests/fixtures/synthetic/images.excalidraw");
        let scene = crate::load_str(text).unwrap();
        let bytes = payload(scene.files["jpg1"].data_url.as_deref().unwrap()).unwrap();
        let (whole, level) = decode(&bytes, 0).unwrap();
        assert_eq!((whole.width(), whole.height(), level), (120, 120, 0));
        let (small, level) = decode(&bytes, 2).unwrap();
        assert_eq!((small.width(), small.height(), level), (30, 30, 2));
        let reference = reduce(whole, 0, 2).unwrap();
        let sum: u64 = small.data().iter().zip(reference.data()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        let mean = sum as f64 / small.data().len() as f64;
        assert!(mean < 4.0, "the decoder's scaling is close to averaging: {mean:.2}");
    }

    #[test]
    fn halving_rounds_odd_sides_up_and_averages() {
        let mut pm = Pixmap::new(3, 1).unwrap();
        pm.data_mut().copy_from_slice(&[10, 0, 0, 255, 30, 0, 0, 255, 50, 0, 0, 255]);
        let half = halve(&pm).unwrap();
        assert_eq!((half.width(), half.height()), (2, 1));
        assert_eq!(half.data(), &[20, 0, 0, 255, 50, 0, 0, 255]);
        assert_eq!(mip_side(1441, 2), 361);
    }
}
