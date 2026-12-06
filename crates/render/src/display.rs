//! The backend-independent description of a scene: styled paths in element-local coordinates with
//! a placement transform. Both the raster (`tiny-skia`) and the SVG writers consume it.

use std::{collections::HashMap, sync::Arc};

use tiny_skia::{FillRule, Path, Rect, Transform};

use crate::{
    Bounds,
    color::Rgba,
    model::{Element, Scene},
    shape,
};

/// `ELEMENT_READY_TO_ERASE_OPACITY` (20 percent): the opacity factor of an element about to be erased.
pub const ELEMENT_READY_TO_ERASE_OPACITY: f32 = 0.2;

/// How a path is stroked. Excalidraw uses round caps and joins everywhere.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeStyle {
    pub color: Rgba,
    pub width: f32,
    pub dash: Option<Vec<f32>>,
}

#[derive(Debug, Clone)]
pub struct StyledPath {
    pub path: Path,
    pub fill: Option<(Rgba, FillRule)>,
    pub stroke: Option<StrokeStyle>,
}

/// An embedded raster image in element-local coordinates: it fills `(0, 0, width, height)`.
#[derive(Debug, Clone)]
pub struct ImagePaint {
    /// Where the pixels come from, `None` when the data is missing or in an unsupported format
    /// (the element is then drawn as a grey placeholder, like Excalidraw's canvas does). Shared by
    /// every element that shows the same file.
    pub source: Option<Arc<crate::image::ImageSource>>,
    pub width: f32,
    pub height: f32,
    /// Visible part of the image in image pixels (`x, y, width, height`) when cropped.
    pub crop: Option<[f32; 4]>,
    pub crop_natural: Option<(f32, f32)>,
    /// Corner radius of the clip, 0 for none.
    pub radius: f32,
    /// Mirrored horizontally / vertically.
    pub flip: (bool, bool),
}

impl ImagePaint {
    /// How many device pixels one pixel of the image covers under `transform` (element-local to
    /// device pixels): what decides how finely the image is decoded.
    pub fn scale(&self, transform: Transform) -> f32 {
        let Some(source) = &self.source else { return 1.0 };
        // Element-local units per image pixel, as `image_transform` maps them.
        let (w, h) = (source.natural.0 as f32, source.natural.1 as f32);
        let (nw, nh) = self.crop_natural.unwrap_or((w, h));
        let (cw, ch) = self.crop.map_or((w, h), |[_, _, cw, ch]| (cw * w / nw, ch * h / nh));
        let (sx, sy) = (self.width / cw.max(1e-6), self.height / ch.max(1e-6));
        (transform.sx.hypot(transform.ky) * sx).max(transform.kx.hypot(transform.sy) * sy)
    }

    /// The pixels to draw in `theme` under `transform` (element-local to device pixels): decoded
    /// no finer than they are drawn. In the dark theme raster images go through
    /// `IMAGE_INVERT_FILTER` and then the canvas filter, so they keep (roughly) their colours.
    pub fn pixels(&self, theme: crate::theme::Theme, transform: Transform) -> Option<Arc<tiny_skia::Pixmap>> {
        self.source.as_ref()?.pixels(theme.is_dark(), self.scale(transform))
    }
}

/// An embedded image's original file: bytes that decoded successfully and the MIME type of the
/// format they were detected as, never the file's own `data:` URL text.
#[derive(Debug, Clone)]
pub struct EncodedImage {
    pub mime: &'static str,
    pub bytes: Arc<[u8]>,
}

impl EncodedImage {
    /// A canonical `data:<mime>;base64,<bytes>` URL (only base64 characters after the header).
    pub fn data_url(&self) -> String {
        use base64::Engine;
        format!("data:{};base64,{}", self.mime, base64::engine::general_purpose::STANDARD.encode(&self.bytes))
    }
}

#[derive(Debug, Clone)]
pub struct Item {
    /// Element-local to scene space (`translate(x, y) * rotate(angle, cx, cy)`).
    pub transform: Transform,
    /// 0 to 1, applied to every fill and stroke separately like Excalidraw's SVG export.
    pub opacity: f32,
    pub paths: Arc<Vec<StyledPath>>,
    /// An embedded image, drawn below `paths`.
    pub image: Option<ImagePaint>,
    /// A rectangle (element-local) that is erased from the item, used for labelled arrows.
    pub knockout: Option<Rect>,
    /// Scene-space rectangle the item is clipped to: the frame an element belongs to.
    pub clip: Option<Rect>,
    /// Conservative scene-space bounds, for culling.
    pub bounds: Bounds,
    /// Id of the element this item draws (a frame's name label has `<frame id>-label`).
    pub id: Arc<str>,
    /// Hash of everything that decides how the item looks (the element's id, `version`,
    /// `versionNonce`, geometry, and the frame clip and label knock-out it is drawn with). Two
    /// frames drawing an item with the same id and key look the same, so an incremental
    /// renderer only redraws what changed.
    pub key: u64,
    /// The item is a frame's name (`addFrameLabelsAsTextElements`), which the dark theme colours
    /// with `FRAME_STYLE.nameColorDarkTheme`.
    pub frame_label: bool,
}

#[derive(Debug, Clone, Default)]
pub struct DisplayList {
    pub items: Vec<Item>,
    /// Scene bounds the way Excalidraw's export computes them (without padding).
    pub export_bounds: Option<Bounds>,
}

/// What is cached per element: its geometry as a ready-to-use item, independent of where the
/// element sits in the scene (frame clips and label knock-outs are applied when assembling).
#[derive(Debug)]
pub(crate) struct CachedBuild {
    pub item: Option<Item>,
    pub id: Arc<str>,
    pub key_hash: u64,
    pub export_bounds: Bounds,
    pub center: (f64, f64),
}

#[derive(Debug, PartialEq, Hash)]
struct CacheKey {
    version: u64,
    nonce: u64,
    geometry: [u64; 5],
    content: u64,
    background: Rgba,
    /// [`crate::ellipse_hooks`], which changes how ellipses are drawn.
    hooks: bool,
}

impl CacheKey {
    fn of(el: &Element, background: Rgba) -> CacheKey {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        el.text.hash(&mut h);
        el.points.len().hash(&mut h);
        el.name.hash(&mut h);
        CacheKey {
            version: el.version.to_bits(),
            nonce: el.version_nonce.to_bits(),
            geometry: [el.x, el.y, el.width, el.height, el.angle].map(f64::to_bits),
            content: h.finish(),
            background,
            hooks: crate::ellipse_hooks(),
        }
    }
}

/// Geometry per element, keyed by id (plus a slot for variants) and validated by the element's
/// `version`, `versionNonce` and geometry. Shared by all clones of a [`Scene`], so editing one
/// element only rebuilds that element.
#[derive(Debug, Default)]
pub struct ElementCache {
    entries: HashMap<String, (CacheKey, Arc<CachedBuild>)>,
}

impl ElementCache {
    /// Number of cached elements (for tests and benchmarks).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl DisplayList {
    pub fn build(scene: &Scene) -> DisplayList {
        let background =
            Rgba::parse(scene.app_state.view_background_color.as_deref().unwrap_or("#ffffff")).unwrap_or(Rgba::WHITE);
        let ctx = shape::ShapeContext { background, scene };
        let mut cache_guard = scene.cache.lock().unwrap_or_else(|e| e.into_inner());
        let cache = &mut *cache_guard;
        let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut cached = |el: &Element, slot: &str| -> Option<Arc<CachedBuild>> {
            let key = CacheKey::of(el, background);
            let id = if slot.is_empty() { el.id.clone() } else { format!("{}#{slot}", el.id) };
            used.insert(id.clone());
            if let Some((k, b)) = cache.entries.get(&id)
                && *k == key
            {
                return Some(b.clone());
            }
            let built = build_guarded(el, &ctx)?;
            let (export_bounds, center) = (built.export_bounds, built.center);
            let key_hash = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                id.hash(&mut h);
                key.hash(&mut h);
                h.finish()
            };
            let entry = Arc::new(CachedBuild {
                item: built.into_item(),
                id: id.as_str().into(),
                key_hash,
                export_bounds,
                center,
            });
            cache.entries.insert(id, (key, entry.clone()));
            Some(entry)
        };

        let by_id: HashMap<&str, &Element> = scene.elements.iter().map(|e| (e.id.as_str(), e)).collect();
        let is_bound_text =
            |el: &Element| el.kind == "text" && el.container_id.as_deref().is_some_and(|c| by_id.contains_key(c));

        // Excalidraw draws a bound label right after its container, not at its own z-index.
        let mut labels: HashMap<&str, Vec<&Element>> = HashMap::new();
        for el in scene
            .elements
            .iter()
            .filter(|e| !e.is_deleted && !scene.hidden.contains(&e.id) && !e.is_invisibly_small() && is_bound_text(e))
        {
            labels.entry(el.container_id.as_deref().unwrap()).or_default().push(el);
        }

        let mut items = Vec::new();
        let mut export_bounds: Option<Bounds> = None;
        let mut push = |built: Arc<CachedBuild>,
                        knockout: Option<tiny_skia::Rect>,
                        clip: Option<tiny_skia::Rect>,
                        root: bool,
                        frame_label: bool| {
            let b = built.export_bounds;
            // Excalidraw sizes the export from root elements only: children of frames do not count.
            if root {
                export_bounds = Some(match export_bounds {
                    None => b,
                    Some(a) => Bounds {
                        min_x: a.min_x.min(b.min_x),
                        min_y: a.min_y.min(b.min_y),
                        max_x: a.max_x.max(b.max_x),
                        max_y: a.max_y.max(b.max_y),
                    },
                });
            }
            if let Some(mut item) = built.item.clone() {
                item.knockout = knockout;
                item.clip = clip;
                item.id = built.id.clone();
                item.frame_label = frame_label;
                // Elements pending erasure (and children of a frame pending erasure) are faded.
                let faded = !scene.faded.is_empty()
                    && (scene.faded.contains(&*built.id)
                        || by_id
                            .get(&*built.id)
                            .and_then(|e| e.frame_id.as_deref())
                            .is_some_and(|f| scene.faded.contains(f)));
                if faded {
                    item.opacity *= ELEMENT_READY_TO_ERASE_OPACITY;
                }
                item.key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    built.key_hash.hash(&mut h);
                    let bits =
                        |r: Option<Rect>| r.map(|r| [r.left(), r.top(), r.right(), r.bottom()].map(f32::to_bits));
                    item.opacity.to_bits().hash(&mut h);
                    bits(knockout).hash(&mut h);
                    bits(clip).hash(&mut h);
                    h.finish()
                };
                items.push(item);
            }
        };

        for el in scene
            .elements
            .iter()
            .filter(|e| !e.is_deleted && !scene.hidden.contains(&e.id) && !e.is_invisibly_small() && !is_bound_text(e))
        {
            let clip = frame_clip(el, &by_id);
            let root = el.frame_id.is_none();
            // Excalidraw's export adds each frame's name as a text element just before the frame.
            if matches!(el.kind.as_str(), "frame" | "magicframe")
                && let Some(built) = cached(&frame_label(el), "")
            {
                push(built, None, None, true, true);
            }
            let container = cached(el, "");
            let element_labels = labels.get(el.id.as_str()).map(Vec::as_slice).unwrap_or_default();
            let on_linear = shape::is_linear(&el.kind);

            // Labels on arrows and lines sit at the middle of the line, and the line is cut away
            // behind the label.
            let mut placed: Vec<Element> = Vec::new();
            let mut knockout = None;
            if on_linear && let Some(built) = &container {
                for label in element_labels {
                    let (x, y) = shape::linear_label_position(el, built.center, label);
                    if knockout.is_none() {
                        knockout = tiny_skia::Rect::from_xywh(
                            (x - el.x) as f32,
                            (y - el.y) as f32,
                            label.width as f32,
                            label.height as f32,
                        );
                    }
                    let mut moved = (*label).clone();
                    moved.x = x;
                    moved.y = y;
                    placed.push(moved);
                }
            }
            if let Some(built) = container {
                push(built, knockout, clip, root, false);
            }
            if placed.is_empty() {
                for label in element_labels {
                    if let Some(built) = cached(label, "") {
                        push(built, None, clip, root, false);
                    }
                }
            } else {
                for label in &placed {
                    if let Some(built) = cached(label, "placed") {
                        push(built, None, clip, root, false);
                    }
                }
            }
        }

        // Forget geometry of elements that are gone.
        cache.entries.retain(|id, _| used.contains(id));
        DisplayList { items, export_bounds }
    }
}

/// The frame name as a text element (`addFrameLabelsAsTextElements`): 14px Helvetica in grey,
/// sitting 3px above the frame, truncated with "..." to the frame's width.
fn frame_label(frame: &Element) -> Element {
    const FONT_SIZE: f64 = 14.0;
    const LINE_HEIGHT: f64 = 1.25;
    const OFFSET_Y: f64 = 3.0;
    let mut title = frame
        .name
        .clone()
        .unwrap_or_else(|| if frame.kind == "magicframe" { "AI Frame".to_string() } else { "Frame".to_string() });
    if crate::text::text_width(&title, crate::text::HELVETICA, FONT_SIZE) > frame.width {
        let chars: Vec<char> = title.chars().collect();
        for i in (1..=chars.len()).rev() {
            let candidate = format!("{}...", chars[..i].iter().collect::<String>());
            if crate::text::text_width(&candidate, crate::text::HELVETICA, FONT_SIZE) <= frame.width {
                title = candidate;
                break;
            }
        }
    }
    let height = FONT_SIZE * LINE_HEIGHT;
    let json = serde_json::json!({
        "id": format!("{}-label", frame.id),
        "type": "text",
        "x": frame.x,
        "y": frame.y - OFFSET_Y - height,
        "width": frame.width,
        "height": height,
        "strokeColor": "#999999",
        "text": title,
        "fontSize": FONT_SIZE,
        "fontFamily": crate::text::HELVETICA,
        "lineHeight": LINE_HEIGHT,
        "textAlign": "left",
    });
    serde_json::from_value(json).expect("frame label element")
}

/// The frame rectangle an element is clipped to, if it belongs to a frame.
fn frame_clip(el: &Element, by_id: &HashMap<&str, &Element>) -> Option<Rect> {
    let frame = by_id.get(el.frame_id.as_deref()?)?;
    if !matches!(frame.kind.as_str(), "frame" | "magicframe") {
        return None;
    }
    Rect::from_xywh(frame.x as f32, frame.y as f32, frame.width as f32, frame.height as f32)
}

/// Build one element, treating a panic caused by degenerate input (NaN sizes, absurd values) as
/// "draws nothing" so one bad element cannot take the viewer down.
fn build_guarded(el: &Element, ctx: &shape::ShapeContext) -> Option<shape::Built> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shape::build_element(el, ctx))).unwrap_or(None)
}

/// Bounds of `rect` after `transform`, grown by `margin`.
pub fn transformed_bounds(rect: Rect, transform: Transform, margin: f32) -> Bounds {
    let corners = [
        (rect.left(), rect.top()),
        (rect.right(), rect.top()),
        (rect.right(), rect.bottom()),
        (rect.left(), rect.bottom()),
    ];
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in corners {
        let tx = transform.sx * x + transform.kx * y + transform.tx;
        let ty = transform.ky * x + transform.sy * y + transform.ty;
        min_x = min_x.min(tx);
        min_y = min_y.min(ty);
        max_x = max_x.max(tx);
        max_y = max_y.max(ty);
    }
    Bounds { min_x: min_x - margin, min_y: min_y - margin, max_x: max_x + margin, max_y: max_y + margin }
}
