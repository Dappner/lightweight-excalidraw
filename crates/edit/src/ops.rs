//! One-shot edits. Each commits one undo entry unless noted.
//!
//! Ported from `actions/actionDeleteSelected.tsx`, `actions/actionDuplicateSelection.tsx`
//! (`duplicateElements`, offset 10 = `DEFAULT_GRID_SIZE / 2`), `binding.ts`
//! (`fixBindingsAfterDeletion`, `fixBindingsAfterDuplication`) and the arrow-key handling in
//! `App.tsx`.

use std::{collections::HashMap, sync::Arc};

use crate::{Binding, BoundElement, Document, Modifiers, Point, bounds::is_linear, random::random_integer};

/// `DEFAULT_GRID_SIZE / 2`: how far a duplicate is offset.
const DUPLICATE_OFFSET: f64 = 10.0;

impl Document {
    /// Delete the selection (Delete / Backspace): elements are marked `isDeleted`, bound text goes
    /// with its container, arrows bound to deleted shapes are unbound. Clears the selection.
    /// Returns whether anything was deleted.
    pub fn delete_selection(&mut self) -> bool {
        let ids: Vec<String> = self.selection.clone();
        self.delete(&ids)
    }

    /// Delete the given elements (the eraser on release). Same rules as
    /// [`Document::delete_selection`].
    pub fn delete(&mut self, ids: &[String]) -> bool {
        let mut doomed: Vec<String> = Vec::new();
        let add = |id: &str, doc: &Document, doomed: &mut Vec<String>| {
            if doc.element(id).is_some_and(|e| !e.is_deleted) && !doomed.iter().any(|d| d == id) {
                doomed.push(id.to_string());
            }
        };
        for id in ids {
            add(id, self, &mut doomed);
        }
        // Text bound to a deleted container and children of deleted frames go too.
        for id in doomed.clone() {
            if let Some(t) = self.bound_text(&id).map(|t| t.id.clone()) {
                add(&t, self, &mut doomed);
            }
            if self.element(&id).is_some_and(|e| matches!(e.kind.as_str(), "frame" | "magicframe")) {
                let children: Vec<String> = self
                    .elements()
                    .iter()
                    .filter(|e| e.frame_id.as_deref() == Some(id.as_str()))
                    .map(|e| e.id.clone())
                    .collect();
                for c in children {
                    add(&c, self, &mut doomed);
                    if let Some(t) = self.bound_text(&c).map(|t| t.id.clone()) {
                        add(&t, self, &mut doomed);
                    }
                }
            }
        }
        if doomed.is_empty() {
            return false;
        }
        for id in &doomed {
            self.update(id, |e| e.is_deleted = true);
        }
        self.fix_bindings_after_deletion(&doomed);
        self.selection.retain(|s| !doomed.contains(s));
        self.prune_selection();
        self.commit();
        true
    }

    /// `fixBindingsAfterDeletion`: unbind arrows from deleted shapes and drop deleted arrows from
    /// the shapes they were bound to.
    fn fix_bindings_after_deletion(&mut self, deleted: &[String]) {
        let mut affected: Vec<String> = Vec::new();
        for id in deleted {
            let Some(el) = self.element(id).cloned() else { continue };
            if crate::bind::is_bindable(&el) {
                for b in el.bound_elements.iter().flatten() {
                    if !deleted.contains(&b.id) && !affected.contains(&b.id) {
                        affected.push(b.id.clone());
                    }
                }
            } else if is_linear(&el) {
                for b in [&el.start_binding, &el.end_binding].into_iter().flatten() {
                    if !deleted.contains(&b.element_id) && !affected.contains(&b.element_id) {
                        affected.push(b.element_id.clone());
                    }
                }
            }
        }
        for id in affected {
            let Some(el) = self.element(&id).cloned() else { continue };
            if crate::bind::is_bindable(&el) {
                let deleted = deleted.to_vec();
                self.update(&id, |e| {
                    if let Some(b) = e.bound_elements.as_mut() {
                        b.retain(|b| !deleted.contains(&b.id));
                    }
                });
            } else if is_linear(&el) {
                let deleted = deleted.to_vec();
                self.update(&id, |e| {
                    if e.start_binding.as_ref().is_some_and(|b| deleted.contains(&b.element_id)) {
                        e.start_binding = None;
                    }
                    if e.end_binding.as_ref().is_some_and(|b| deleted.contains(&b.element_id)) {
                        e.end_binding = None;
                    }
                });
            }
        }
    }

    /// Duplicate the selection (Cmd+D) offset by 10 scene units like Excalidraw, and select the
    /// copies. Bindings between duplicated elements are remapped. Returns the new ids.
    pub fn duplicate_selection(&mut self) -> Vec<String> {
        let ids = self.selection.clone();
        let new_ids = self.duplicate(&ids, Point::new(DUPLICATE_OFFSET, DUPLICATE_OFFSET));
        self.commit();
        new_ids
    }

    /// Duplicate `ids` offset by `offset` and select the copies **without committing**, for
    /// Alt-drag: duplicate with a zero offset, then `begin_move` and `finish_move` as usual.
    pub fn duplicate(&mut self, ids: &[String], offset: Point) -> Vec<String> {
        // Elements to duplicate in z-order: the given ones, their bound text, children of frames.
        let mut want: Vec<String> = Vec::new();
        for id in ids {
            if self.element(id).is_some_and(|e| !e.is_deleted) && !want.contains(id) {
                want.push(id.clone());
            }
        }
        for id in want.clone() {
            if let Some(t) = self.bound_text(&id).map(|t| t.id.clone())
                && !want.contains(&t)
            {
                want.push(t);
            }
            if self.element(&id).is_some_and(|e| matches!(e.kind.as_str(), "frame" | "magicframe")) {
                let children: Vec<String> = self
                    .elements()
                    .iter()
                    .filter(|e| !e.is_deleted && e.frame_id.as_deref() == Some(id.as_str()))
                    .map(|e| e.id.clone())
                    .collect();
                for c in children {
                    if !want.contains(&c) {
                        want.push(c);
                    }
                }
            }
        }
        let ordered: Vec<String> =
            self.elements().iter().filter(|e| want.contains(&e.id)).map(|e| e.id.clone()).collect();
        let mut old_to_new: HashMap<String, String> = HashMap::new();
        for id in &ordered {
            old_to_new.insert(id.clone(), self.new_id());
        }
        // Insert each copy right after its original.
        let mut created: Vec<String> = Vec::new();
        for id in &ordered {
            let Some(&pos) = self.index.get(id) else { continue };
            let Some(mut raw) = self.raw_element(id).cloned() else { continue };
            let new_id = old_to_new[id].clone();
            let orig = self.element(id).cloned().unwrap();
            raw.insert("id".into(), new_id.clone().into());
            raw.insert("x".into(), crate::document::number(orig.x + offset.x));
            raw.insert("y".into(), crate::document::number(orig.y + offset.y));
            raw.insert("seed".into(), crate::document::number(random_integer()));
            raw.insert("index".into(), serde_json::Value::Null);
            raw.insert("updated".into(), crate::document::number(crate::random::now_ms()));
            // Bound text and arrow bindings are remapped below.
            if self.insert_at(pos + 1, raw).is_err() {
                continue;
            }
            created.push(new_id);
        }
        self.fix_bindings_after_duplication(&ordered, &old_to_new);
        // Select the copies (bound text stands behind its container).
        let sel: Vec<String> = ids
            .iter()
            .filter(|id| self.element(id).is_some_and(|e| e.container_id.is_none()))
            .filter_map(|id| old_to_new.get(id).cloned())
            .filter(|id| created.contains(id))
            .collect();
        self.selection = sel.clone();
        sel
    }

    /// `bindTextToShapeAfterDuplication` + `fixBindingsAfterDuplication`.
    fn fix_bindings_after_duplication(&mut self, old_ids: &[String], old_to_new: &HashMap<String, String>) {
        for old in old_ids {
            let Some(new_id) = old_to_new.get(old).cloned() else { continue };
            let Some(orig) = self.element(old).cloned() else { continue };
            let Some(new_el) = self.element(&new_id).cloned() else { continue };
            // Text bound to the container, and the container of duplicated text.
            let remap_bound: Option<Vec<BoundElement>> = orig.bound_elements.as_ref().map(|b| {
                b.iter()
                    .map(|b| BoundElement {
                        id: old_to_new.get(&b.id).cloned().unwrap_or_else(|| b.id.clone()),
                        kind: b.kind.clone(),
                    })
                    .collect()
            });
            let remap_binding = |b: &Option<Binding>| {
                b.as_ref().map(|b| Binding {
                    element_id: old_to_new.get(&b.element_id).cloned().unwrap_or_else(|| b.element_id.clone()),
                    ..b.clone()
                })
            };
            let container = orig.container_id.as_ref().and_then(|c| old_to_new.get(c).cloned());
            let (start, end) = (remap_binding(&orig.start_binding), remap_binding(&orig.end_binding));
            let is_text = new_el.kind == "text";
            self.update(&new_id, |e| {
                if remap_bound.is_some() {
                    e.bound_elements = remap_bound;
                }
                if is_text && orig.container_id.is_some() {
                    e.container_id = container.or(orig.container_id.clone());
                }
                if e.start_binding.is_some() {
                    e.start_binding = start;
                }
                if e.end_binding.is_some() {
                    e.end_binding = end;
                }
            });
        }
    }

    /// Show these elements faded, as Excalidraw's eraser does while the pointer drags over them
    /// (call with the ids from [`Document::elements_hit_by_segment`], then
    /// [`Document::delete`] on release, or an empty slice to cancel). Not saved, not an undo step.
    pub fn set_erase_preview(&mut self, ids: &[String]) {
        let scene = std::sync::Arc::make_mut(&mut self.scene);
        scene.invalidate();
        scene.faded = Arc::new(ids.iter().cloned().collect());
        self.display_epoch += 1;
    }

    /// Move the selection by `(dx, dy)` scene units (arrow keys: 1, with Shift 5).
    pub fn nudge(&mut self, dx: f64, dy: f64) -> bool {
        let Some(g) = self.begin_move(Point::new(0.0, 0.0), 1.0) else { return false };
        self.move_selection(&g, Point::new(dx, dy), Modifiers::default());
        self.finish_move(g)
    }
}
