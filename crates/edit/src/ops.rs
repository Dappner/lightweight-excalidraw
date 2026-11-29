//! One-shot edits. Each commits one undo entry unless noted.
//!
//! Ported from `actions/actionDeleteSelected.tsx` (`deleteSelectedElements`,
//! `handleGroupEditingState`), `actions/actionDuplicateSelection.tsx`
//! (`duplicateElements`, offset 10 = `DEFAULT_GRID_SIZE / 2`), `binding.ts`
//! (`fixBindingsAfterDeletion`, `fixBindingsAfterDuplication`), `actions/actionElementLock.ts`
//! (`actionToggleElementLock`, `actionUnlockAllElements`) and the arrow-key handling in `App.tsx`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    Binding, BoundElement, Document, Point,
    bounds::is_linear,
    frame::is_frame,
    random::{random_id, random_integer},
};

/// Which element a batch of copies goes after: the last one it matches.
type Anchor = dyn Fn(&crate::Element) -> bool;

/// `DEFAULT_GRID_SIZE / 2`: how far a duplicate is offset.
const DUPLICATE_OFFSET: f64 = 10.0;

impl Document {
    /// Delete the selection (Delete / Backspace, `actionDeleteSelected`): elements are marked
    /// `isDeleted`, bound text goes with its container, arrows bound to deleted shapes are
    /// unbound. A deleted frame lets go of its children, which stay and become the selection.
    /// Inside a group being edited, a remaining member is selected (and editing moves up to the
    /// enclosing group when only one member is left); otherwise the selection is cleared.
    /// Returns whether anything was deleted.
    pub fn delete_selection(&mut self) -> bool {
        let selected: HashSet<String> = self.selection.iter().filter(|id| self.selectable(id)).cloned().collect();
        if selected.is_empty() {
            return false;
        }
        let frames: HashSet<String> =
            selected.iter().filter(|id| self.element(id).is_some_and(is_frame)).cloned().collect();
        // What ends up selected: the children of the deleted frames (bound text by its container).
        let mut next_selection: Vec<String> = Vec::new();
        let select = |id: &str, next: &mut Vec<String>| {
            if !next.iter().any(|s| s == id) {
                next.push(id.to_string());
            }
        };
        for frame in &frames {
            for child in self.frame_children(frame) {
                let Some(el) = self.element(&child) else { continue };
                match el.container_id.clone().filter(|c| self.selectable(c)) {
                    Some(container) if el.kind == "text" => select(&container, &mut next_selection),
                    _ => select(&child, &mut next_selection),
                }
            }
        }
        let mut select_editing_group = true;
        let mut doomed: Vec<String> = Vec::new();
        let mut released: Vec<String> = Vec::new();
        for el in self.elements().iter().filter(|e| !e.is_deleted) {
            let in_deleted_frame = el.frame_id.as_ref().is_some_and(|f| frames.contains(f));
            if selected.contains(&el.id) {
                if in_deleted_frame {
                    // Selected with its frame: kept, and selected.
                    select_editing_group = false;
                    select(&el.id, &mut next_selection);
                    continue;
                }
                doomed.push(el.id.clone());
            } else if in_deleted_frame {
                select_editing_group = false;
                if el.container_id.is_none() {
                    select(&el.id, &mut next_selection);
                }
                released.push(el.id.clone());
            } else if el.kind == "text" && el.container_id.as_ref().is_some_and(|c| selected.contains(c)) {
                doomed.push(el.id.clone());
            }
        }
        for id in &doomed {
            self.update(id, |e| e.is_deleted = true);
        }
        for id in &released {
            self.update(id, |e| e.frame_id = None);
        }
        self.fix_bindings_after_deletion(&doomed);
        // Select the next member of the group being edited, or of the group around it.
        let mut editing = self.editing_group.clone();
        if select_editing_group && let Some(group) = editing.clone() {
            let members: Vec<String> = self.elements_in_group(&group).iter().map(|e| e.id.clone()).collect();
            if let Some(first) = members.first() {
                select(first, &mut next_selection);
            }
            if members.len() <= 1 {
                editing = None;
                if let Some(last) = members.first().and_then(|id| self.element(id)).cloned()
                    && let Some(i) = last.group_ids.iter().position(|g| *g == group)
                    && let Some(outer) = last.group_ids.get(i + 1)
                {
                    let outer_members: Vec<String> =
                        self.elements_in_group(outer).iter().map(|e| e.id.clone()).collect();
                    if outer_members.len() > 1 {
                        editing = Some(outer.clone());
                        for m in &outer_members {
                            select(m, &mut next_selection);
                        }
                    }
                }
            }
        }
        // `handleGroupEditingState`: still editing a group: its first member is selected.
        if let Some(group) = editing.as_deref()
            && let Some(first) = self.elements_in_group(group).first().map(|e| e.id.clone())
        {
            next_selection = vec![first];
        }
        self.editing_group = editing;
        self.selection = next_selection
            .into_iter()
            .filter(|id| self.element(id).is_some_and(|e| e.container_id.is_none()))
            .collect();
        self.prune_selection();
        self.commit();
        !doomed.is_empty() || !released.is_empty()
    }

    /// Delete the given elements and, like the eraser (`eraseElements`), the children of deleted
    /// frames and the text bound to deleted containers. Clears them from the selection.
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
    ///
    /// `duplicateElements`: bound text and the children of frames come along; the copies of a
    /// selected group get fresh group ids (below the group being edited) and are inserted
    /// together above the group's topmost member, a frame's copies above the frame's, anything
    /// else right above its original. The copies are selected with their groups.
    pub fn duplicate(&mut self, ids: &[String], offset: Point) -> Vec<String> {
        // `getSelectedElements({ includeBoundTextElement: true, includeElementsInFrames: true })`
        let mut want: HashSet<String> = HashSet::new();
        for id in ids {
            if self.element(id).is_some_and(|e| !e.is_deleted) {
                want.insert(id.clone());
            }
        }
        for id in want.clone() {
            if let Some(t) = self.bound_text(&id).map(|t| t.id.clone()) {
                want.insert(t);
            }
            if self.element(&id).is_some_and(is_frame) {
                for c in self.elements().iter().filter(|e| !e.is_deleted && e.frame_id.as_deref() == Some(id.as_str()))
                {
                    want.insert(c.id.clone());
                }
            }
        }
        let frames: HashSet<String> =
            want.iter().filter(|id| self.element(id).is_some_and(is_frame)).cloned().collect();
        let editing = self.editing_group.clone();
        let order: Vec<String> = self.element_ids();
        let mut groups: HashMap<String, String> = HashMap::new();
        let mut processed: HashSet<String> = HashSet::new();
        let mut old_to_new: HashMap<String, String> = HashMap::new();
        let mut originals: Vec<String> = Vec::new();
        let mut created: Vec<String> = Vec::new();
        let live = |doc: &Document, id: &str| doc.element(id).is_some_and(|e| !e.is_deleted);
        for id in &order {
            if processed.contains(id) || !want.contains(id) {
                continue;
            }
            let Some(el) = self.element(id).cloned() else { continue };
            // Which elements are copied together, and after which element (the last one that
            // `after` matches, copies included) they go.
            let (batch, after): (Vec<String>, Box<Anchor>) = if let Some(group) = self.selected_group_of(id) {
                let mut batch = Vec::new();
                for m in self.elements_in_group(&group) {
                    if is_frame(m) {
                        batch.extend(self.frame_children(&m.id));
                    }
                    batch.push(m.id.clone());
                }
                let g = group.clone();
                (batch, Box::new(move |e| e.group_ids.contains(&g)))
            } else if el.frame_id.as_deref().is_some_and(|f| frames.contains(f)) {
                continue;
            } else if is_frame(&el) {
                let mut batch = self.frame_children(id);
                batch.push(id.clone());
                let f = id.clone();
                (batch, Box::new(move |e| e.frame_id.as_deref() == Some(f.as_str()) || e.id == f))
            } else if let Some(text) = self.bound_text(id).map(|t| t.id.clone()) {
                let c = id.clone();
                (vec![id.clone(), text], Box::new(move |e| e.id == c || e.container_id.as_deref() == Some(c.as_str())))
            } else if let Some(container) = el.container_id.clone().filter(|c| live(self, c)) {
                let (t, c) = (id.clone(), container.clone());
                (vec![container, id.clone()], Box::new(move |e| e.id == t || e.id == c))
            } else {
                let t = id.clone();
                (vec![id.clone()], Box::new(move |e| e.id == t))
            };
            let Some(mut at) = self.elements().iter().rposition(&after) else { continue };
            for old in batch {
                if !processed.insert(old.clone()) {
                    continue;
                }
                let Some(orig) = self.element(&old).cloned() else { continue };
                let Some(mut raw) = self.raw_element(&old).cloned() else { continue };
                let new_id = self.new_id();
                processed.insert(new_id.clone());
                raw.insert("id".into(), new_id.clone().into());
                raw.insert("x".into(), crate::document::number(orig.x + offset.x));
                raw.insert("y".into(), crate::document::number(orig.y + offset.y));
                raw.insert("seed".into(), crate::document::number(random_integer()));
                raw.insert("index".into(), serde_json::Value::Null);
                raw.insert("updated".into(), crate::document::number(crate::random::now_ms()));
                // `getNewGroupIdsForDuplication`: the groups below the one being edited are new.
                if !orig.group_ids.is_empty() {
                    let end = editing.as_deref().and_then(|g| orig.group_ids.iter().position(|x| x == g));
                    let end = end.unwrap_or(orig.group_ids.len());
                    let ids: Vec<String> = orig
                        .group_ids
                        .iter()
                        .enumerate()
                        .map(|(i, g)| {
                            if i < end { groups.entry(g.clone()).or_insert_with(random_id).clone() } else { g.clone() }
                        })
                        .collect();
                    raw.insert("groupIds".into(), serde_json::json!(ids));
                }
                // Bound text, arrow bindings and frames are remapped below.
                if self.insert_at(at + 1, raw).is_err() {
                    continue;
                }
                at += 1;
                old_to_new.insert(old.clone(), new_id.clone());
                originals.push(old);
                created.push(new_id);
            }
        }
        self.fix_bindings_after_duplication(&originals, &old_to_new);
        // `bindElementsToFramesAfterDuplication`
        for old in &originals {
            let Some(frame) = self.element(old).and_then(|e| e.frame_id.clone()) else { continue };
            let next = old_to_new.get(&frame).cloned().unwrap_or(frame);
            self.update(&old_to_new[old], |e| e.frame_id = Some(next));
        }
        // `excludeElementsInFramesFromSelection`, bound text stands behind its container.
        let new_frames: HashSet<&String> = created.iter().filter(|id| self.element(id).is_some_and(is_frame)).collect();
        let selection: Vec<String> = created
            .iter()
            .filter(|id| {
                self.element(id).is_some_and(|e| {
                    e.container_id.is_none() && e.frame_id.as_ref().is_none_or(|f| !new_frames.contains(f))
                })
            })
            .cloned()
            .collect();
        self.selection = selection;
        self.select_groups_for_selected_elements();
        self.selection.clone()
    }

    /// The live children of a frame, in z-order (`getFrameChildren`).
    pub(crate) fn frame_children(&self, frame_id: &str) -> Vec<String> {
        self.elements()
            .iter()
            .filter(|e| !e.is_deleted && e.frame_id.as_deref() == Some(frame_id))
            .map(|e| e.id.clone())
            .collect()
    }

    /// `bindTextToShapeAfterDuplication` + `fixBindingsAfterDuplication`.
    fn fix_bindings_after_duplication(&mut self, old_ids: &[String], old_to_new: &HashMap<String, String>) {
        for old in old_ids {
            let Some(new_id) = old_to_new.get(old).cloned() else { continue };
            let Some(orig) = self.element(old).cloned() else { continue };
            let Some(new_el) = self.element(&new_id).cloned() else { continue };
            // Text bound to the container, and the container of duplicated text.
            // Only what was duplicated along stays bound to the copy (`duplicateElement` starts
            // the copy with no bound elements).
            let remap_bound: Option<Vec<BoundElement>> = orig.bound_elements.as_ref().and_then(|b| {
                let kept: Vec<BoundElement> = b
                    .iter()
                    .filter_map(|b| Some(BoundElement { id: old_to_new.get(&b.id)?.clone(), kind: b.kind.clone() }))
                    .collect();
                (!kept.is_empty()).then_some(kept)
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
                if e.bound_elements.is_some() {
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

    /// Move the selection by `(dx, dy)` scene units (arrow keys: 1, with Shift 5; in grid mode
    /// the grid size, with Shift 1; see [`Document::nudge_step`]). Never snaps to the grid.
    pub fn nudge(&mut self, dx: f64, dy: f64) -> bool {
        let Some(g) = self.begin_move(Point::new(0.0, 0.0), 1.0) else { return false };
        crate::transform::move_by(self, &g, dx, dy, None);
        self.finish_move(g)
    }

    /// How far an arrow key moves the selection (`onKeyDown`): `ELEMENT_TRANSLATE_AMOUNT` (1), or
    /// with Shift `ELEMENT_SHIFT_TRANSLATE_AMOUNT` (5); in grid mode the grid size, or with
    /// Shift 1.
    pub fn nudge_step(&self, shift: bool) -> f64 {
        match (self.effective_grid_size(), shift) {
            (Some(size), false) => size,
            (_, true) if self.effective_grid_size().is_some() => 1.0,
            (_, true) => 5.0,
            _ => 1.0,
        }
    }
}

/// What Lock / Unlock in the context menu says (`actionToggleElementLock`'s `label`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockLabel {
    Lock,
    Unlock,
    LockAll,
    UnlockAll,
}

impl LockLabel {
    pub fn text(self) -> &'static str {
        match self {
            LockLabel::Lock => "Lock",
            LockLabel::Unlock => "Unlock",
            LockLabel::LockAll => "Lock all",
            LockLabel::UnlockAll => "Unlock all",
        }
    }
}

impl Document {
    /// The selected live elements (`getSelectedElements` without bound text).
    fn selected_live(&self) -> Vec<&crate::Element> {
        self.selection.iter().filter_map(|id| self.element(id)).filter(|e| !e.is_deleted).collect()
    }

    /// Whether Lock / Unlock applies (`actionToggleElementLock`'s `predicate`): something is
    /// selected, and no locked element inside a frame.
    pub fn can_toggle_lock(&self) -> bool {
        let selected = self.selected_live();
        !selected.is_empty() && !selected.iter().any(|e| e.locked && e.frame_id.is_some())
    }

    /// The label of Lock / Unlock for the selection: a single element (not a frame) says Lock or
    /// Unlock; several say Lock all unless every one is locked already.
    pub fn lock_label(&self) -> LockLabel {
        let selected = self.selected_live();
        match selected.as_slice() {
            [one] if !is_frame(one) => {
                if one.locked {
                    LockLabel::Unlock
                } else {
                    LockLabel::Lock
                }
            }
            _ if selected.iter().all(|e| !e.locked) => LockLabel::LockAll,
            _ => LockLabel::UnlockAll,
        }
    }

    /// Lock or unlock the selection (Cmd+Shift+L, `actionToggleElementLock`): with their bound
    /// text and the children of selected frames, every element is locked unless all of them are
    /// locked already, in which case all are unlocked. The selection stays. One undo entry;
    /// `false` if nothing was selected.
    pub fn toggle_lock_selection(&mut self) -> bool {
        let mut ids: Vec<String> = Vec::new();
        let add = |id: &str, ids: &mut Vec<String>| {
            if !ids.iter().any(|x| x == id) {
                ids.push(id.to_string());
            }
        };
        for el in self.selected_live() {
            add(&el.id, &mut ids);
            if let Some(text) = self.bound_text(&el.id) {
                add(&text.id, &mut ids);
            }
            if is_frame(el) {
                for child in self.frame_children(&el.id) {
                    add(&child, &mut ids);
                }
            }
        }
        if ids.is_empty() {
            return false;
        }
        let lock = ids.iter().filter_map(|id| self.element(id)).all(|e| !e.locked);
        for id in &ids {
            self.update(id, |e| e.locked = lock);
        }
        self.commit()
    }

    /// Whether "Unlock all" applies (`actionUnlockAllElements`'s `predicate`): nothing is selected
    /// and some element is locked.
    pub fn can_unlock_all(&self) -> bool {
        self.selection.is_empty() && self.elements().iter().any(|e| !e.is_deleted && e.locked)
    }

    /// Unlock every locked element and select them (`actionUnlockAllElements`). One undo entry;
    /// `false` if none was locked.
    pub fn unlock_all(&mut self) -> bool {
        let locked: Vec<String> =
            self.elements().iter().filter(|e| !e.is_deleted && e.locked).map(|e| e.id.clone()).collect();
        if locked.is_empty() {
            return false;
        }
        for id in &locked {
            self.update(id, |e| e.locked = false);
        }
        // Bound text is selected through its container here.
        let select: Vec<String> =
            locked.into_iter().filter(|id| self.element(id).is_some_and(|e| e.container_id.is_none())).collect();
        self.set_selection(&select);
        self.commit()
    }
}
