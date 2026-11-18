//! One-shot edits. Each commits one undo entry unless noted.
//!
//! Ported from `actions/actionDeleteSelected.tsx`, `actions/actionDuplicateSelection.tsx`,
//! `duplicate.ts` (`duplicateElements`) and the arrow-key handling in `App.tsx`.

use crate::{Document, Point};

impl Document {
    /// Delete the selection (Delete / Backspace): elements are marked `isDeleted`, bound text goes
    /// with its container, arrows bound to deleted shapes are unbound. Clears the selection.
    /// Returns whether anything was deleted.
    pub fn delete_selection(&mut self) -> bool {
        todo!("implemented in the next commits")
    }

    /// Delete the given elements (the eraser on release). Same rules as
    /// [`Document::delete_selection`].
    pub fn delete(&mut self, ids: &[String]) -> bool {
        todo!("implemented in the next commits")
    }

    /// Duplicate the selection (Cmd+D) offset by 10 scene units like Excalidraw, and select the
    /// copies. Bindings between duplicated elements are remapped. Returns the new ids.
    pub fn duplicate_selection(&mut self) -> Vec<String> {
        todo!("implemented in the next commits")
    }

    /// Duplicate `ids` offset by `offset` and select the copies **without committing**, for
    /// Alt-drag: duplicate with a zero offset, then `begin_move` and `finish_move` as usual.
    pub fn duplicate(&mut self, ids: &[String], offset: Point) -> Vec<String> {
        todo!("implemented in the next commits")
    }

    /// Move the selection by `(dx, dy)` scene units (arrow keys: 1, with Shift 5).
    pub fn nudge(&mut self, dx: f64, dy: f64) -> bool {
        todo!("implemented in the next commits")
    }
}
