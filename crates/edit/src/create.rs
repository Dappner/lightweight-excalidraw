//! Creating shapes by dragging with a tool.
//!
//! New elements get Excalidraw's defaults (`newElement`, `newLinearElement`,
//! `newFreeDrawElement` in `newElement.ts`; stroke `#1e1e1e`, transparent background, roughness 1,
//! default roundness for rectangles and diamonds, random `seed`, `randomId` ids, fractional
//! `index`). Text is created through [`crate::text_edit`].

use crate::{Document, Modifiers, Point};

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
}

/// A shape being drawn.
#[derive(Debug, Clone)]
pub struct CreateGesture {
    pub(crate) tool: ShapeTool,
    pub(crate) id: String,
    pub(crate) start: Point,
}

impl CreateGesture {
    /// Id of the element being created.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Document {
    /// Pointer down with a shape tool: insert the new element at `pointer` with zero size and
    /// make it the (only) selection. `zoom` is only used to bind an arrow that starts on a shape.
    pub fn begin_create(&mut self, tool: ShapeTool, pointer: Point, zoom: f64, mods: Modifiers) -> CreateGesture {
        todo!("implemented in the next commits")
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
        todo!("implemented in the next commits")
    }

    /// Pointer up: keep the element (binding an arrow end that was dropped on a shape) and
    /// commit one undo entry, or drop an invisibly small element (a plain click) without a
    /// trace. Returns the id of the kept element, which stays selected.
    pub fn finish_create(&mut self, g: CreateGesture, zoom: f64, mods: Modifiers) -> Option<String> {
        todo!("implemented in the next commits")
    }
}
