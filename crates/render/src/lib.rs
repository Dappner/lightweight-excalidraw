//! Parse `.excalidraw` scenes and render them the way excalidraw.com does.
//!
//! Pipeline: file -> [`Scene`] -> geometry ([`display::DisplayList`]: styled paths per element,
//! hand-drawn shapes from a port of Rough.js, text as glyph outlines) -> a `tiny-skia` raster
//! backend ([`render`]) or a self-contained SVG writer ([`render_to_svg`]).
//!
//! This is the public contract the app and `exrender` code against.

mod arrow;
pub mod color;
pub mod display;
pub mod fence;
mod freedraw;
pub mod grid;
mod image;
mod linear;
pub mod link;
pub mod model;
pub mod obsidian;
mod raster;
mod raster_cache;
mod renderer;
pub mod rough;
mod shape;
mod svg;
pub mod text;
pub mod theme;
mod tiles;

pub use grid::Grid;
pub use image::{ImageSource, decode_data_url, decode_image};
pub use linear::{LinearGeometry, linear_geometry};
pub use model::{Element, Scene};
pub use renderer::{CanvasOptions, Patch, RenderKind, Renderer};
pub use shape::{corner_radius, linear_label_position};
pub use theme::Theme;

/// The decoded pixels of embedded images: a process-wide cache the app keeps to what is on screen.
/// See [`ImageSource`].
pub mod image_cache {
    pub use crate::image::{begin_frame, cache_bytes as bytes, trim_cache as trim};
}
pub use tiny_skia;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Draw the end of a rough ellipse's outline the way Rough.js does: it finishes on points 2% and
/// 10% inside the outline, so each stroke ends in a small inward hook. On by default (that's what
/// excalidraw.com draws); off ends the strokes on the outline, with the same wobble otherwise.
static ELLIPSE_HOOKS: AtomicBool = AtomicBool::new(true);

/// See [`ELLIPSE_HOOKS`]. Elements drawn before the change are redrawn (it's part of the cache key).
pub fn set_ellipse_hooks(on: bool) {
    ELLIPSE_HOOKS.store(on, Ordering::Relaxed);
}

pub fn ellipse_hooks() -> bool {
    ELLIPSE_HOOKS.load(Ordering::Relaxed)
}

/// Scene-space rectangle (Excalidraw canvas units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Bounds {
    pub fn width(&self) -> f32 {
        self.max_x - self.min_x
    }
    pub fn height(&self) -> f32 {
        self.max_y - self.min_y
    }
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Json(serde_json::Error),
    Format(String),
    /// [`render_to_pixmap`]: the scene has nothing to draw.
    Empty,
    /// [`render_to_pixmap`]: the image would be `width` x `height` pixels, over [`MAX_EXPORT_PIXELS`].
    TooLarge {
        width: u64,
        height: u64,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Json(e) => write!(f, "invalid excalidraw JSON: {e}"),
            Error::Format(m) => f.write_str(m),
            Error::Empty => f.write_str("the drawing is empty"),
            Error::TooLarge { width, height } if width.max(height) == &u64::MAX => {
                f.write_str("the drawing is too large to export: its size is not a finite number")
            }
            Error::TooLarge { width, height } => write!(
                f,
                "the drawing is {width}×{height} px at this scale, over the limit of {MAX_EXPORT_PIXELS} pixels \
                 (16384×16384); export at a smaller scale"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

/// Load a `.excalidraw` (JSON) or Obsidian `.excalidraw.md` file.
pub fn load(path: &Path) -> Result<Scene, Error> {
    let text = std::fs::read_to_string(path)?;
    load_str(&text)
}

/// Parse scene text: plain Excalidraw JSON, or an Obsidian markdown file with the drawing in a
/// `compressed-json` / `json` block.
pub fn load_str(text: &str) -> Result<Scene, Error> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let owned;
    let json = if text.trim_start().starts_with('{') {
        text
    } else {
        owned = obsidian::extract_json(text)?;
        &owned
    };
    let mut scene: Scene = serde_json::from_str(json)?;
    if scene.elements.is_empty() {
        // `Scene` defaults a missing `elements`; a drawing must have the array (like the editor).
        #[derive(serde::Deserialize)]
        struct Drawing {
            #[allow(dead_code)]
            elements: Vec<serde::de::IgnoredAny>,
        }
        serde_json::from_str::<Drawing>(json)
            .map_err(|_| Error::Format("the drawing has no `elements` array".into()))?;
    }
    // Like Excalidraw's `restoreElements`: drop deleted, legacy `selection` and invisibly small elements.
    scene.elements.retain(|e| !e.is_deleted && e.kind != "selection" && !e.is_invisibly_small());
    Ok(scene)
}

/// Options for whole-scene export.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    /// Device pixels per scene unit.
    pub scale: f32,
    /// Padding around the scene bounds, in scene units (excalidraw.com exports use 10).
    pub padding: f32,
    /// Paint `appState.viewBackgroundColor` behind the drawing.
    pub background: bool,
    /// `exportWithDarkMode`: the image as the dark theme shows it (light by default, like
    /// Excalidraw's export).
    pub theme: Theme,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { scale: 1.0, padding: 10.0, background: true, theme: Theme::Light }
    }
}

impl Scene {
    pub(crate) fn display(&self) -> &display::DisplayList {
        // Geometry depends on the ellipse setting, so each value has its own list.
        self.display[usize::from(ellipse_hooks())].get_or_init(|| display::DisplayList::build(self))
    }

    /// Canvas primitives in paint order, excluding offscreen items and the frame names
    /// drawn separately by the app. The view maps scene coordinates to device pixels.
    pub fn visible_canvas_items(
        &self,
        view: tiny_skia::Transform,
        width: u32,
        height: u32,
    ) -> impl Iterator<Item = &display::Item> {
        self.display()
            .items
            .iter()
            .filter(move |item| !item.frame_label && raster::visible(item, view, width as f32, height as f32))
    }

    /// Bounds of all visible elements the way Excalidraw's export computes them
    /// (`getCommonBounds`: rotation aware, hand-drawn curves for lines), or `None` for an empty
    /// scene. Stroke widths are not included, same as Excalidraw.
    pub fn bounds(&self) -> Option<Bounds> {
        self.display().export_bounds
    }

    /// Background colour from `appState.viewBackgroundColor`, white if absent.
    pub fn background(&self) -> tiny_skia::Color {
        self.background_rgba().to_skia()
    }

    /// What the canvas behind the drawing looks like in `theme`: the background through the
    /// theme's filter (`#ffffff` is `#121212` in the dark theme).
    pub fn canvas_background(&self, theme: Theme) -> tiny_skia::Color {
        theme.canvas(self.background_rgba()).to_skia()
    }

    fn background_rgba(&self) -> color::Rgba {
        self.app_state.view_background_color.as_deref().and_then(color::Rgba::parse).unwrap_or(color::Rgba::WHITE)
    }
}

/// Draw the scene into `pixmap`. `transform` maps scene units to pixmap pixels, so the viewer
/// can render just its viewport at the current pan/zoom. Does not clear the pixmap.
pub fn render(scene: &Scene, pixmap: &mut tiny_skia::PixmapMut<'_>, transform: tiny_skia::Transform) {
    render_themed(scene, pixmap, transform, Theme::Light);
}

/// [`render`] in `theme`, as an export draws it (frame names filtered with the rest).
pub fn render_themed(
    scene: &Scene,
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    transform: tiny_skia::Transform,
    theme: Theme,
) {
    raster::draw(scene.display(), pixmap, transform, raster::Look { theme });
}

/// Most pixels [`render_to_pixmap`] allocates: 16384 x 16384 (1 GiB of RGBA), the canvas area
/// limit of Safari and Chrome.
pub const MAX_EXPORT_PIXELS: u64 = 16384 * 16384;

/// Render the whole scene to a new pixmap, cropped to its bounds plus padding. Fails with
/// [`Error::Empty`] when there is nothing to draw and [`Error::TooLarge`] when the image would be
/// over [`MAX_EXPORT_PIXELS`].
pub fn render_to_pixmap(scene: &Scene, opts: &ExportOptions) -> Result<tiny_skia::Pixmap, Error> {
    let b = scene.bounds().ok_or(Error::Empty)?;
    // Sized in f32 as before (so normal exports keep their exact size); a huge scene or scale then
    // becomes infinity, which the budget check rejects. The area is computed in f64.
    let side = |extent: f32| f64::from(((extent + 2.0 * opts.padding) * opts.scale).ceil().max(1.0));
    let (w, h) = (side(b.width()), side(b.height()));
    let too_large = Error::TooLarge { width: w as u64, height: h as u64 };
    if w * h > MAX_EXPORT_PIXELS as f64 {
        return Err(too_large);
    }
    let mut pixmap = tiny_skia::Pixmap::new(w as u32, h as u32).ok_or(too_large)?;
    if opts.background {
        pixmap.fill(scene.canvas_background(opts.theme));
    }
    let transform = tiny_skia::Transform::from_translate(opts.padding - b.min_x, opts.padding - b.min_y)
        .post_scale(opts.scale, opts.scale);
    render_themed(scene, &mut pixmap.as_mut(), transform, opts.theme);
    Ok(pixmap)
}

/// Render the whole scene as a standalone SVG document, cropped to its bounds plus padding. A dark
/// export is Excalidraw's: the light SVG with `filter="invert(93%) hue-rotate(180deg)"` on the
/// root and `IMAGE_INVERT_FILTER` on raster images (`exportToSvg` with `exportWithDarkMode`).
pub fn render_to_svg(scene: &Scene, opts: &ExportOptions) -> String {
    let Some(b) = scene.bounds() else {
        return String::from(r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#);
    };
    let width = b.width() + 2.0 * opts.padding;
    let height = b.height() + 2.0 * opts.padding;
    // `renderElementToSvg` wraps every element with a link in `<a href="normalizeLink(link)">`.
    let links: std::collections::HashMap<&str, String> = scene
        .elements
        .iter()
        .filter(|e| !e.is_deleted)
        .filter_map(|e| e.link.as_deref().filter(|l| !l.is_empty()).map(|l| (e.id.as_str(), link::normalize_link(l))))
        .collect();
    svg::write_svg(
        scene.display(),
        width,
        height,
        opts.scale,
        (opts.padding - b.min_x, opts.padding - b.min_y),
        opts.background.then(|| scene.background_rgba()),
        &links,
        opts.theme,
    )
}
