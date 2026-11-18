//! Undo and redo: one entry per finished gesture.
//!
//! The idea of Excalidraw's `history.ts` / `store.ts`, simplified to snapshots of the elements
//! that changed. Elements are never removed, only marked `isDeleted`, so undoing a creation marks
//! the element deleted and undoing a delete restores it. Selection is stored with each entry and
//! restored with it.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::Document;

/// An element as it was at some point: its raw JSON and the typed view.
#[derive(Debug, Clone)]
pub(crate) struct ElementState {
    pub raw: Map<String, Value>,
    pub typed: crate::Element,
}

#[derive(Debug)]
struct Change {
    id: String,
    /// `None`: the element did not exist before the gesture.
    before: Option<ElementState>,
    after: ElementState,
}

#[derive(Debug)]
struct Entry {
    changes: Vec<Change>,
    selection_before: Vec<String>,
    selection_after: Vec<String>,
}

/// Undo and redo stacks plus the pre-images collected since the last commit.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// Pre-image of every element touched since the last commit, in the order first touched.
    pending: Vec<(String, Option<ElementState>)>,
    pending_ids: HashSet<String>,
    pending_selection: Option<Vec<String>>,
}

impl History {
    /// Remember what `id` looked like before the first change of the current gesture.
    pub(crate) fn record_before(&mut self, id: &str, state: Option<ElementState>, selection: &[String]) {
        if self.pending_ids.insert(id.to_string()) {
            self.pending.push((id.to_string(), state));
        }
        self.pending_selection.get_or_insert_with(|| selection.to_vec());
    }
}

/// The fields that change on every edit and say nothing about content.
const VOLATILE: [&str; 3] = ["version", "versionNonce", "updated"];

fn same_content(a: &Map<String, Value>, b: &Map<String, Value>) -> bool {
    let strip = |m: &Map<String, Value>| -> Map<String, Value> {
        m.iter().filter(|(k, _)| !VOLATILE.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    strip(a) == strip(b)
}

impl Document {
    /// Close the current gesture: push one undo entry for everything changed since the last
    /// commit (nothing if nothing changed) and clear the redo stack. Returns whether an entry
    /// was pushed. `finish_*` and the one-shot edits call this themselves.
    /// Whether anything changed since the last commit.
    pub(crate) fn has_pending(&self) -> bool {
        !self.history.pending.is_empty()
    }

    pub fn commit(&mut self) -> bool {
        let pending = std::mem::take(&mut self.history.pending);
        self.history.pending_ids.clear();
        let selection_before = self.history.pending_selection.take().unwrap_or_default();
        let mut changes = Vec::new();
        for (id, before) in pending {
            let Some(&idx) = self.index.get(&id) else { continue };
            let after =
                crate::history::ElementState { raw: self.raw[idx].clone(), typed: self.scene.elements[idx].clone() };
            if before.as_ref().is_some_and(|b| same_content(&b.raw, &after.raw)) {
                continue;
            }
            changes.push(Change { id, before, after });
        }
        if changes.is_empty() {
            return false;
        }
        self.history.redo.clear();
        self.history.undo.push(Entry { changes, selection_before, selection_after: self.selection.clone() });
        true
    }

    /// Roll everything changed since the last commit back (Escape while dragging).
    pub fn cancel_gesture(&mut self) {
        let pending = std::mem::take(&mut self.history.pending);
        self.history.pending_ids.clear();
        let selection = self.history.pending_selection.take();
        for (id, before) in pending.into_iter().rev() {
            match before {
                Some(state) => self.restore_state(&id, state),
                None => self.remove_entirely(&id),
            }
        }
        if let Some(selection) = selection {
            self.selection = selection;
            self.prune_selection();
        }
    }

    /// Whether there are uncommitted changes (a gesture in progress).
    pub fn has_pending_changes(&self) -> bool {
        !self.history.pending.is_empty()
    }

    /// Undo the last committed gesture and restore the selection it had. Returns `false` if
    /// there is nothing to undo. Uncommitted changes are committed first.
    pub fn undo(&mut self) -> bool {
        self.commit();
        let Some(entry) = self.history.undo.pop() else { return false };
        for change in entry.changes.iter().rev() {
            match &change.before {
                Some(state) => self.restore_state(&change.id, state.clone()),
                None => {
                    // Created in this gesture: undoing marks it deleted, like Excalidraw.
                    let mut state = change.after.clone();
                    state.typed.is_deleted = true;
                    state.raw.insert("isDeleted".into(), Value::Bool(true));
                    self.restore_state(&change.id, state);
                }
            }
        }
        self.selection = entry.selection_before.clone();
        self.prune_selection();
        self.history.redo.push(entry);
        true
    }

    /// Redo the last undone gesture. Returns `false` if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.history.redo.pop() else { return false };
        for change in &entry.changes {
            self.restore_state(&change.id, change.after.clone());
        }
        self.selection = entry.selection_after.clone();
        self.prune_selection();
        self.history.undo.push(entry);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty() || self.has_pending_changes()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }
}
