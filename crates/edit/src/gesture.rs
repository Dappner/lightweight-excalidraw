//! Drag gestures on existing elements: move, resize, rotate, drag a line point.
//!
//! Each gesture is a `begin_*` call that captures the original state of the elements into a small
//! value, update calls that take the **current pointer position in scene space** (the document
//! computes everything relative to the originals, so updates are idempotent), and a `finish_*`
//! call that fixes up bindings and calls [`Document::commit`] (one undo entry).
//!
//! Ported from `dragElements.ts` (`dragSelectedElements`), `resizeElements.ts`
//! (`transformElements`, `resizeSingleElement`, `resizeMultipleElements`, `rotateSingleElement`,
//! `rotateMultipleElements`), `linearElementEditor.ts` (`handlePointDragging`) and `binding.ts`
//! (`updateBoundElements`, `bindOrUnbindLinearElement`). The math lives in [`crate::transform`].

use std::collections::HashMap;

use crate::{Document, Element, HandleKind, Modifiers, Point};

/// Moving the selection.
#[derive(Debug, Clone)]
pub struct MoveGesture {
    pub(crate) start: Point,
    /// The selected elements.
    pub(crate) ids: Vec<String>,
    /// Everything that moves: the selection, children of selected frames, text bound to moved
    /// containers.
    pub(crate) moving: Vec<String>,
    pub(crate) originals: HashMap<String, Element>,
    pub(crate) zoom: f64,
    /// Top-left of the common bounds of the moving elements before the move (without bound
    /// text), which grid mode snaps (`calculateOffset` in `dragElements.ts`).
    pub(crate) bounds_origin: Option<Point>,
}

/// Resizing the selection by one of its eight handles.
#[derive(Debug, Clone)]
pub struct ResizeGesture {
    pub(crate) handle: HandleKind,
    /// Where inside the handle the pointer grabbed it (`getResizeOffsetXY`).
    pub(crate) offset: Point,
    pub(crate) ids: Vec<String>,
    pub(crate) originals: HashMap<String, Element>,
    /// `getElementBounds` of each original.
    pub(crate) original_bounds: HashMap<String, [f64; 4]>,
}

/// Rotating the selection about its centre.
#[derive(Debug, Clone)]
pub struct RotateGesture {
    pub(crate) center: Point,
    pub(crate) ids: Vec<String>,
    pub(crate) originals: HashMap<String, Element>,
}

/// Dragging one point of a line or arrow.
#[derive(Debug, Clone)]
pub struct PointDragGesture {
    pub(crate) element: String,
    pub(crate) index: usize,
    /// Pointer minus the point it grabbed (`pointerOffset`).
    pub(crate) offset: Point,
}

impl Document {
    /// Start moving the current selection (nothing happens if the selection is empty). Children
    /// of selected frames move with them; arrows bound to moved shapes follow. `zoom` is only used
    /// for the binding decisions when the move ends.
    pub fn begin_move(&self, pointer: Point, zoom: f64) -> Option<MoveGesture> {
        crate::transform::begin_move(self, pointer, zoom)
    }

    /// Move to the current pointer position. Shift locks the movement to one axis. In grid mode
    /// the selection's top-left corner snaps to the grid (not with Cmd/Ctrl).
    pub fn move_selection(&mut self, g: &MoveGesture, pointer: Point, mods: Modifiers) {
        crate::transform::move_selection(self, g, pointer, mods);
    }

    /// Re-bind or unbind selected arrows depending on where they ended up, then commit the move
    /// as one undo entry. Returns whether anything actually moved.
    pub fn finish_move(&mut self, g: MoveGesture) -> bool {
        crate::transform::finish_move(self, g, None)
    }

    /// [`Document::finish_move`] for a drag released with the pointer at `pointer`: elements
    /// dropped on a frame join it and elements dragged off their frame leave it (the frame under
    /// the pointer decides, as [`Document::frame_to_highlight`] shows while dragging).
    pub fn finish_move_at(&mut self, g: MoveGesture, pointer: Point) -> bool {
        crate::transform::finish_move(self, g, Some(pointer))
    }

    /// Start resizing the selection by `handle` (not [`HandleKind::Rotation`]).
    pub fn begin_resize(&self, handle: HandleKind, pointer: Point) -> Option<ResizeGesture> {
        crate::transform::begin_resize(self, handle, pointer)
    }

    /// Resize to the current pointer position. Shift keeps the aspect ratio, Alt resizes from
    /// the centre. Bound text is re-wrapped, bound arrows follow. In grid mode the dragged
    /// handle snaps to the grid (not with Cmd/Ctrl).
    pub fn resize(&mut self, g: &ResizeGesture, pointer: Point, mods: Modifiers) {
        crate::transform::resize(self, g, pointer, mods);
    }

    pub fn finish_resize(&mut self, g: ResizeGesture, zoom: f64) -> bool {
        crate::transform::finish_resize(self, g, zoom)
    }

    /// Start rotating the selection about its common centre.
    pub fn begin_rotate(&self, pointer: Point) -> Option<RotateGesture> {
        crate::transform::begin_rotate(self, pointer)
    }

    /// Rotate to the current pointer position. Shift snaps to 15 degree steps. In grid mode the
    /// pointer snaps to the grid first, as Excalidraw passes the snapped pointer to
    /// `transformElements` (not with Cmd/Ctrl).
    pub fn rotate(&mut self, g: &RotateGesture, pointer: Point, mods: Modifiers) {
        crate::transform::rotate(self, g, pointer, mods);
    }

    pub fn finish_rotate(&mut self, g: RotateGesture, zoom: f64) -> bool {
        crate::transform::finish_rotate(self, g, zoom)
    }

    /// Start dragging point `index` of a line or arrow (see [`Document::linear_point_at`]).
    pub fn begin_point_drag(&self, element: &str, index: usize, pointer: Point) -> Option<PointDragGesture> {
        crate::transform::begin_point_drag(self, element, index, pointer)
    }

    /// Move the point to the pointer (Shift snaps the segment to 15 degree steps; grid mode
    /// snaps the point to the grid). Returns the element an end point would bind to if released
    /// now, for the highlight; Ctrl/Cmd disables binding and grid snapping.
    pub fn drag_point(&mut self, g: &PointDragGesture, pointer: Point, zoom: f64, mods: Modifiers) -> Option<String> {
        crate::transform::drag_point(self, g, pointer, zoom, mods)
    }

    /// Bind or unbind the end point of an arrow depending on where it was dropped, then commit.
    pub fn finish_point_drag(&mut self, g: PointDragGesture, zoom: f64, mods: Modifiers) -> bool {
        crate::transform::finish_point_drag(self, g, zoom, mods)
    }
}
