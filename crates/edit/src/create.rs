//! Creating shapes by dragging with a tool.
//!
//! New elements get Excalidraw's defaults (`newElement`, `newLinearElement`,
//! `newFreeDrawElement` in `newElement.ts`; stroke `#1e1e1e`, transparent background, roughness 1,
//! default roundness for rectangles and diamonds, random `seed`, `randomId` ids, fractional
//! `index`). Text is created through [`crate::text_edit`]. Frames get `FRAME_STYLE`
//! (`newFrameElement` from `createFrameElementOnPointerDown`); when a frame is drawn, what lies
//! completely inside joins it (`getElementsInNewFrame`). Shapes drawn inside a frame belong to the
//! frame under the pointer and go just below it in the z-order (`frameId: topLayerFrame`,
//! `Scene.insertElement`). In grid mode shapes, lines, arrows and frames start on the grid and
//! their dragged corner or end snaps to it (`getGridPoint` in `createGenericElementOnPointerDown`,
//! `createFrameElementOnPointerDown`, `handleLinearElementOnPointerDown` and `onPointerMove`);
//! freedraw doesn't, and Cmd/Ctrl turns snapping off.

use serde_json::json;

use crate::{
    Document, Modifiers, Point,
    elements::{new_freedraw, new_linear, new_shape},
    linear::{locked_align_size, set_points, size_from_points},
};

/// Tools that create an element by dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeTool {
    Rectangle,
    Diamond,
    Ellipse,
    /// A 2-point arrow with Excalidraw's default end arrowhead.
    Arrow,
    /// A 2-point line.
    Line,
    Freedraw,
    /// A frame.
    Frame,
}

impl ShapeTool {
    fn kind(self) -> &'static str {
        match self {
            ShapeTool::Rectangle => "rectangle",
            ShapeTool::Diamond => "diamond",
            ShapeTool::Ellipse => "ellipse",
            ShapeTool::Arrow => "arrow",
            ShapeTool::Line => "line",
            ShapeTool::Freedraw => "freedraw",
            ShapeTool::Frame => "frame",
        }
    }
}

/// A shape being drawn.
#[derive(Debug, Clone)]
pub struct CreateGesture {
    pub(crate) tool: ShapeTool,
    pub(crate) id: String,
    pub(crate) start: Point,
    /// The shape an arrow started on (bound when the gesture finishes).
    pub(crate) start_target: Option<String>,
}

impl CreateGesture {
    /// Id of the element being created.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// `getPerfectElementSize` for shapes: make the height follow the width.
fn perfect_size(width: f64, height: f64) -> (f64, f64) {
    (
        width,
        width.abs()
            * if height < 0.0 {
                -1.0
            } else if height > 0.0 {
                1.0
            } else {
                0.0
            },
    )
}

impl Document {
    /// Pointer down with a shape tool: insert the new element at `pointer` (on the grid in grid
    /// mode) with zero size and clear the selection (the new element is selected when the gesture
    /// finishes). `zoom` is only used to bind an arrow that starts on a shape.
    pub fn begin_create(&mut self, tool: ShapeTool, pointer: Point, zoom: f64, mods: Modifiers) -> CreateGesture {
        let id = self.new_id();
        let kind = tool.kind();
        let mut start_target = None;
        // Binding looks at the pointer itself; the element starts on the grid (`originInGrid`).
        let bind_at = pointer;
        let pointer =
            if tool == ShapeTool::Freedraw { pointer } else { crate::grid::grid_point(pointer, self.snap_grid(mods)) };
        if tool == ShapeTool::Frame {
            let mut raw = crate::elements::base(id.clone(), kind, pointer.x, pointer.y, 0.0, 0.0, None);
            raw.insert("strokeColor".into(), json!(crate::frame::FRAME_STROKE_COLOR));
            raw.insert("strokeWidth".into(), crate::document::number(crate::frame::FRAME_STROKE_WIDTH));
            raw.insert("roughness".into(), json!(0));
            raw.insert("opacity".into(), crate::document::number(self.creation.opacity));
            raw.insert("name".into(), serde_json::Value::Null);
            let _ = self.insert(raw);
            self.clear_selection();
            return CreateGesture { tool, id, start: pointer, start_target };
        }
        let frame = self.top_layer_frame_at(pointer);
        let mut raw = match tool {
            ShapeTool::Rectangle | ShapeTool::Diamond | ShapeTool::Ellipse => {
                new_shape(id.clone(), kind, pointer.x, pointer.y)
            }
            ShapeTool::Arrow | ShapeTool::Line => {
                let mut m = new_linear(id.clone(), kind, pointer.x, pointer.y);
                m.insert("points".into(), json!([[0, 0]]));
                if tool == ShapeTool::Arrow && !mods.ctrl {
                    start_target = self.hovered_element_for_binding(bind_at, zoom);
                }
                m
            }
            ShapeTool::Freedraw => {
                let mut m = new_freedraw(id.clone(), pointer.x, pointer.y, true);
                m.insert("points".into(), json!([[0, 0]]));
                m
            }
            ShapeTool::Frame => unreachable!("frames are made above"),
        };
        crate::style::stamp_new_element(&mut raw, &self.creation.clone(), kind);
        // The insert records the selection before the gesture for undo.
        match frame.as_deref().and_then(|f| self.index.get(f).copied()) {
            Some(at) => {
                raw.insert("frameId".into(), json!(frame));
                let _ = self.insert_at(at, raw);
            }
            None => {
                let _ = self.insert(raw);
            }
        }
        self.clear_selection();
        CreateGesture { tool, id, start: pointer, start_target }
    }

    /// Pointer move: size the element to the pointer. Shift makes shapes square / circles and
    /// constrains lines to 15 degree steps, Alt draws from the centre. `pressure` (0 to 1) is
    /// recorded for freedraw when the device reports it. Returns the element a dragged arrow
    /// end would bind to, for the highlight.
    pub fn update_create(
        &mut self,
        g: &CreateGesture,
        pointer: Point,
        pressure: Option<f64>,
        zoom: f64,
        mods: Modifiers,
    ) -> Option<String> {
        let origin = g.start;
        let raw_pointer = pointer;
        let pointer = crate::grid::grid_point(pointer, self.snap_grid(mods));
        match g.tool {
            ShapeTool::Rectangle | ShapeTool::Diamond | ShapeTool::Ellipse | ShapeTool::Frame => {
                // `dragNewElement`
                let mut width = (pointer.x - origin.x).abs();
                let mut height = (pointer.y - origin.y).abs();
                if mods.shift {
                    let signed_h = if pointer.y < origin.y { -height } else { height };
                    (width, height) = perfect_size(width, signed_h);
                    height = height.abs();
                }
                let mut new_x = if pointer.x < origin.x { origin.x - width } else { origin.x };
                let mut new_y = if pointer.y < origin.y { origin.y - height } else { origin.y };
                if mods.alt {
                    width += width;
                    height += height;
                    new_x = origin.x - width / 2.0;
                    new_y = origin.y - height / 2.0;
                }
                self.update(&g.id, |e| {
                    e.x = new_x;
                    e.y = new_y;
                    e.width = width;
                    e.height = height;
                });
                None
            }
            ShapeTool::Arrow | ShapeTool::Line => {
                let el = self.element(&g.id)?.clone();
                let (mut dx, mut dy) = (pointer.x - el.x, pointer.y - el.y);
                if mods.shift {
                    // `getLockedLinearCursorAlignSize` with the pointer itself, not the grid point.
                    (dx, dy) = locked_align_size(Point::new(el.x, el.y), raw_pointer.x, raw_pointer.y);
                }
                self.update(&g.id, |e| set_points(e, vec![[0.0, 0.0], [dx, dy]]));
                if g.tool == ShapeTool::Arrow && !mods.ctrl {
                    return self.hovered_element_for_binding(raw_pointer, zoom);
                }
                None
            }
            ShapeTool::Freedraw => {
                // One sample at a time: no copy of the whole stroke per pointer move.
                let el = self.element(&g.id)?;
                let p = [raw_pointer.x - el.x, raw_pointer.y - el.y];
                if el.points.last() == Some(&p) {
                    return None;
                }
                self.append_point(&g.id, p, pressure);
                None
            }
        }
    }

    /// Pointer up: keep the element (binding an arrow end that was dropped on a shape) and
    /// commit one undo entry, or drop an invisibly small element (a plain click) without a
    /// trace. Returns the id of the kept element, which becomes the selection.
    pub fn finish_create(&mut self, g: CreateGesture, zoom: f64, mods: Modifiers) -> Option<String> {
        let el = self.element(&g.id)?.clone();
        if g.tool == ShapeTool::Freedraw {
            // Like Excalidraw's pointer up: the last point is added again (a dot becomes a
            // minimal stroke so it is not "infinitely small").
            let mut last = el.points.last().copied().unwrap_or([0.0, 0.0]);
            if el.points.len() == 1 && last == [0.0, 0.0] {
                last = [last[0] + 0.0001, last[1] + 0.0001];
            }
            let simulate = el.simulate_pressure;
            let pressure = el.pressures.last().copied();
            self.update(&g.id, |e| {
                let mut points = std::mem::take(&mut e.points);
                points.push(last);
                if !simulate {
                    e.pressures.push(pressure.unwrap_or(0.5));
                }
                let (w, h) = size_from_points(&points);
                e.points = points;
                e.width = w;
                e.height = h;
                e.last_committed_point = Some(last);
            });
        }
        let el = self.element(&g.id)?.clone();
        if el.is_invisibly_small() {
            self.remove_entirely(&g.id);
            self.commit();
            return None;
        }
        if g.tool == ShapeTool::Arrow {
            self.bind_new_arrow(&g.id, g.start_target.clone(), zoom, !mods.ctrl);
        }
        if g.tool == ShapeTool::Frame {
            let inside = self.elements_in_new_frame(&g.id);
            self.add_elements_to_frame(&inside, &g.id);
        }
        self.selection = vec![g.id.clone()];
        self.commit();
        Some(g.id)
    }
}
