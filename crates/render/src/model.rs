//! Serde model of the `.excalidraw` file format. Unknown fields are ignored; fields the
//! renderer does not need are not modelled.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    Bounds,
    color::Rgba,
    display::{DisplayList, ElementCache},
};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub app_state: AppState,
    /// Embedded binary files (images), keyed by `fileId`. Shared between clones of the scene.
    #[serde(default, deserialize_with = "deserialize_files")]
    pub files: Arc<HashMap<String, BinaryFile>>,
    /// Geometry built from the elements, computed on first use, one per [`crate::ellipse_hooks`]
    /// value (index 1: on) so changing the setting never reuses the other one. Not part of the file.
    #[serde(skip)]
    pub(crate) display: [OnceLock<DisplayList>; 2],
    /// Geometry per element keyed by id and version, shared by all clones of this scene so an
    /// edit only rebuilds the elements that changed.
    #[serde(skip)]
    pub(crate) cache: Arc<Mutex<ElementCache>>,
    /// Elements that are not drawn right now (a text element while its editor is open). Not part
    /// of the file.
    #[serde(skip)]
    pub hidden: Arc<std::collections::HashSet<String>>,
    /// Elements drawn faded because they are about to be erased (Excalidraw's eraser tool). Not
    /// part of the file.
    #[serde(skip)]
    pub faded: Arc<std::collections::HashSet<String>>,
}

impl Clone for Scene {
    /// Clones the data; the per-element geometry cache is shared, the assembled display list is
    /// not (it is cheap to assemble from the cache).
    fn clone(&self) -> Self {
        Self {
            elements: self.elements.clone(),
            app_state: self.app_state.clone(),
            files: self.files.clone(),
            display: Default::default(),
            cache: self.cache.clone(),
            hidden: self.hidden.clone(),
            faded: self.faded.clone(),
        }
    }
}

impl Scene {
    /// Forget the assembled display list after the elements were changed. The per-element
    /// geometry cache stays: unchanged elements (same id and `version`) are not rebuilt.
    pub fn invalidate(&mut self) {
        self.display = Default::default();
    }
}

/// `files`, keyed by `fileId`. Leniently: an entry that is not a valid file is skipped (and a
/// `files` that is not an object is empty), so one broken attachment does not hide every image.
/// Also used by the editor, which keeps the raw JSON of every entry for saving.
pub fn deserialize_files<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<HashMap<String, BinaryFile>>, D::Error> {
    let serde_json::Value::Object(entries) = serde_json::Value::deserialize(d)? else {
        return Ok(Arc::default());
    };
    let files = entries.into_iter().filter_map(|(id, v)| Some((id, BinaryFile::deserialize(v).ok()?))).collect();
    Ok(Arc::new(files))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub view_background_color: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryFile {
    pub mime_type: Option<String>,
    /// The file as a `data:` URL: the one copy of its data, shared with whatever draws it.
    #[serde(rename = "dataURL")]
    pub data_url: Option<Arc<str>>,
    #[serde(skip)]
    image: std::sync::OnceLock<Option<Arc<crate::image::ImageSource>>>,
}

impl BinaryFile {
    /// The file as an image the renderer can draw, `None` if it is not one (no data, not a PNG or
    /// JPEG, too large). Its header is read the first time; every element showing the file, in
    /// every snapshot of the scene, shares the result.
    pub fn image(&self) -> Option<Arc<crate::image::ImageSource>> {
        self.image.get_or_init(|| crate::image::ImageSource::open(self.data_url.as_ref()?)).clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Roundness {
    #[serde(rename = "type")]
    pub kind: i32,
    pub value: Option<f64>,
}

/// An entry of `boundElements`: an arrow or text bound to this element.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct BoundElement {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// `startBinding` / `endBinding` of an arrow.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub element_id: String,
    #[serde(default)]
    pub focus: f64,
    #[serde(default)]
    pub gap: f64,
    /// Elbow arrows only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_point: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "default_stroke")]
    pub stroke_color: String,
    #[serde(default = "default_background")]
    pub background_color: String,
    #[serde(default = "default_fill_style")]
    pub fill_style: String,
    #[serde(default = "default_stroke_width")]
    pub stroke_width: f64,
    #[serde(default = "default_stroke_style")]
    pub stroke_style: String,
    #[serde(default = "default_roughness")]
    pub roughness: f64,
    /// 0 to 100.
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default)]
    pub seed: f64,
    #[serde(default)]
    pub roundness: Option<Roundness>,
    #[serde(default)]
    pub is_deleted: bool,
    /// Line/arrow/freedraw points, relative to (x, y).
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub pressures: Vec<f64>,
    #[serde(default)]
    pub simulate_pressure: bool,
    /// Present on freedraw strokes once the pointer was released.
    #[serde(default)]
    pub last_committed_point: Option<[f64; 2]>,
    #[serde(default)]
    pub start_arrowhead: Option<String>,
    /// `None` means the key is missing (Excalidraw then draws a plain `"arrow"` head); `Some(None)`
    /// is an explicit `null`.
    #[serde(default, deserialize_with = "present_or_null")]
    pub end_arrowhead: Option<Option<String>>,
    #[serde(default)]
    pub elbowed: bool,
    #[serde(default)]
    pub polygon: bool,
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_font_size")]
    pub font_size: f64,
    #[serde(default = "default_font_family", deserialize_with = "lenient_font_family")]
    pub font_family: i64,
    #[serde(default = "default_text_align")]
    pub text_align: String,
    #[serde(default = "default_vertical_align")]
    pub vertical_align: String,
    #[serde(default)]
    pub container_id: Option<String>,
    #[serde(default)]
    pub line_height: Option<f64>,
    #[serde(default)]
    pub file_id: Option<String>,
    #[serde(default)]
    pub frame_id: Option<String>,
    /// Frame title (`frame` / `magicframe`); null means the default "Frame".
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub scale: Option<[f64; 2]>,
    #[serde(default)]
    pub crop: Option<Crop>,
    // Fields the renderer ignores but the editor reads and writes.
    #[serde(default)]
    pub version: f64,
    #[serde(default)]
    pub version_nonce: f64,
    /// Milliseconds since the epoch of the last change.
    #[serde(default)]
    pub updated: f64,
    /// Fractional index (z-order key) written by Excalidraw 0.18.
    #[serde(default)]
    pub index: Option<String>,
    #[serde(default)]
    pub group_ids: Vec<String>,
    #[serde(default)]
    pub bound_elements: Option<Vec<BoundElement>>,
    #[serde(default)]
    pub start_binding: Option<Binding>,
    #[serde(default)]
    pub end_binding: Option<Binding>,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub locked: bool,
    /// The text before wrapping (`text` is the wrapped text for bound and fixed-width text).
    #[serde(default)]
    pub original_text: Option<String>,
    /// Text only: whether the width follows the content.
    #[serde(default = "default_true")]
    pub auto_resize: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub natural_width: f64,
    pub natural_height: f64,
}

fn default_true() -> bool {
    true
}
fn default_stroke() -> String {
    "#1e1e1e".into()
}
fn default_background() -> String {
    "transparent".into()
}
fn default_fill_style() -> String {
    "solid".into()
}
fn default_stroke_width() -> f64 {
    2.0
}
fn default_stroke_style() -> String {
    "solid".into()
}
fn default_roughness() -> f64 {
    1.0
}
fn default_opacity() -> f64 {
    100.0
}
fn default_font_size() -> f64 {
    20.0
}
fn default_font_family() -> i64 {
    5
}
fn default_text_align() -> String {
    "left".into()
}
fn default_vertical_align() -> String {
    "top".into()
}

fn present_or_null<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Ok(Some(Option::<String>::deserialize(d)?))
}

/// Excalidraw files store `fontFamily` as a number; be forgiving about anything else.
fn lenient_font_family<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).unwrap_or(5))
}

impl Element {
    /// Unrotated bounding box of the element's own box (or points). For the box Excalidraw
    /// uses for export, see [`Scene::bounds`].
    pub fn bounds(&self) -> Bounds {
        if !self.points.is_empty() {
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for [px, py] in &self.points {
                min_x = min_x.min(*px);
                min_y = min_y.min(*py);
                max_x = max_x.max(*px);
                max_y = max_y.max(*py);
            }
            return Bounds {
                min_x: (self.x + min_x) as f32,
                min_y: (self.y + min_y) as f32,
                max_x: (self.x + max_x) as f32,
                max_y: (self.y + max_y) as f32,
            };
        }
        Bounds {
            min_x: self.x as f32,
            min_y: self.y as f32,
            max_x: (self.x + self.width) as f32,
            max_y: (self.y + self.height) as f32,
        }
    }

    /// `isInvisiblySmallElement`: lines and strokes need two points, everything else a size.
    pub fn is_invisibly_small(&self) -> bool {
        match self.kind.as_str() {
            "line" | "arrow" | "freedraw" => self.points.len() < 2,
            _ => self.width == 0.0 && self.height == 0.0,
        }
    }

    pub fn opacity_fraction(&self) -> f32 {
        (self.opacity / 100.0).clamp(0.0, 1.0) as f32
    }
}

/// Parse a CSS colour as found in Excalidraw files (see [`Rgba::parse`]).
pub fn parse_color(s: &str) -> Option<tiny_skia::Color> {
    Rgba::parse(s).map(Rgba::to_skia)
}
