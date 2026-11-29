//! Selection outline and transform handle geometry, so the app draws exactly what it hit-tests.
//!
//! Ported from `transformHandles.ts` (`getTransformHandles`, `getTransformHandlesFromCoords`,
//! `shouldShowBoundingBox`, the `OMIT_SIDES_*` tables) and `renderInteractiveScene.ts`
//! (selection border padding, the dashed outlines of selected groups and of the group being
//! edited, the dashed multi-selection box).
//!
//! On desktop Excalidraw draws only the four corner handles and the rotation handle; the sides
//! are resized by dragging the selection border (see [`Document::handle_at`], which returns
//! `N`/`E`/`S`/`W` there). Handles are 8 screen pixels (`8 / zoom` scene units).

use crate::{Document, Element, OrientedRect, Point, bounds::is_linear, math::rotate};

/// Excalidraw's handle names. `N` is the middle of the top edge, `NE` the top-right corner, etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandleKind {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
    Rotation,
}

/// One handle: a `width` x `height` square (scene units, already divided by zoom) whose top-left
/// is `(x, y)`, positioned at the rotated spot. Draw it rotated by [`TransformHandles::angle`]
/// about its own centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handle {
    pub kind: HandleKind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TransformHandles {
    /// Rotation of the selection the handles belong to.
    pub angle: f64,
    pub handles: Vec<Handle>,
}

/// A point of the selected line or arrow, to draw as a circle.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearHandle {
    pub index: usize,
    /// Scene position.
    pub point: Point,
    /// Reserved for midpoint handles (always `false` for now: points are only added in
    /// Excalidraw's separate line-editing mode, which is not implemented).
    pub is_midpoint: bool,
}

/// Everything the app draws for the current selection.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SelectionOverlay {
    /// One solid 1px outline per selected element that is not selected through a group, padded
    /// by `4 / zoom`.
    pub outlines: Vec<OrientedRect>,
    /// One outline per selected group and for the group being edited: their common bounds padded
    /// by `4 / zoom`, never rotated. Excalidraw strokes them 1px black, dashed 8 on, 4 off
    /// (screen pixels).
    pub group_outlines: Vec<OrientedRect>,
    /// The dashed box around a multi-selection (padded by `4 / zoom`, never rotated).
    pub group_box: Option<OrientedRect>,
    pub handles: TransformHandles,
    /// Point handles of a lone selected line or arrow.
    pub linear_handles: Vec<LinearHandle>,
}

/// Which handles to leave out (`omitSides`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Omit {
    pub n: bool,
    pub e: bool,
    pub s: bool,
    pub w: bool,
    pub nw: bool,
    pub ne: bool,
    pub sw: bool,
    pub se: bool,
    pub rotation: bool,
}

/// `DEFAULT_OMIT_SIDES` / `OMIT_SIDES_FOR_MULTIPLE_ELEMENTS` / `OMIT_SIDES_FOR_LINE_BACKSLASH`.
pub(crate) const OMIT_DEFAULT: Omit =
    Omit { n: true, e: true, s: true, w: true, nw: false, ne: false, sw: false, se: false, rotation: false };
/// `OMIT_SIDES_FOR_LINE_SLASH`.
const OMIT_LINE_SLASH: Omit = Omit { nw: true, se: true, ..OMIT_DEFAULT };

/// `transformHandleSizes.mouse`.
const HANDLE_SIZE: f64 = 8.0;
const ROTATION_RESIZE_HANDLE_GAP: f64 = 16.0;
/// `DEFAULT_TRANSFORM_HANDLE_SPACING`.
pub(crate) const HANDLE_SPACING: f64 = 2.0;

/// `shouldShowBoundingBox` (without an editing line).
pub(crate) fn show_bounding_box(elements: &[&Element]) -> bool {
    if elements.len() > 1 {
        return true;
    }
    let Some(el) = elements.first() else { return false };
    if el.kind == "arrow" && el.elbowed {
        return false;
    }
    if !is_linear(el) {
        return true;
    }
    el.points.len() > 2
}

/// `getTransformHandlesFromCoords`: handles around `[x1, y1, x2, y2, cx, cy]` rotated by `angle`.
/// The order is the one `Object.keys` gives in Excalidraw (corners, rotation, then sides), which
/// is the hit-test priority.
pub(crate) fn handles_from_coords(
    coords: [f64; 6],
    angle: f64,
    zoom: f64,
    omit: Omit,
    margin: f64,
    spacing: f64,
) -> TransformHandles {
    let [x1, y1, x2, y2, cx, cy] = coords;
    let size = HANDLE_SIZE / zoom;
    let (hw, hh) = (size, size);
    let (width, height) = (x2 - x1, y2 - y1);
    let dashed = margin / zoom;
    let centering = (HANDLE_SIZE - spacing * 2.0) / (2.0 * zoom);
    let center = Point::new(cx, cy);
    let make = |kind: HandleKind, x: f64, y: f64| {
        let c = rotate(Point::new(x + hw / 2.0, y + hh / 2.0), center, angle);
        Handle { kind, x: c.x - hw / 2.0, y: c.y - hh / 2.0, width: hw, height: hh }
    };
    let mut handles = Vec::new();
    if !omit.nw {
        handles.push(make(HandleKind::NW, x1 - dashed - size + centering, y1 - dashed - size + centering));
    }
    if !omit.ne {
        handles.push(make(HandleKind::NE, x2 + dashed - centering, y1 - dashed - size + centering));
    }
    if !omit.sw {
        handles.push(make(HandleKind::SW, x1 - dashed - size + centering, y2 + dashed - centering));
    }
    if !omit.se {
        handles.push(make(HandleKind::SE, x2 + dashed - centering, y2 + dashed - centering));
    }
    if !omit.rotation {
        handles.push(make(
            HandleKind::Rotation,
            x1 + width / 2.0 - hw / 2.0,
            y1 - dashed - size + centering - ROTATION_RESIZE_HANDLE_GAP / zoom,
        ));
    }
    // Side handles only above a certain size.
    let minimum = 5.0 * HANDLE_SIZE / zoom;
    if width.abs() > minimum {
        if !omit.n {
            handles.push(make(HandleKind::N, x1 + width / 2.0 - hw / 2.0, y1 - dashed - size + centering));
        }
        if !omit.s {
            handles.push(make(HandleKind::S, x1 + width / 2.0 - hw / 2.0, y2 + dashed - centering));
        }
    }
    if height.abs() > minimum {
        if !omit.w {
            handles.push(make(HandleKind::W, x1 - dashed - size + centering, y1 + height / 2.0 - hh / 2.0));
        }
        if !omit.e {
            handles.push(make(HandleKind::E, x2 + dashed - centering, y1 + height / 2.0 - hh / 2.0));
        }
    }
    TransformHandles { angle, handles }
}

/// `getTransformHandles` for one element.
pub(crate) fn get_transform_handles(doc: &Document, el: &Element, zoom: f64, mut omit: Omit) -> TransformHandles {
    // Locked elements and elbow arrows have no handles.
    if el.locked || (el.kind == "arrow" && el.elbowed) {
        return TransformHandles::default();
    }
    if el.kind == "freedraw" || is_linear(el) {
        if el.points.len() == 2 {
            let p1 = el.points[1];
            omit = if p1[0] == 0.0 || p1[1] == 0.0 {
                OMIT_DEFAULT
            } else if (p1[0] > 0.0 && p1[1] < 0.0) || (p1[0] < 0.0 && p1[1] > 0.0) {
                OMIT_LINE_SLASH
            } else {
                OMIT_DEFAULT
            };
        }
    } else if matches!(el.kind.as_str(), "frame" | "magicframe") {
        omit.rotation = true;
    }
    let margin = if is_linear(el) {
        HANDLE_SPACING + 8.0
    } else if el.kind == "image" {
        0.0
    } else {
        HANDLE_SPACING
    };
    let spacing = if el.kind == "image" { 0.0 } else { HANDLE_SPACING };
    handles_from_coords(doc.abs_coords(el), el.angle, zoom, omit, margin, spacing)
}

impl Document {
    /// Geometry for drawing the current selection at the given zoom.
    pub fn selection_overlay(&self, zoom: f64) -> SelectionOverlay {
        let selected = self.selected_elements();
        let mut overlay = SelectionOverlay::default();
        if selected.is_empty() {
            return overlay;
        }
        let groups = self.selected_group_ids();
        let editing = self.editing_group();
        // `isSelectedViaGroup`
        let via_group = |el: &Element| el.group_ids.iter().any(|g| Some(g.as_str()) != editing && groups.contains(g));
        for el in selected.iter().filter(|e| !via_group(e)) {
            overlay.outlines.extend(self.element_outline(&el.id, zoom));
        }
        let pad = HANDLE_SPACING * 2.0 / zoom;
        for group in groups.iter().map(String::as_str).chain(editing) {
            let members = self.elements_in_group(group);
            if let Some([x1, y1, x2, y2]) = crate::bounds::common_bounds_array(self, &members) {
                overlay.group_outlines.push(OrientedRect {
                    x: x1 - pad,
                    y: y1 - pad,
                    width: x2 - x1 + pad * 2.0,
                    height: y2 - y1 + pad * 2.0,
                    angle: 0.0,
                });
            }
        }
        if let [el] = selected.as_slice() {
            if show_bounding_box(&selected) {
                overlay.handles = get_transform_handles(self, el, zoom, OMIT_DEFAULT);
            }
            if is_linear(el) && !el.locked {
                overlay.linear_handles = self
                    .linear_points_global(el)
                    .into_iter()
                    .enumerate()
                    .map(|(index, point)| LinearHandle { index, point, is_midpoint: false })
                    .collect();
            }
        } else if let Some([x1, y1, x2, y2]) = crate::bounds::common_bounds_array(self, &selected) {
            let pad = HANDLE_SPACING * 2.0 / zoom;
            overlay.group_box = Some(OrientedRect {
                x: x1 - pad,
                y: y1 - pad,
                width: x2 - x1 + pad * 2.0,
                height: y2 - y1 + pad * 2.0,
                angle: 0.0,
            });
            // `renderSelectionElement`'s multi-selection handles: frames cannot be rotated
            // (`isFrameSelected`).
            let omit = if selected.iter().any(|e| crate::frame::is_frame(e)) {
                Omit { rotation: true, ..OMIT_DEFAULT }
            } else {
                OMIT_DEFAULT
            };
            overlay.handles =
                handles_from_coords([x1, y1, x2, y2, (x1 + x2) / 2.0, (y1 + y2) / 2.0], 0.0, zoom, omit, 4.0, 2.0);
        }
        overlay
    }

    /// The outline Excalidraw draws around an element (`renderSelectionBorder`): its absolute box
    /// padded by `4 / zoom`, rotated with the element. Also what a hover outline would use.
    pub fn element_outline(&self, id: &str, zoom: f64) -> Option<OrientedRect> {
        let el = self.element(id).filter(|e| !e.is_deleted)?;
        let [x1, y1, x2, y2, _, _] = self.abs_coords(el);
        let pad = if el.kind == "image" { 0.0 } else { HANDLE_SPACING * 2.0 / zoom };
        Some(OrientedRect {
            x: x1 - pad,
            y: y1 - pad,
            width: x2 - x1 + pad * 2.0,
            height: y2 - y1 + pad * 2.0,
            angle: el.angle,
        })
    }
}
