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
    /// Decoded pixels, `None` when the data is missing or in an unsupported format (the element is
    /// then drawn as a grey placeholder, like Excalidraw's canvas does).
    pub pixmap: Option<Arc<tiny_skia::Pixmap>>,
    /// The original `data:` URL, embedded as is in SVG output.
    pub data_url: Option<Arc<str>>,
    pub width: f32,
    pub height: f32,
    pub natural: Option<(u32, u32)>,
    /// Visible part of the image in image pixels (`x, y, width, height`) when cropped.
    pub crop: Option<[f32; 4]>,
    pub crop_natural: Option<(f32, f32)>,
    /// Corner radius of the clip, 0 for none.
    pub radius: f32,
    /// Mirrored horizontally / vertically.
    pub flip: (bool, bool),
}

#[derive(Debug, Clone)]
pub struct Item {
    /// Element-local to scene space (`translate(x, y) * rotate(angle, cx, cy)`).
    pub transform: Transform,
    /// 0 to 1, applied to every fill and stroke separately like Excalidraw's SVG export.
    pub opacity: f32,
    pub paths: Vec<StyledPath>,
    /// An embedded image, drawn below `paths`.
    pub image: Option<ImagePaint>,
    /// A rectangle (element-local) that is erased from the item, used for labelled arrows.
    pub knockout: Option<Rect>,
    /// Conservative scene-space bounds, for culling.
    pub bounds: Bounds,
}

#[derive(Debug, Clone, Default)]
pub struct DisplayList {
    pub items: Vec<Item>,
    /// Scene bounds the way Excalidraw's export computes them (without padding).
    pub export_bounds: Option<Bounds>,
}

impl DisplayList {
    pub fn build(scene: &Scene) -> DisplayList {
        let background =
            Rgba::parse(scene.app_state.view_background_color.as_deref().unwrap_or("#ffffff")).unwrap_or(Rgba::WHITE);
        let ctx = shape::ShapeContext { background, scene };

        let by_id: HashMap<&str, &Element> = scene.elements.iter().map(|e| (e.id.as_str(), e)).collect();
        let is_bound_text =
            |el: &Element| el.kind == "text" && el.container_id.as_deref().is_some_and(|c| by_id.contains_key(c));

        // Excalidraw draws a bound label right after its container, not at its own z-index.
        let mut labels: HashMap<&str, Vec<&Element>> = HashMap::new();
        for el in scene.elements.iter().filter(|e| !e.is_deleted && is_bound_text(e)) {
            labels.entry(el.container_id.as_deref().unwrap()).or_default().push(el);
        }

        let mut items = Vec::new();
        let mut export_bounds: Option<Bounds> = None;
        let mut push = |built: shape::Built, knockout: Option<tiny_skia::Rect>| {
            let b = built.export_bounds;
            export_bounds = Some(match export_bounds {
                None => b,
                Some(a) => Bounds {
                    min_x: a.min_x.min(b.min_x),
                    min_y: a.min_y.min(b.min_y),
                    max_x: a.max_x.max(b.max_x),
                    max_y: a.max_y.max(b.max_y),
                },
            });
            if let Some(mut item) = built.into_item() {
                item.knockout = knockout;
                items.push(item);
            }
        };

        for el in scene.elements.iter().filter(|e| !e.is_deleted && !is_bound_text(e)) {
            let container = build_guarded(el, &ctx);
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
                push(built, knockout);
            }
            if placed.is_empty() {
                for label in element_labels {
                    if let Some(built) = build_guarded(label, &ctx) {
                        push(built, None);
                    }
                }
            } else {
                for label in &placed {
                    if let Some(built) = build_guarded(label, &ctx) {
                        push(built, None);
                    }
                }
            }
        }

        DisplayList { items, export_bounds }
    }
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
