//! Frame membership: which elements belong to a frame (`frameId`) when a frame is drawn or
//! resized, when elements are dragged in or out, pasted, grouped or ungrouped. Ported from
//! `frame.ts` (`isCursorInFrame`, `elementOverlapsWithFrame`, `isElementIntersectingFrame`,
//! `isElementContainingFrame`, `elementsAreInFrameBounds`, `omitGroupsContainingFrameLikes`,
//! `filterElementsEligibleAsFrameChildren`, `addElementsToFrame`, `removeElementsFromFrame`,
//! `replaceAllElementsInFrame`, `getElementsCompletelyInFrame`, `getElementsInNewFrame`,
//! `omitPartialGroups`, `getElementsInResizingFrame`, `getTargetFrame`, `isElementInFrame`,
//! `updateFrameMembershipOfSelectedElements`, `getFrameLikeTitle`), `bounds.ts`
//! (`getElementLineSegments`), `utils/bbox.ts`
//! (`doLineSegmentsIntersect`) and `App.tsx` (`getTopLayerFrameAtSceneCoords`, the frame part of
//! the pointer-up handler, the frame name label).
//!
//! `addElementsToFrame` only sets `frameId` (and never reorders the elements array), so nothing
//! here moves anything in the z-order.

use std::collections::HashSet;

use crate::{
    Document, Element, Point, Rect,
    bounds::{common_bounds_array, is_linear},
    groups::in_group,
    math::rotate,
};

/// `FRAME_STYLE`: how a new frame looks, and where its name sits.
pub(crate) const FRAME_STROKE_COLOR: &str = "#bbb";
pub(crate) const FRAME_STROKE_WIDTH: f64 = 2.0;
const FRAME_NAME_OFFSET_Y: f64 = 3.0;

/// A frame's name label on screen: see [`Document::frame_name`].
#[derive(Debug, Clone, PartialEq)]
pub struct FrameName {
    pub frame: String,
    /// What the label shows: the title, cut with an ellipsis if it is wider than the frame.
    pub text: String,
    /// Where it is, in scene units.
    pub rect: Rect,
}

/// `FRAME_STYLE.nameFontSize` and `nameLineHeight`: the label's text size (screen pixels) and
/// line height.
pub const FRAME_NAME_FONT_SIZE: f64 = 14.0;
pub const FRAME_NAME_LINE_HEIGHT: f64 = 1.25;

/// `getFrameLikeTitle`.
pub fn frame_title(frame: &Element) -> String {
    frame.name.clone().unwrap_or_else(|| if frame.kind == "magicframe" { "AI Frame" } else { "Frame" }.to_string())
}

pub(crate) fn is_frame(e: &Element) -> bool {
    matches!(e.kind.as_str(), "frame" | "magicframe")
}

/// `isCursorInFrame`: `p` is inside the frame's box, edges included.
pub(crate) fn frame_contains_point(frame: &Element, p: Point) -> bool {
    p.x >= frame.x && p.x <= frame.x + frame.width && p.y >= frame.y && p.y <= frame.y + frame.height
}

type Segment = [Point; 2];

/// How a pointer drag ended, as `isElementInFrame` and `getTargetFrame` read it.
#[derive(Debug, Clone, Copy)]
enum Release<'a> {
    /// The selection was dragged (`selectedElementsAreBeingDragged`), with this frame
    /// highlighted under the pointer (`frameToHighlight`).
    Dragged(Option<&'a str>),
    /// Nothing was dragged.
    NotDragged,
}

fn push_unique<'a>(into: &mut Vec<&'a Element>, e: &'a Element) {
    if !into.iter().any(|x| x.id == e.id) {
        into.push(e);
    }
}

/// The top-level group of an element: `groupIds` run from the innermost group to the outermost.
fn topmost_group(e: &Element) -> Option<&str> {
    e.group_ids.last().map(String::as_str)
}

/// `omitGroupsContainingFrameLikes`: `selected` (or all of `all`) without the elements whose
/// outermost group also holds a frame.
fn omit_groups_containing_frames<'a>(all: &[&Element], selected: &[&'a Element]) -> Vec<&'a Element> {
    let rejected: Vec<&str> = selected
        .iter()
        .filter_map(|e| topmost_group(e))
        .filter(|g| all.iter().any(|e| e.group_ids.iter().any(|x| x == g) && is_frame(e)))
        .collect();
    selected.iter().copied().filter(|e| !topmost_group(e).is_some_and(|g| rejected.contains(&g))).collect()
}

/// `doLineSegmentsIntersect`.
fn segments_intersect(a: Segment, b: Segment) -> bool {
    const EPSILON: f64 = 1e-6;
    let bbox = |s: Segment| [s[0].x.min(s[1].x), s[0].y.min(s[1].y), s[0].x.max(s[1].x), s[0].y.max(s[1].y)];
    let cross = |l: Segment, p: Point| (l[1].x - l[0].x) * (p.y - l[0].y) - (p.x - l[0].x) * (l[1].y - l[0].y);
    let on_line = |l: Segment, p: Point| cross(l, p).abs() < EPSILON;
    let right_of = |l: Segment, p: Point| cross(l, p) < 0.0;
    let touching_or_crossing = |l: Segment, s: Segment| {
        on_line(l, s[0]) || on_line(l, s[1]) || (if right_of(l, s[0]) { !right_of(l, s[1]) } else { right_of(l, s[1]) })
    };
    let (ba, bb) = (bbox(a), bbox(b));
    ba[0] <= bb[2]
        && ba[2] >= bb[0]
        && ba[1] <= bb[3]
        && ba[3] >= bb[1]
        && touching_or_crossing(a, b)
        && touching_or_crossing(b, a)
}

impl Document {
    /// `getTopLayerFrameAtSceneCoords`: the topmost live frame whose box contains `p`.
    pub(crate) fn top_layer_frame_at(&self, p: Point) -> Option<String> {
        self.elements()
            .iter()
            .rev()
            .find(|e| !e.is_deleted && is_frame(e) && frame_contains_point(e, p))
            .map(|e| e.id.clone())
    }

    /// A frame's name label as excalidraw.com shows it over the canvas (`renderFrameNames`): an
    /// HTML label in screen pixels, not scene units, so it keeps its size at any zoom. 14px text
    /// (Helvetica here, where excalidraw.com uses its UI font, Assistant), its bottom 3px above the
    /// frame's top-left corner, at most `frame.width` pixels wide and cut with an ellipsis
    /// (`maxWidth: f.width px`, `textOverflow: ellipsis`, so the frame's width in scene units is
    /// taken as pixels). `None` for anything but a live frame.
    pub fn frame_name(&self, frame_id: &str, zoom: f64) -> Option<FrameName> {
        let frame = self.element(frame_id).filter(|f| !f.is_deleted && is_frame(f))?;
        let width =
            |s: &str| excalidraw_render::text::text_width(s, excalidraw_render::text::HELVETICA, FRAME_NAME_FONT_SIZE);
        let max = frame.width.max(0.0);
        let title = frame_title(frame);
        let (text, pixels) = if width(&title) <= max {
            let w = width(&title);
            (title, w)
        } else {
            let chars: Vec<char> = title.chars().collect();
            let text = (1..chars.len())
                .rev()
                .map(|i| format!("{}\u{2026}", chars[..i].iter().collect::<String>()))
                .find(|t| width(t) <= max)
                .unwrap_or_else(|| "\u{2026}".to_string());
            (text, max)
        };
        let height = FRAME_NAME_FONT_SIZE * FRAME_NAME_LINE_HEIGHT;
        Some(FrameName {
            frame: frame.id.clone(),
            text,
            rect: Rect {
                x: frame.x,
                y: frame.y - (FRAME_NAME_OFFSET_Y + height) / zoom,
                width: pixels / zoom,
                height: height / zoom,
            },
        })
    }

    /// The name labels of the live frames, back to front (see [`Document::frame_name`]).
    pub fn frame_names(&self, zoom: f64) -> Vec<FrameName> {
        self.elements()
            .iter()
            .filter(|e| !e.is_deleted && is_frame(e))
            .filter_map(|f| self.frame_name(&f.id, zoom))
            .collect()
    }

    /// Where the frame's name label is at `zoom`, in scene units (what `frameNameBoundsCache`
    /// measures from the label's DOM box).
    pub fn frame_name_rect(&self, frame_id: &str, zoom: f64) -> Option<Rect> {
        self.frame_name(frame_id, zoom).map(|n| n.rect)
    }

    /// The topmost live frame whose name label is at `p` at `zoom` (a click there selects the
    /// frame, a double click renames it).
    pub fn frame_name_at(&self, p: Point, zoom: f64) -> Option<String> {
        self.elements().iter().rev().filter(|e| !e.is_deleted && is_frame(e) && !e.locked).find_map(|f| {
            let r = self.frame_name_rect(&f.id, zoom)?;
            (p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height).then(|| f.id.clone())
        })
    }

    /// Rename a frame (`resetEditingFrame`: trimmed, empty means the default title). One undo
    /// entry; `false` if nothing changed.
    pub fn rename_frame(&mut self, frame_id: &str, name: &str) -> bool {
        if !self.element(frame_id).is_some_and(is_frame) {
            return false;
        }
        let trimmed = name.trim();
        let name = (!trimmed.is_empty()).then(|| trimmed.to_string());
        self.update(frame_id, |f| f.name = name);
        self.commit()
    }

    /// `getElementLineSegments`.
    fn line_segments(&self, el: &Element) -> Vec<Segment> {
        let [x1, y1, x2, y2, cx, cy] = self.abs_coords(el);
        let center = Point::new(cx, cy);
        if is_linear(el) || el.kind == "freedraw" {
            let at = |i: usize| rotate(Point::new(el.points[i][0] + el.x, el.points[i][1] + el.y), center, el.angle);
            return (0..el.points.len().saturating_sub(1)).map(|i| [at(i), at(i + 1)]).collect();
        }
        let r = |x: f64, y: f64| rotate(Point::new(x, y), center, el.angle);
        let (nw, ne, sw, se, n, s, w, e) =
            (r(x1, y1), r(x2, y1), r(x1, y2), r(x2, y2), r(cx, y1), r(cx, y2), r(x1, cy), r(x2, cy));
        match el.kind.as_str() {
            "diamond" | "ellipse" => vec![[n, w], [n, e], [s, w], [s, e]],
            _ => vec![[nw, ne], [sw, se], [nw, sw], [ne, se], [nw, e], [sw, e], [ne, w], [se, w]],
        }
    }

    /// `elementsAreInFrameBounds`: the common bounds of `els` are inside the frame's box.
    fn in_frame_bounds(&self, els: &[&Element], frame: &Element) -> bool {
        let [fx1, fy1, fx2, fy2, ..] = self.abs_coords(frame);
        common_bounds_array(self, els).is_some_and(|[x1, y1, x2, y2]| fx1 <= x1 && fy1 <= y1 && fx2 >= x2 && fy2 >= y2)
    }

    /// `isElementIntersectingFrame`.
    fn intersects_frame(&self, el: &Element, frame: &Element) -> bool {
        let frame_segments = self.line_segments(frame);
        let element_segments = self.line_segments(el);
        frame_segments.iter().any(|f| element_segments.iter().any(|e| segments_intersect(*f, *e)))
    }

    /// `isElementContainingFrame`: `getElementsWithinSelection([frame], element)` needs an
    /// unlocked frame inside the element's unrotated box.
    fn contains_frame(&self, el: &Element, frame: &Element) -> bool {
        let [fx1, fy1, fx2, fy2, ..] = self.abs_coords(frame);
        let [x1, y1, x2, y2, ..] = self.abs_coords(el);
        !frame.locked && x1 <= fx1 && y1 <= fy1 && x2 >= fx2 && y2 >= fy2
    }

    /// `elementOverlapsWithFrame`: inside the frame, crossing its edge, or around it.
    pub(crate) fn overlaps_frame(&self, el: &Element, frame: &Element) -> bool {
        self.in_frame_bounds(&[el], frame) || self.intersects_frame(el, frame) || self.contains_frame(el, frame)
    }

    /// `getElementsWithinSelection(elements, frame, elementsMap, false)` over the live elements.
    fn elements_within_frame_box(&self, frame: &Element) -> Vec<&Element> {
        let [x1, y1, x2, y2, ..] = self.abs_coords(frame);
        let live: Vec<&Element> = self.elements().iter().filter(|e| !e.is_deleted).collect();
        self.elements_within_selection(&live, [x1, y1, x2, y2], false)
    }

    /// `getElementsCompletelyInFrame`: inside the frame's box, not in a group with a frame, and
    /// not in another frame.
    fn elements_completely_in_frame(&self, frame: &Element) -> Vec<&Element> {
        let all: Vec<&Element> = self.elements().iter().filter(|e| !e.is_deleted).collect();
        let within = self.elements_within_frame_box(frame);
        omit_groups_containing_frames(&all, &within)
            .into_iter()
            .filter(|e| (!is_frame(e) && e.frame_id.is_none()) || e.frame_id.as_deref() == Some(frame.id.as_str()))
            .collect()
    }

    /// `getElementsInNewFrame` (`omitPartialGroups` of the elements completely in the frame):
    /// what a frame that was just drawn takes in.
    pub(crate) fn elements_in_new_frame(&self, frame_id: &str) -> Vec<String> {
        let Some(frame) = self.element(frame_id) else { return Vec::new() };
        let mut checked: std::collections::HashMap<&str, bool> = std::collections::HashMap::new();
        let mut out = Vec::new();
        for el in self.elements_completely_in_frame(frame) {
            let mut omit = false;
            if !el.group_ids.is_empty() {
                if el.group_ids.iter().any(|g| checked.get(g.as_str()).copied().unwrap_or(false)) {
                    omit = true;
                } else {
                    let mut members: Vec<&Element> = Vec::new();
                    for g in &el.group_ids {
                        for m in self.elements_in_group(g) {
                            if !members.iter().any(|x| x.id == m.id) {
                                members.push(m);
                            }
                        }
                    }
                    omit = !self.in_frame_bounds(&members, frame);
                }
                for g in &el.group_ids {
                    checked.insert(g.as_str(), omit);
                }
            }
            if !omit {
                out.push(el.id.clone());
            }
        }
        out
    }

    /// `getElementsInResizingFrame`: the children a frame has after it was resized (or drawn, for
    /// the highlight while drawing it): those completely inside, children still crossing its
    /// edge, and whole groups. Bound text is left out (`addElementsToFrame` adds it back).
    pub fn elements_in_resizing_frame(&self, frame_id: &str) -> Vec<String> {
        let Some(frame) = self.element(frame_id) else { return Vec::new() };
        let prev: Vec<&Element> =
            self.elements().iter().filter(|e| !e.is_deleted && e.frame_id.as_deref() == Some(frame_id)).collect();
        let mut next: Vec<&Element> = prev.clone();
        let mut completely: Vec<&Element> = self.elements_completely_in_frame(frame);
        for e in &prev {
            if self.contains_frame(e, frame) && !completely.iter().any(|c| c.id == e.id) {
                completely.push(e);
            }
        }
        let not_completely: Vec<&Element> =
            prev.iter().copied().filter(|e| !completely.iter().any(|c| c.id == e.id)).collect();
        let mut groups_to_keep: HashSet<&str> =
            completely.iter().flat_map(|e| e.group_ids.iter().map(String::as_str)).collect();
        for e in &not_completely {
            if !self.intersects_frame(e, frame) {
                if e.group_ids.is_empty() {
                    next.retain(|n| n.id != e.id);
                }
            } else {
                groups_to_keep.extend(e.group_ids.iter().map(String::as_str));
            }
        }
        for e in &not_completely {
            if !e.group_ids.is_empty() && !e.group_ids.iter().any(|g| groups_to_keep.contains(g.as_str())) {
                next.retain(|n| n.id != e.id);
            }
        }
        for e in completely.iter().filter(|e| e.group_ids.is_empty()) {
            push_unique(&mut next, e);
        }
        // `selectGroupsFromGivenElements` of the grouped elements completely inside: whole groups
        // that fit in the frame join it.
        let grouped: Vec<&Element> = completely.iter().copied().filter(|e| !e.group_ids.is_empty()).collect();
        for group in self.outermost_groups_of(&grouped) {
            let members = self.elements_in_group(&group);
            if self.in_frame_bounds(&members, frame) {
                for m in members {
                    push_unique(&mut next, m);
                }
            }
        }
        next.into_iter().filter(|e| !(e.kind == "text" && e.container_id.is_some())).map(|e| e.id.clone()).collect()
    }

    /// The boxes `renderElementsBoxHighlight` draws around `ids` (the elements a frame being drawn
    /// would take in): one per group of them (outermost below the group being edited), one per
    /// element in no group; common bounds `[x1, y1, x2, y2]`, unpadded.
    pub fn highlight_boxes(&self, ids: &[String]) -> Vec<[f64; 4]> {
        let els: Vec<&Element> = ids.iter().filter_map(|id| self.element(id)).filter(|e| !e.is_deleted).collect();
        let (loose, grouped): (Vec<&Element>, Vec<&Element>) = els.iter().partition(|e| e.group_ids.is_empty());
        let mut out: Vec<[f64; 4]> = Vec::new();
        for group in self.outermost_groups_of(&grouped) {
            let members: Vec<&Element> = els.iter().copied().filter(|e| in_group(e, &group)).collect();
            out.extend(common_bounds_array(self, &members));
        }
        for el in loose {
            out.extend(common_bounds_array(self, &[el]));
        }
        out
    }

    /// `removeElementsFromFrame`: the elements (and their bound text) leave their frames.
    pub(crate) fn remove_elements_from_frame(&mut self, ids: &[String]) {
        let mut leaving: Vec<String> = Vec::new();
        for id in ids {
            let Some(el) = self.element(id) else { continue };
            if el.frame_id.is_none() {
                continue;
            }
            leaving.push(id.clone());
            if let Some(text) = self.bound_text(id) {
                leaving.push(text.id.clone());
            }
        }
        for id in leaving {
            self.update(&id, |e| e.frame_id = None);
        }
    }

    /// `replaceAllElementsInFrame`: the frame's children become exactly `children` (and their
    /// bound text).
    pub(crate) fn replace_all_elements_in_frame(&mut self, children: &[String], frame_id: &str) {
        let current: Vec<String> =
            self.elements().iter().filter(|e| e.frame_id.as_deref() == Some(frame_id)).map(|e| e.id.clone()).collect();
        self.remove_elements_from_frame(&current);
        self.add_elements_to_frame(children, frame_id);
    }

    /// `getTargetFrame`: for a selected element of a dragged selection the frame under the
    /// pointer (`frameToHighlight`), unless the element's own frame is selected too; otherwise
    /// the element's own frame.
    fn target_frame<'a>(&'a self, el: &'a Element, release: Release<'_>) -> Option<&'a Element> {
        let el = match el.container_id.as_deref().and_then(|c| self.element(c)) {
            Some(container) if el.kind == "text" => container,
            _ => el,
        };
        let selected = |id: &str| self.selection.iter().any(|s| s == id);
        let containing = || el.frame_id.as_deref().and_then(|f| self.element(f));
        if el.frame_id.as_deref().is_some_and(selected) && selected(&el.id) {
            return containing();
        }
        match release {
            Release::Dragged(highlight) if selected(&el.id) => highlight.and_then(|f| self.element(f)),
            _ => containing(),
        }
    }

    /// `isElementInFrame` at the release of a pointer drag. Only a selected element of a
    /// dragged selection can be found outside its target frame; anything else is in it as long
    /// as there is one ("if the element is not selected, or it is selected but not being dragged,
    /// frame membership won't update, so return true").
    fn in_frame_after_release(&self, el: &Element, release: Release<'_>) -> bool {
        let Some(frame) = self.target_frame(el, release) else { return false };
        let Release::Dragged(highlight) = release else { return true };
        let el = match el.container_id.as_deref().and_then(|c| self.element(c)) {
            Some(container) if el.kind == "text" => container,
            _ => el,
        };
        let selected = |id: &str| self.selection.iter().any(|s| s == id);
        if !selected(&el.id) || selected(&frame.id) {
            return true;
        }
        if el.group_ids.is_empty() {
            return self.overlaps_frame(el, frame);
        }
        let mut members: Vec<&Element> = Vec::new();
        for g in &el.group_ids {
            for m in self.elements_in_group(g) {
                if !members.iter().any(|x| x.id == m.id) {
                    members.push(m);
                }
            }
        }
        if self.editing_group.is_some() {
            if highlight.is_some() {
                return true;
            }
            members.retain(|m| !selected(&m.id));
        }
        if members.iter().any(|m| is_frame(m)) {
            return false;
        }
        members.iter().any(|m| self.overlaps_frame(m, frame))
    }

    /// The frame that lights up while the selection is dragged with the pointer at `p`: the
    /// topmost frame there, unless a frame is part of the selection (`frameToHighlight`).
    pub fn frame_to_highlight(&self, p: Point) -> Option<String> {
        if self.selected_elements().iter().any(|e| is_frame(e)) {
            return None;
        }
        self.top_layer_frame_at(p)
    }

    /// Frame membership after the selection was dragged and dropped with the pointer at `p`
    /// (the pointer-up handler of `App.tsx`): elements dropped on a frame join it, elements
    /// dragged off their frame leave it. Elements that join or leave a frame while their group is
    /// being edited leave that group.
    pub(crate) fn update_frame_membership_after_drag(&mut self, p: Point) {
        let highlight = self.frame_to_highlight(p);
        self.update_frame_membership_at_release(p, Release::Dragged(highlight.as_deref()));
    }

    /// The release of a Cmd/Ctrl box selection at `p`: one undo entry for what changed; `false`
    /// if nothing did.
    ///
    /// Upstream quirk, ported as is: a Cmd/Ctrl press sets `pointerDownState.drag.hasOccurred` on
    /// the first move (it is on a selected element, or inside the selection box) although
    /// nothing is dragged, so `onPointerUpFromPointerDownHandler` still runs its frame update for
    /// the box-selected elements, with `selectedElementsAreBeingDragged` false. `getTargetFrame`
    /// then gives each element its own frame and `isElementInFrame` says yes whenever there is
    /// one, so with the pointer over a frame that is not selected, the selected elements that
    /// are in another frame move to that one; nothing else changes, except that an element
    /// whose frame is gone leaves it. The same pointer-up rebinds the selected arrows as after a
    /// drag (`bindOrUnbindLinearElements`), which leaves arrows that did not move as they were.
    pub fn finish_cmd_box_select_at(&mut self, p: Point, zoom: f64) -> bool {
        self.update_frame_membership_at_release(p, Release::NotDragged);
        let arrows: Vec<String> =
            self.selected_elements().iter().filter(|e| is_linear(e)).map(|e| e.id.clone()).collect();
        for id in &arrows {
            self.rebind_after_arrow_moved(id, zoom, true);
        }
        self.commit()
    }

    fn update_frame_membership_at_release(&mut self, p: Point, release: Release<'_>) {
        let top = self.top_layer_frame_at(p);
        let selected: Vec<Element> = self.selected_elements().into_iter().cloned().collect();
        let selected_ids: Vec<String> = selected.iter().map(|e| e.id.clone()).collect();
        match top {
            Some(top) if !selected_ids.contains(&top) => {
                let to_add: Vec<String> = selected
                    .iter()
                    .filter(|e| e.frame_id.as_deref() != Some(top.as_str()))
                    .filter(|e| self.in_frame_after_release(e, release))
                    .map(|e| e.id.clone())
                    .collect();
                if self.editing_group.is_some() {
                    self.leave_editing_group(&to_add);
                }
                self.add_elements_to_frame(&to_add, &top);
            }
            None if self.editing_group.is_some() => {
                let to_remove: Vec<String> = selected
                    .iter()
                    .filter(|e| e.frame_id.is_some() && !self.in_frame_after_release(e, release))
                    .map(|e| e.id.clone())
                    .collect();
                self.leave_editing_group(&to_remove);
            }
            _ => {}
        }
        // `updateFrameMembershipOfSelectedElements`
        let mut candidates: Vec<String> = selected_ids.clone();
        if self.editing_group.is_some() {
            for e in &selected {
                for g in &e.group_ids {
                    for m in self.elements_in_group(g) {
                        if !candidates.contains(&m.id) {
                            candidates.push(m.id.clone());
                        }
                    }
                }
            }
        }
        let leaving: Vec<String> = candidates
            .iter()
            .filter_map(|id| self.element(id))
            .filter(|e| e.frame_id.is_some() && !is_frame(e) && !self.in_frame_after_release(e, release))
            .map(|e| e.id.clone())
            .collect();
        self.remove_elements_from_frame(&leaving);
    }

    /// `updateGroupIdsAfterEditingGroup`: the elements leave the group being edited (and the
    /// groups inside it), groups left with a single member dissolve, and editing ends.
    fn leave_editing_group(&mut self, ids: &[String]) {
        let Some(editing) = self.editing_group.clone() else { return };
        if ids.is_empty() {
            return;
        }
        for id in ids {
            let Some(el) = self.element(id) else { continue };
            let Some(i) = el.group_ids.iter().position(|g| *g == editing) else { continue };
            let next = el.group_ids[..i].to_vec();
            self.update(id, |e| e.group_ids = next);
        }
        let lonely: Vec<String> = self
            .elements()
            .iter()
            .filter(|e| {
                e.group_ids.last().is_some_and(|g| self.elements().iter().filter(|x| in_group(x, g)).count() < 2)
            })
            .map(|e| e.id.clone())
            .collect();
        for id in lonely {
            self.update(&id, |e| e.group_ids.clear());
        }
        self.editing_group = None;
    }

    /// `filterElementsEligibleAsFrameChildren`: which of `ids` (the pasted elements) belong in
    /// `frame_id`: not frames, not children of another pasted frame, and, for a group, all of it
    /// if any member overlaps the frame.
    pub(crate) fn eligible_as_frame_children(&self, ids: &[String], frame_id: &str) -> Vec<String> {
        let Some(frame) = self.element(frame_id) else { return Vec::new() };
        let all: Vec<&Element> = ids.iter().filter_map(|id| self.element(id)).collect();
        let elements = omit_groups_containing_frames(&all, &all);
        let other_frames: Vec<&str> =
            elements.iter().filter(|e| is_frame(e) && e.id != frame.id).map(|e| e.id.as_str()).collect();
        let mut processed: Vec<&str> = Vec::new();
        let mut eligible: Vec<String> = Vec::new();
        for el in &elements {
            if is_frame(el) || el.frame_id.as_deref().is_some_and(|f| other_frames.contains(&f)) {
                continue;
            }
            if let Some(group) = topmost_group(el) {
                if processed.contains(&group) {
                    continue;
                }
                processed.push(group);
                let members: Vec<&&Element> =
                    elements.iter().filter(|e| e.group_ids.iter().any(|g| g == group)).collect();
                if members.iter().any(|m| self.overlaps_frame(m, frame)) {
                    eligible.extend(members.iter().map(|m| m.id.clone()));
                }
            } else if self.overlaps_frame(el, frame) {
                eligible.push(el.id.clone());
            }
        }
        eligible
    }

    /// `addElementsToFrame`: set `frameId` on the eligible elements (and on the bound text of
    /// each, if it was not supplied too), skipping the ones already in the frame.
    pub(crate) fn add_elements_to_frame(&mut self, to_add: &[String], frame_id: &str) {
        let all: Vec<&Element> = self.elements().iter().collect();
        let supplied: Vec<&Element> = to_add.iter().filter_map(|id| self.element(id)).collect();
        let in_frame = |id: &str| self.element(id).is_some_and(|e| e.frame_id.as_deref() == Some(frame_id));
        let other_frames: Vec<&str> =
            supplied.iter().filter(|e| is_frame(e) && e.id != frame_id).map(|e| e.id.as_str()).collect();
        let mut final_ids: Vec<String> = Vec::new();
        for el in omit_groups_containing_frames(&all, &supplied) {
            if is_frame(el) || el.frame_id.as_deref().is_some_and(|f| other_frames.contains(&f)) {
                continue;
            }
            // Selected together with the frame it is in: it stays there.
            if el.frame_id.as_deref().is_some_and(|f| self.selection.iter().any(|s| s == f))
                && self.selection.contains(&el.id)
            {
                continue;
            }
            if !in_frame(&el.id) {
                final_ids.push(el.id.clone());
            }
            if let Some(text) = self.bound_text(&el.id)
                && !to_add.contains(&text.id)
                && !in_frame(&text.id)
            {
                final_ids.push(text.id.clone());
            }
        }
        for id in final_ids {
            self.update(&id, |e| e.frame_id = Some(frame_id.to_string()));
        }
    }
}
