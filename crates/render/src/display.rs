//! The backend-independent description of a scene: styled paths in element-local coordinates with
//! a placement transform. Both the raster (`tiny-skia`) and the SVG writers consume it.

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

#[derive(Debug, Clone)]
pub struct Item {
    /// Element-local to scene space (`translate(x, y) * rotate(angle, cx, cy)`).
    pub transform: Transform,
    /// 0 to 1, applied to every fill and stroke separately like Excalidraw's SVG export.
    pub opacity: f32,
    pub paths: Vec<StyledPath>,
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

        let by_id: std::collections::HashMap<&str, &Element> =
            scene.elements.iter().map(|e| (e.id.as_str(), e)).collect();

        let mut items = Vec::new();
        let mut export_bounds: Option<Bounds> = None;
        let mut merge = |b: Bounds| {
            export_bounds = Some(match export_bounds {
                None => b,
                Some(a) => Bounds {
                    min_x: a.min_x.min(b.min_x),
                    min_y: a.min_y.min(b.min_y),
                    max_x: a.max_x.max(b.max_x),
                    max_y: a.max_y.max(b.max_y),
                },
            });
        };

        // Excalidraw draws a bound label right after its container, not at its own z-index.
        let mut bound_text: std::collections::HashMap<&str, Vec<&Element>> = std::collections::HashMap::new();
        for el in &scene.elements {
            if el.kind == "text"
                && let Some(container) = el.container_id.as_deref()
                && by_id.contains_key(container)
            {
                bound_text.entry(container).or_default().push(el);
            }
        }

        let push = |el: &Element, items: &mut Vec<Item>, merge: &mut dyn FnMut(Bounds)| {
            if let Some(built) = shape::build_element(el, &ctx) {
                merge(built.export_bounds);
                if let Some(item) = built.into_item() {
                    items.push(item);
                }
            }
        };

        for el in &scene.elements {
            if el.is_deleted {
                continue;
            }
            if el.kind == "text"
                && let Some(container) = el.container_id.as_deref()
                && by_id.contains_key(container)
            {
                // drawn with its container
                continue;
            }
            push(el, &mut items, &mut merge);
            if let Some(labels) = bound_text.get(el.id.as_str()) {
                for label in labels {
                    if !label.is_deleted {
                        push(label, &mut items, &mut merge);
                    }
                }
            }
        }

        DisplayList { items, export_bounds }
    }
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
