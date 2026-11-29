//! Groups: selecting whole groups, entering a group to edit its members, Group and Ungroup.
//!
//! Ported from `groups.ts` (`selectGroupsForSelectedElements`, `getSelectedGroupIds`,
//! `getSelectedGroupForElement`, `isSelectedViaGroup`, `editGroupForSelectedElement`,
//! `getElementsInGroup`, `addToGroup`, `removeFromSelectedGroups`), `actions/actionGroup.tsx`
//! (`actionGroup`, `actionUngroup`), `App.tsx` (`clearSelection`, the selection part of
//! `handleSelectionOnPointerDown` and of the pointer-up handler, the group part of
//! `handleCanvasDoubleClick`) and `handleEraser`'s atomic groups.
//!
//! `groupIds` run from the innermost group to the outermost. Excalidraw keeps `selectedGroupIds`
//! in its app state; here they are derived from the selection and the group being edited
//! ([`Document::selected_group_ids`]), which is what `selectGroupsForSelectedElements` computes
//! after every selection change. The selection always holds every member of a selected group.
//!
//! One deliberate difference: bound text is never put into the selection (its container stands
//! for it everywhere in this crate), where Excalidraw's group selection also lists it.

use std::collections::HashSet;

use crate::{Document, Element, Point, random::random_id};

/// `isElementInGroup`.
pub(crate) fn in_group(el: &Element, group: &str) -> bool {
    el.group_ids.iter().any(|g| g == group)
}

/// `addToGroup`: insert `group` just inside the group being edited (or outermost).
fn add_to_group(group_ids: &[String], group: &str, editing: Option<&str>) -> Vec<String> {
    let mut ids = group_ids.to_vec();
    let at = editing.and_then(|e| ids.iter().position(|g| g == e)).unwrap_or(ids.len());
    ids.insert(at, group.to_string());
    ids
}

impl Document {
    /// The group being edited (`editingGroupId`), entered by double-clicking a selected group.
    pub fn editing_group(&self) -> Option<&str> {
        self.editing_group.as_deref()
    }

    /// `getElementsInGroup` over the live elements, in z-order.
    pub(crate) fn elements_in_group(&self, group: &str) -> Vec<&Element> {
        self.elements().iter().filter(|e| !e.is_deleted && in_group(e, group)).collect()
    }

    /// The groups of `el` that are above the group being edited (all of them when none is).
    fn outer_group_ids<'a>(&self, el: &'a Element) -> &'a [String] {
        match self.editing_group.as_deref().and_then(|g| el.group_ids.iter().position(|x| x == g)) {
            Some(i) => &el.group_ids[..i],
            None => &el.group_ids,
        }
    }

    /// `selectGroupsFromGivenElements`: for each element the outermost of its groups below the
    /// one being edited, if that group has at least two live members.
    pub(crate) fn outermost_groups_of(&self, els: &[&Element]) -> Vec<String> {
        let mut groups: Vec<String> = Vec::new();
        for el in els {
            if let Some(last) = self.outer_group_ids(el).last()
                && !groups.contains(last)
            {
                groups.push(last.clone());
            }
        }
        groups.retain(|g| self.elements_in_group(g).len() >= 2);
        groups
    }

    /// `selectedGroupIds` as `selectGroupsForSelectedElements` derives them: for each selected
    /// element the outermost of its groups below the one being edited, if that group has at
    /// least two live members.
    pub fn selected_group_ids(&self) -> Vec<String> {
        let selected: Vec<&Element> =
            self.selection.iter().filter_map(|id| self.element(id)).filter(|e| !e.is_deleted).collect();
        self.outermost_groups_of(&selected)
    }

    /// `getSelectedGroupForElement`: the selected group `id` is selected through, if any.
    pub fn selected_group_of(&self, id: &str) -> Option<String> {
        let el = self.element(id)?;
        let selected = self.selected_group_ids();
        el.group_ids
            .iter()
            .filter(|g| self.editing_group.as_deref() != Some(g.as_str()))
            .find(|g| selected.contains(g))
            .cloned()
    }

    /// `selectGroupsForSelectedElements`: add every member of the selected groups to the
    /// selection. An empty selection leaves the group being edited.
    pub(crate) fn select_groups_for_selected_elements(&mut self) {
        self.selection.retain(|id| self.index.get(id).is_some_and(|&i| !self.scene.elements[i].is_deleted));
        if self.selection.is_empty() {
            self.editing_group = None;
            return;
        }
        let groups = self.selected_group_ids();
        if groups.is_empty() {
            return;
        }
        let present: HashSet<String> = self.selection.iter().cloned().collect();
        let more: Vec<String> = self
            .elements()
            .iter()
            .filter(|e| !e.is_deleted && e.container_id.is_none() && !present.contains(&e.id))
            .filter(|e| e.group_ids.iter().any(|g| groups.contains(g)))
            .map(|e| e.id.clone())
            .collect();
        self.selection.extend(more);
    }

    /// `clearSelection(hitElement)` of a press: deselect everything, but keep editing the group
    /// if the element pressed on (`hit`) belongs to it.
    pub fn clear_selection_for_hit(&mut self, hit: Option<&str>) {
        let keep = match (self.editing_group.as_deref(), hit.and_then(|h| self.element(h))) {
            (Some(g), Some(el)) => in_group(el, g),
            _ => false,
        };
        self.selection.clear();
        if !keep {
            self.editing_group = None;
        }
    }

    /// A press adds `id` to the selection (Shift, or after the selection was cleared): with its
    /// group, and keeping frames and their children apart (the `!selectedElementIds[hit]` branch
    /// of `handleSelectionOnPointerDown`).
    pub fn add_to_selection(&mut self, id: &str) {
        let Some(hit) = self.element(id).filter(|e| !e.is_deleted).cloned() else { return };
        let mut next = self.selection.clone();
        if !next.iter().any(|s| s == id) {
            next.push(id.to_string());
        }
        if crate::frame::is_frame(&hit) {
            // A frame: deselect its children.
            next.retain(|s| self.element(s).is_none_or(|e| e.frame_id.as_deref() != Some(id)));
        } else if let Some(frame) = hit.frame_id.as_deref() {
            // Inside a selected frame: the frame stays selected, not the child.
            if next.iter().any(|s| s == frame) {
                next.retain(|s| s != id);
            }
        } else {
            // In a group with frames: deselect what was selected inside those frames, and the
            // groups that held it.
            let frames: HashSet<&str> = hit
                .group_ids
                .iter()
                .flat_map(|g| self.elements_in_group(g))
                .filter(|e| crate::frame::is_frame(e))
                .map(|e| e.id.as_str())
                .collect();
            if !frames.is_empty() {
                let mut drop: HashSet<String> = HashSet::new();
                for s in &self.selection {
                    let Some(el) = self.element(s) else { continue };
                    if el.frame_id.as_deref().is_some_and(|f| frames.contains(f)) {
                        drop.insert(el.id.clone());
                        for g in &el.group_ids {
                            drop.extend(self.elements_in_group(g).iter().map(|e| e.id.clone()));
                        }
                    }
                }
                next.retain(|s| !drop.contains(s));
            }
        }
        self.selection = next;
        self.select_groups_for_selected_elements();
    }

    /// Shift-click on a release: deselect `id` if it is selected (all of its groups if it is
    /// selected through one), else add it.
    pub fn toggle_selected(&mut self, id: &str) {
        if !self.selection.iter().any(|s| s == id) {
            self.add_to_selection(id);
            return;
        }
        let Some(el) = self.element(id).cloned() else { return };
        if self.selected_group_of(id).is_some() {
            // Every member of every group `id` is in leaves the selection.
            let drop: HashSet<String> =
                el.group_ids.iter().flat_map(|g| self.elements_in_group(g)).map(|e| e.id.clone()).collect();
            self.selection.retain(|s| !drop.contains(s));
        } else {
            self.selection.retain(|s| s != id);
            self.select_groups_for_selected_elements();
        }
    }

    /// `editGroupForSelectedElement` (Cmd/Ctrl-click): select just `id`, editing its innermost
    /// group.
    pub fn edit_group_for_element(&mut self, id: &str) {
        let Some(el) = self.element(id).filter(|e| !e.is_deleted) else { return };
        self.editing_group = el.group_ids.first().cloned();
        self.selection = vec![id.to_string()];
    }

    /// A double-click at `p` on a member of a selected group enters that group: the group becomes
    /// the one being edited and the member (with its own group one level down, if any) is
    /// selected. Returns whether it did (`handleCanvasDoubleClick`); otherwise the double-click
    /// edits text.
    pub fn enter_group_at(&mut self, p: Point, zoom: f64) -> bool {
        if self.selected_group_ids().is_empty() {
            return false;
        }
        let Some(hit) = self.element_at(p, zoom, false) else { return false };
        let Some(group) = self.selected_group_of(&hit) else { return false };
        self.editing_group = Some(group);
        self.selection = vec![hit];
        self.select_groups_for_selected_elements();
        true
    }

    /// The live elements of `ids` and, for each, every member of its outermost group: what the
    /// eraser takes when it touches a grouped element (`handleEraser`).
    pub fn with_outermost_groups(&self, ids: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut done: HashSet<String> = HashSet::new();
        for id in ids {
            let Some(el) = self.element(id).filter(|e| !e.is_deleted) else { continue };
            if el.locked {
                continue;
            }
            if !out.contains(id) {
                out.push(id.clone());
            }
            if let Some(group) = el.group_ids.last()
                && done.insert(group.clone())
            {
                for member in self.elements_in_group(group) {
                    if !out.contains(&member.id) {
                        out.push(member.id.clone());
                    }
                }
            }
        }
        out
    }

    /// The selected live elements with their bound text, in z-order
    /// (`getSelectedElements({ includeBoundTextElement: true })`).
    fn selected_with_bound_text(&self) -> Vec<&Element> {
        let mut ids: HashSet<&str> = self.selection.iter().map(String::as_str).collect();
        for id in &self.selection {
            if let Some(text) = self.bound_text(id) {
                ids.insert(text.id.as_str());
            }
        }
        self.elements().iter().filter(|e| !e.is_deleted && ids.contains(e.id.as_str())).collect()
    }

    /// Whether Group (Cmd+G) would do anything (`enableActionGroup`): two or more elements, not
    /// all in one group already, and not a frame together with its children.
    pub fn can_group(&self) -> bool {
        let selected = self.selected_with_bound_text();
        if selected.len() < 2 {
            return false;
        }
        // `allElementsInSameGroup`
        let same_group = selected[0].group_ids.iter().any(|g| selected.iter().all(|e| in_group(e, g)));
        // `frameAndChildrenSelectedTogether`
        let ids: HashSet<&str> = selected.iter().map(|e| e.id.as_str()).collect();
        let frame_with_children = selected.iter().any(|e| e.frame_id.as_deref().is_some_and(|f| ids.contains(f)));
        !same_group && !frame_with_children
    }

    /// Whether Ungroup (Cmd+Shift+G) would do anything: a group is selected.
    pub fn can_ungroup(&self) -> bool {
        !self.selected_group_ids().is_empty()
    }

    /// Group the selection (Cmd+G, `actionGroup`): the selected elements (children of a selected
    /// frame excluded) get a new group just inside the one being edited, move up in the z-order
    /// to sit together just below the topmost of them, and the new group is selected. Elements
    /// from different frames leave their frames first. One undo entry; `false` if there was
    /// nothing to group.
    pub fn group_selection(&mut self) -> bool {
        let selected = self.selected_with_bound_text();
        // `getRootElements`: frames, and elements whose frame is not selected too.
        let frames: HashSet<&str> =
            selected.iter().filter(|e| crate::frame::is_frame(e)).map(|e| e.id.as_str()).collect();
        let roots: Vec<Element> = selected
            .iter()
            .filter(|e| crate::frame::is_frame(e) || e.frame_id.as_deref().is_none_or(|f| !frames.contains(f)))
            .map(|e| (*e).clone())
            .collect();
        if roots.len() < 2 {
            return false;
        }
        // Everything is in the one selected group already.
        if let [group] = self.selected_group_ids().as_slice() {
            let members: HashSet<String> =
                self.elements().iter().filter(|e| in_group(e, group)).map(|e| e.id.clone()).collect();
            if roots.iter().all(|e| members.contains(&e.id)) {
                return false;
            }
        }
        // Grouping across frames (or in and out of one): the elements leave their frames
        // (`groupByFrameLikes` + `removeElementsFromFrame`).
        let frame_ids: HashSet<Option<&str>> = roots.iter().map(|e| e.frame_id.as_deref()).collect();
        if frame_ids.len() > 1 {
            let mut leaving: Vec<String> = Vec::new();
            for e in &roots {
                let frame = if crate::frame::is_frame(e) { Some(e.id.as_str()) } else { e.frame_id.as_deref() };
                let Some(frame) = frame else { continue };
                for child in roots.iter().filter(|c| c.frame_id.as_deref() == Some(frame)) {
                    if !leaving.contains(&child.id) {
                        leaving.push(child.id.clone());
                    }
                }
            }
            self.remove_elements_from_frame(&leaving);
        }
        let group = random_id();
        let editing = self.editing_group.clone();
        for e in &roots {
            let ids = add_to_group(&e.group_ids, &group, editing.as_deref());
            self.update(&e.id, |el| el.group_ids = ids);
        }
        // Keep the order within the group, and move it to where its topmost member is.
        let order = self.element_ids();
        let in_new = |id: &String| self.element(id).is_some_and(|e| in_group(e, &group));
        let members: Vec<String> = order.iter().filter(|id| in_new(id)).cloned().collect();
        if let Some(last) = members.last()
            && let Some(last_index) = order.iter().position(|id| id == last)
        {
            let mut next: Vec<String> = order[..last_index].iter().filter(|id| !in_new(id)).cloned().collect();
            next.extend(members.iter().cloned());
            next.extend(order[last_index + 1..].iter().cloned());
            if next != order {
                self.note_order();
                self.permute_ids(&next);
                let moved: HashSet<String> = members.iter().cloned().collect();
                self.sync_moved_indices(&moved);
            }
        }
        // `selectGroup(newGroupId, { selectedGroupIds: {} })`
        let add: Vec<String> = members
            .iter()
            .filter(|id| self.element(id).is_some_and(|e| !e.is_deleted && e.container_id.is_none()))
            .filter(|id| !self.selection.contains(id))
            .cloned()
            .collect();
        self.selection.extend(add);
        self.commit()
    }

    /// Ungroup the selected groups (Cmd+Shift+G, `actionUngroup`): every element leaves them, the
    /// groups one level down are selected, and the frames the elements are in recompute their
    /// children. One undo entry; `false` if no group was selected.
    pub fn ungroup_selection(&mut self) -> bool {
        let groups = self.selected_group_ids();
        if groups.is_empty() {
            return false;
        }
        let ids = self.element_ids();
        for id in &ids {
            let Some(el) = self.element(id) else { continue };
            if !el.group_ids.iter().any(|g| groups.contains(g)) {
                continue;
            }
            let next: Vec<String> = el.group_ids.iter().filter(|g| !groups.contains(g)).cloned().collect();
            self.update(id, |e| e.group_ids = next);
        }
        let frames: Vec<String> = {
            let mut frames: Vec<String> = Vec::new();
            for id in &self.selection {
                if let Some(f) = self.element(id).and_then(|e| e.frame_id.clone())
                    && self.element(&f).is_some_and(crate::frame::is_frame)
                    && !frames.contains(&f)
                {
                    frames.push(f);
                }
            }
            frames
        };
        self.select_groups_for_selected_elements();
        for frame in frames {
            let children = self.elements_in_resizing_frame(&frame);
            self.replace_all_elements_in_frame(&children, &frame);
        }
        self.commit()
    }
}
