//! Undo and redo: one entry per finished gesture.
//!
//! Port of the idea behind Excalidraw's `history.ts` / `store.ts`, simplified to snapshots of the
//! elements that changed. Elements are never removed, only marked `isDeleted`, so undoing a
//! creation marks the element deleted and undoing a delete restores it.

use crate::Document;

/// Undo and redo stacks plus the pre-images collected since the last commit.
#[derive(Debug, Default)]
pub struct History {}

impl Document {
    /// Close the current gesture: push one undo entry for everything changed since the last
    /// commit (nothing if nothing changed) and clear the redo stack. Returns whether an entry
    /// was pushed. `finish_*` and the one-shot edits call this themselves.
    pub fn commit(&mut self) -> bool {
        todo!("implemented in the next commits")
    }

    /// Roll everything changed since the last commit back (Escape while dragging).
    pub fn cancel_gesture(&mut self) {
        todo!("implemented in the next commits")
    }

    /// Whether there are uncommitted changes (a gesture in progress).
    pub fn has_pending_changes(&self) -> bool {
        todo!("implemented in the next commits")
    }

    /// Undo the last committed gesture and restore the selection it had. Returns `false` if
    /// there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        todo!("implemented in the next commits")
    }

    /// Redo the last undone gesture. Returns `false` if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        todo!("implemented in the next commits")
    }

    pub fn can_undo(&self) -> bool {
        todo!("implemented in the next commits")
    }

    pub fn can_redo(&self) -> bool {
        todo!("implemented in the next commits")
    }
}
