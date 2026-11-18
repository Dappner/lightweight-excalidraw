//! Hit testing with Excalidraw's rules.
//!
//! Ported from `collision.ts` (`hitElementItself`, `isHittingElementNotConsideringBoundingBox`),
//! `App.getElementAtPosition` / `getElementsAtPosition`, `resizeTest.ts` and `selection.ts`
//! (`getElementsWithinSelection`).
//!
//! `zoom` is the viewport zoom (screen pixels per scene unit); thresholds are expressed in
//! screen pixels (`10 / zoom` scene units for strokes), so pass the current zoom.

use crate::{Document, HandleKind, Point, Rect};

/// What is under the pointer, for choosing a cursor and for pointer-down.
#[derive(Debug, Clone, PartialEq)]
pub enum HoverTarget {
    Nothing,
    /// A selectable element (bound text resolves to its container).
    Element(String),
    /// Inside the bounding box of the current selection but not on an element: dragging moves it.
    SelectionBox,
    /// A transform handle of the current selection.
    Handle(HandleKind),
    /// An end point (or other point) of the selected line or arrow.
    LinearPoint {
        element: String,
        index: usize,
    },
}

impl Document {
    /// The element a click at `p` selects: the topmost hit, bound text resolves to its container
    /// (`getElementAtPosition`). With `prefer_selected`, an already selected element among
    /// several hits wins, so overlapping elements can still be dragged.
    pub fn element_at(&self, p: Point, zoom: f64, prefer_selected: bool) -> Option<String> {
        todo!("implemented in the next commits")
    }

    /// Whether `p` hits the element itself: filled shapes inside, transparent ones only near the
    /// stroke (`hitElementItself`).
    pub fn hits_element(&self, id: &str, p: Point, zoom: f64) -> bool {
        todo!("implemented in the next commits")
    }

    /// Ids of live elements fully contained in `rect` (`getElementsWithinSelection`), bound text
    /// excluded (the container stands for it).
    pub fn elements_in_box(&self, rect: Rect) -> Vec<String> {
        todo!("implemented in the next commits")
    }

    /// The transform handle of the current selection under `p`, if any (`resizeTest.ts`).
    pub fn handle_at(&self, p: Point, zoom: f64) -> Option<HandleKind> {
        todo!("implemented in the next commits")
    }

    /// A point handle of the single selected line or arrow under `p`: `(element id, point index)`.
    pub fn linear_point_at(&self, p: Point, zoom: f64) -> Option<(String, usize)> {
        todo!("implemented in the next commits")
    }

    /// Whether `p` is inside the common bounding box of the selection
    /// (`isHittingCommonBoundingBoxOfSelectedElements`).
    pub fn hits_selection_box(&self, p: Point, zoom: f64) -> bool {
        todo!("implemented in the next commits")
    }

    /// The pointer-down / hover decision in Excalidraw's priority order: handles, line points,
    /// elements, the selection box.
    pub fn hover_target(&self, p: Point, zoom: f64) -> HoverTarget {
        todo!("implemented in the next commits")
    }

    /// Ids of live elements the segment `a`-`b` touches, for the eraser.
    pub fn elements_hit_by_segment(&self, a: Point, b: Point, zoom: f64) -> Vec<String> {
        todo!("implemented in the next commits")
    }

    /// The element an arrow end point dropped at `p` would bind to (`getHoveredElementForBinding`),
    /// for the highlight while dragging.
    pub fn binding_target_at(&self, p: Point, zoom: f64) -> Option<String> {
        todo!("implemented in the next commits")
    }
}
