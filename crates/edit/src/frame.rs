//! Frame membership for elements that arrive from outside a gesture (pasted ones). Ported from
//! `frame.ts` (`isCursorInFrame`, `elementOverlapsWithFrame`, `isElementIntersectingFrame`,
//! `isElementContainingFrame`, `elementsAreInFrameBounds`, `omitGroupsContainingFrameLikes`,
//! `filterElementsEligibleAsFrameChildren`, `addElementsToFrame`), `bounds.ts`
//! (`getElementLineSegments`), `utils/bbox.ts` (`doLineSegmentsIntersect`) and `App.tsx`
//! (`getTopLayerFrameAtSceneCoords`).
//!
//! `addElementsToFrame` only sets `frameId` (and never reorders the elements array), so nothing
//! here moves anything in the z-order.
//!
//! Not ported: the `selectedElementIds` test in `addElementsToFrame` (it skips an element that is
//! selected together with its frame; pasted elements are fresh and never selected yet).

use crate::{
    Document, Element, Point,
    bounds::{common_bounds_array, is_linear},
    math::rotate,
};

pub(crate) fn is_frame(e: &Element) -> bool {
    matches!(e.kind.as_str(), "frame" | "magicframe")
}

/// `isCursorInFrame`: `p` is inside the frame's box, edges included.
pub(crate) fn frame_contains_point(frame: &Element, p: Point) -> bool {
    p.x >= frame.x && p.x <= frame.x + frame.width && p.y >= frame.y && p.y <= frame.y + frame.height
}

type Segment = [Point; 2];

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

    /// `elementOverlapsWithFrame`: inside the frame, crossing its edge, or around it.
    fn overlaps_frame(&self, el: &Element, frame: &Element) -> bool {
        let [fx1, fy1, fx2, fy2, ..] = self.abs_coords(frame);
        // `elementsAreInFrameBounds`.
        if let Some([x1, y1, x2, y2]) = common_bounds_array(self, &[el])
            && fx1 <= x1
            && fy1 <= y1
            && fx2 >= x2
            && fy2 >= y2
        {
            return true;
        }
        // `isElementIntersectingFrame`.
        let frame_segments = self.line_segments(frame);
        let element_segments = self.line_segments(el);
        if frame_segments.iter().any(|f| element_segments.iter().any(|e| segments_intersect(*f, *e))) {
            return true;
        }
        // `isElementContainingFrame`: `getElementsWithinSelection([frame], element)` needs an
        // unlocked frame inside the element's unrotated box.
        let [x1, y1, x2, y2, ..] = self.abs_coords(el);
        !frame.locked && x1 <= fx1 && y1 <= fy1 && x2 >= fx2 && y2 >= fy2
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
