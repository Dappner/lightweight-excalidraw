//! Parse `.excalidraw` scenes and render them.
//!
//! This is the public contract the app and `exrender` code against. The bodies are a
//! placeholder (elements drawn as plain bounding boxes) until the real renderer lands.

pub mod model;

pub use model::{Element, Scene};
pub use tiny_skia;

use std::path::Path;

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
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Json(e) => write!(f, "invalid excalidraw JSON: {e}"),
            Error::Format(m) => f.write_str(m),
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

/// Load a `.excalidraw` (JSON) file. Obsidian's `.excalidraw.md` support comes later.
pub fn load(path: &Path) -> Result<Scene, Error> {
    let text = std::fs::read_to_string(path)?;
    load_str(&text)
}

pub fn load_str(text: &str) -> Result<Scene, Error> {
    let mut scene: Scene = serde_json::from_str(text)?;
    scene.elements.retain(|e| !e.is_deleted);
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
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { scale: 1.0, padding: 10.0, background: true }
    }
}

impl Scene {
    /// Axis-aligned bounds of all visible elements, or `None` for an empty scene.
    pub fn bounds(&self) -> Option<Bounds> {
        self.elements.iter().map(Element::bounds).reduce(|a, b| Bounds {
            min_x: a.min_x.min(b.min_x),
            min_y: a.min_y.min(b.min_y),
            max_x: a.max_x.max(b.max_x),
            max_y: a.max_y.max(b.max_y),
        })
    }

    /// Background colour from `appState.viewBackgroundColor`, white if absent.
    pub fn background(&self) -> tiny_skia::Color {
        self.app_state
            .view_background_color
            .as_deref()
            .and_then(model::parse_color)
            .unwrap_or(tiny_skia::Color::WHITE)
    }
}

/// Draw the scene into `pixmap`. `transform` maps scene units to pixmap pixels, so the viewer
/// can render just its viewport at the current pan/zoom. Does not clear the pixmap.
pub fn render(scene: &Scene, pixmap: &mut tiny_skia::PixmapMut<'_>, transform: tiny_skia::Transform) {
    // Placeholder: stroke each element's bounding box.
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke { width: 1.0, ..Default::default() };
    for el in &scene.elements {
        let b = el.bounds();
        let Some(rect) = tiny_skia::Rect::from_ltrb(b.min_x, b.min_y, b.max_x.max(b.min_x + 1.0), b.max_y.max(b.min_y + 1.0))
        else {
            continue;
        };
        paint.set_color(model::parse_color(&el.stroke_color).unwrap_or(tiny_skia::Color::BLACK));
        let path = tiny_skia::PathBuilder::from_rect(rect);
        pixmap.stroke_path(&path, &paint, &stroke, transform, None);
    }
}

/// Render the whole scene to a new pixmap, cropped to its bounds plus padding.
pub fn render_to_pixmap(scene: &Scene, opts: &ExportOptions) -> Option<tiny_skia::Pixmap> {
    let b = scene.bounds()?;
    let w = ((b.width() + 2.0 * opts.padding) * opts.scale).ceil().max(1.0) as u32;
    let h = ((b.height() + 2.0 * opts.padding) * opts.scale).ceil().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    if opts.background {
        pixmap.fill(scene.background());
    }
    let transform = tiny_skia::Transform::from_translate(opts.padding - b.min_x, opts.padding - b.min_y)
        .post_scale(opts.scale, opts.scale);
    render(scene, &mut pixmap.as_mut(), transform);
    Some(pixmap)
}

/// Render the whole scene as a standalone SVG document. Not implemented yet.
pub fn render_to_svg(_scene: &Scene, _opts: &ExportOptions) -> String {
    String::from(r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#)
}
