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
//! (`updateBoundElements`, `bindOrUnbindLinearElement`).

use crate::{Document, HandleKind, Modifiers, Point};

/// Moving the selection.
#[derive(Debug, Clone)]
pub struct MoveGesture {
    pub(crate) start: Point,
    pub(crate) ids: Vec<String>,
}

/// Resizing the selection by one of its eight handles.
#[derive(Debug, Clone)]
pub struct ResizeGesture {
    pub(crate) handle: HandleKind,
    pub(crate) start: Point,
    pub(crate) ids: Vec<String>,
}

/// Rotating the selection about its centre.
#[derive(Debug, Clone)]
pub struct RotateGesture {
    pub(crate) start: Point,
    pub(crate) ids: Vec<String>,
}

/// Dragging one point of a line or arrow.
#[derive(Debug, Clone)]
pub struct PointDragGesture {
    pub(crate) element: String,
    pub(crate) index: usize,
    pub(crate) start: Point,
}

impl Document {
    /// Start moving the current selection (nothing happens if the selection is empty). Children
    /// of selected frames move with them; arrows bound to moved shapes follow.
    pub fn begin_move(&self, pointer: Point) -> Option<MoveGesture> {
        todo!("implemented in the next commits")
    }

    /// Move to the current pointer position. Shift locks the movement to one axis.
    pub fn move_selection(&mut self, g: &MoveGesture, pointer: Point, mods: Modifiers) {
        todo!("implemented in the next commits")
    }

    /// Commit the move as one undo entry. Returns whether anything actually moved.
    pub fn finish_move(&mut self, g: MoveGesture) -> bool {
        todo!("implemented in the next commits")
    }

    /// Start resizing the selection by `handle` (not [`HandleKind::Rotation`]).
    pub fn begin_resize(&self, handle: HandleKind, pointer: Point) -> Option<ResizeGesture> {
        todo!("implemented in the next commits")
    }

    /// Resize to the current pointer position. Shift keeps the aspect ratio, Alt resizes from
    /// the centre. Bound text is re-wrapped, bound arrows follow.
    pub fn resize(&mut self, g: &ResizeGesture, pointer: Point, mods: Modifiers) {
        todo!("implemented in the next commits")
    }

    pub fn finish_resize(&mut self, g: ResizeGesture) -> bool {
        todo!("implemented in the next commits")
    }

    /// Start rotating the selection about its common centre.
    pub fn begin_rotate(&self, pointer: Point) -> Option<RotateGesture> {
        todo!("implemented in the next commits")
    }

    /// Rotate to the current pointer position. Shift snaps to 15 degree steps.
    pub fn rotate(&mut self, g: &RotateGesture, pointer: Point, mods: Modifiers) {
        todo!("implemented in the next commits")
    }

    pub fn finish_rotate(&mut self, g: RotateGesture) -> bool {
        todo!("implemented in the next commits")
    }

    /// Start dragging point `index` of a line or arrow (see [`Document::linear_point_at`]).
    pub fn begin_point_drag(&self, element: &str, index: usize, pointer: Point) -> Option<PointDragGesture> {
        todo!("implemented in the next commits")
    }

    /// Move the point to the pointer (Shift snaps the segment to 15 degree steps). Returns the
    /// element an end point would bind to if released now, for the highlight; Ctrl/Cmd disables
    /// binding.
    pub fn drag_point(&mut self, g: &PointDragGesture, pointer: Point, zoom: f64, mods: Modifiers) -> Option<String> {
        todo!("implemented in the next commits")
    }

    /// Bind or unbind the end point of an arrow depending on where it was dropped, then commit.
    pub fn finish_point_drag(&mut self, g: PointDragGesture, zoom: f64, mods: Modifiers) -> bool {
        todo!("implemented in the next commits")
    }
}
