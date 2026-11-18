//! Selection outline and transform handle geometry, so the app draws exactly what it hit-tests.
//!
//! Ported from `transformHandles.ts` (`getTransformHandles`, `getTransformHandlesFromCoords`,
//! `OMIT_SIDES_FOR_*`) and `renderInteractiveScene.ts` (selection padding).

use crate::{Document, OrientedRect, Point};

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
/// is `(x, y)` before rotation; draw it rotated by [`TransformHandles::angle`] about its centre.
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
    /// A midpoint handle between two points (adds a point when dragged); end points and
    /// existing points are `false`.
    pub is_midpoint: bool,
}

/// Everything the app draws for the current selection.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SelectionOverlay {
    /// One outline per selected element (single selection: the element's box; multi selection:
    /// each element, drawn thin).
    pub outlines: Vec<OrientedRect>,
    /// The box around the whole selection that the handles sit on (`None` when nothing is
    /// selected or the selection is a lone line or arrow, which shows point handles instead).
    pub group_box: Option<OrientedRect>,
    pub handles: TransformHandles,
    /// Point handles of a lone selected line or arrow.
    pub linear_handles: Vec<LinearHandle>,
}

impl Document {
    /// Geometry for drawing the current selection at the given zoom.
    pub fn selection_overlay(&self, zoom: f64) -> SelectionOverlay {
        todo!("implemented in the next commits")
    }

    /// The thin outline Excalidraw draws around the element under the pointer.
    pub fn element_outline(&self, id: &str, zoom: f64) -> Option<OrientedRect> {
        todo!("implemented in the next commits")
    }
}
