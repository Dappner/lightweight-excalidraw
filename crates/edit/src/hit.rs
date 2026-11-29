//! Hit testing with Excalidraw's rules.
//!
//! Ported from `collision.ts` (`hitElementItself`, `shouldTestInside`), `shapes.tsx`
//! (`getElementShape`), `utils/geometry/shape.ts`, `App.tsx` (`hitElement`, `getElementAtPosition`,
//! `getElementsAtPosition`, `handleEraser`, `isHittingCommonBoundingBoxOfSelectedElements`),
//! `resizeTest.ts` and `selection.ts` (`getElementsWithinSelection`).
//!
//! `zoom` is the viewport zoom (screen pixels per scene unit). Thresholds are in screen pixels:
//! Excalidraw's `DEFAULT_COLLISION_THRESHOLD` is `2 * (2 * 2) - 0.00001`, so about `8 / zoom`
//! scene units (not 10).

use crate::{
    Document, Element, HandleKind, Point, Rect,
    bounds::is_linear,
    handles::{OMIT_DEFAULT, get_transform_handles, handles_from_coords, show_bounding_box},
    math::{
        Ellipse, point_in_ellipse, point_on_curve, point_on_ellipse, point_on_polygon, point_on_segment,
        polygon_includes, rotate,
    },
};

/// `DEFAULT_COLLISION_THRESHOLD`.
pub(crate) const COLLISION_THRESHOLD: f64 = 8.0 - 0.00001;
/// `SIDE_RESIZING_THRESHOLD`.
pub(crate) const SIDE_RESIZING_THRESHOLD: f64 = 4.0;
/// `LinearElementEditor.POINT_HANDLE_SIZE`.
pub(crate) const POINT_HANDLE_SIZE: f64 = 10.0;

/// What is under the pointer, for choosing a cursor and for pointer-down.
#[derive(Debug, Clone, PartialEq)]
pub enum HoverTarget {
    Nothing,
    /// A selectable element (bound text resolves to its container).
    Element(String),
    /// Inside the bounding box of the current multi-selection but not on an element: dragging
    /// moves the selection.
    SelectionBox,
    /// A transform handle of the current selection.
    Handle(HandleKind),
    /// A point of the selected line or arrow.
    LinearPoint {
        element: String,
        index: usize,
    },
}

/// A pure geometric shape in scene space (`GeometricShape`).
pub(crate) enum Shape {
    Polygon(Vec<Point>),
    Ellipse(Ellipse),
    /// Open polyline (free-draw strokes).
    Polyline(Vec<Point>),
    /// Cubic beziers of a hand-drawn line.
    Polycurve(Vec<[Point; 4]>),
}

impl Shape {
    /// `isPointInShape`.
    fn contains(&self, p: Point) -> bool {
        match self {
            Shape::Polygon(poly) => polygon_includes(p, poly),
            Shape::Ellipse(e) => point_in_ellipse(p, e),
            Shape::Polyline(pts) => polygon_includes(p, pts),
            Shape::Polycurve(_) => false,
        }
    }

    /// `isPointOnShape`.
    fn on_outline(&self, p: Point, threshold: f64) -> bool {
        match self {
            Shape::Polygon(poly) => point_on_polygon(p, poly, threshold),
            Shape::Ellipse(e) => point_on_ellipse(p, e, threshold),
            Shape::Polyline(pts) => pts.windows(2).any(|w| point_on_segment(p, w[0], w[1], threshold)),
            Shape::Polycurve(curves) => curves.iter().any(|c| point_on_curve(p, c, threshold)),
        }
    }
}

/// `isTransparent`.
/// `isTransparent`.
pub(crate) fn is_transparent(color: &str) -> bool {
    (color.len() == 5 && color.ends_with('0')) || (color.len() == 9 && color.ends_with("00")) || color == "transparent"
}

/// `isTextBindableContainer`-ish: shapes and arrows that can carry bound text.
pub(crate) fn is_text_container(el: &Element) -> bool {
    matches!(el.kind.as_str(), "rectangle" | "diamond" | "ellipse" | "arrow")
}

/// `hasBoundTextElement`.
fn has_bound_text(el: &Element) -> bool {
    is_text_container(el) && el.bound_elements.as_ref().is_some_and(|b| b.iter().any(|b| b.kind == "text"))
}

/// `isPathALoop`.
pub(crate) fn is_path_a_loop(points: &[[f64; 2]]) -> bool {
    if points.len() >= 3 {
        let (first, last) = (points[0], points[points.len() - 1]);
        return (first[0] - last[0]).hypot(first[1] - last[1]) <= 8.0;
    }
    false
}

/// `shouldTestInside`.
fn should_test_inside(el: &Element) -> bool {
    if el.kind == "arrow" {
        return false;
    }
    let draggable_from_inside = !is_transparent(&el.background_color) || has_bound_text(el) || el.kind == "text";
    match el.kind.as_str() {
        "line" | "freedraw" => draggable_from_inside && is_path_a_loop(&el.points),
        _ => draggable_from_inside || el.kind == "image",
    }
}

impl Document {
    /// `getElementShape`.
    pub(crate) fn element_shape(&self, el: &Element) -> Shape {
        match el.kind.as_str() {
            "ellipse" => Shape::Ellipse(Ellipse {
                center: Point::new(el.x + el.width / 2.0, el.y + el.height / 2.0),
                angle: el.angle,
                half_width: el.width / 2.0,
                half_height: el.height / 2.0,
            }),
            "line" | "arrow" => {
                let [_, _, _, _, cx, cy] = self.abs_coords(el);
                let center = Point::new(cx, cy);
                let tf = |p: Point| rotate(Point::new(p.x + el.x, p.y + el.y), center, el.angle);
                let geometry = self.linear_geometry(el);
                if should_test_inside(el) {
                    // `getClosedCurveShape`: a polygon through the points, or through the curve.
                    let pts: Vec<Point> = if el.roundness.is_none() {
                        el.points.iter().map(|p| tf(Point::from(*p))).collect()
                    } else {
                        let mut pts = Vec::new();
                        for c in &geometry.curves {
                            let c4 = c.map(Point::from);
                            for i in 0..10 {
                                pts.push(tf(crate::math::bezier_point(&c4, f64::from(i) / 10.0)));
                            }
                        }
                        pts
                    };
                    Shape::Polygon(pts)
                } else {
                    Shape::Polycurve(geometry.curves.iter().map(|c| c.map(|p| tf(Point::from(p)))).collect())
                }
            }
            "freedraw" => {
                let [_, _, _, _, cx, cy] = self.abs_coords(el);
                let center = Point::new(cx, cy);
                let pts: Vec<Point> =
                    el.points.iter().map(|p| rotate(Point::new(p[0] + el.x, p[1] + el.y), center, el.angle)).collect();
                if should_test_inside(el) { Shape::Polygon(pts) } else { Shape::Polyline(pts) }
            }
            _ => Shape::Polygon(self.box_polygon(el)),
        }
    }

    /// `getPolygonShape`: the rotated corners (or the diamond's four tips).
    pub(crate) fn box_polygon(&self, el: &Element) -> Vec<Point> {
        let (x, y, w, h) = (el.x, el.y, el.width, el.height);
        let c = Point::new(x + w / 2.0, y + h / 2.0);
        let pts = if el.kind == "diamond" {
            vec![Point::new(c.x, y), Point::new(x + w, c.y), Point::new(c.x, y + h), Point::new(x, c.y)]
        } else {
            vec![Point::new(x, y), Point::new(x + w, y), Point::new(x + w, y + h), Point::new(x, y + h)]
        };
        pts.into_iter().map(|p| rotate(p, c, el.angle)).collect()
    }

    /// `hitElementItself`.
    fn hit_itself(&self, el: &Element, p: Point, threshold: f64) -> bool {
        let shape = self.element_shape(el);
        if should_test_inside(el) {
            shape.contains(p) || shape.on_outline(p, threshold)
        } else {
            shape.on_outline(p, threshold)
        }
    }

    /// `getBoundTextShape` hit: is `p` inside the bound text of `el`?
    fn hit_bound_text(&self, el: &Element, p: Point) -> bool {
        let Some(text) = self.bound_text(&el.id) else { return false };
        let poly = if el.kind == "arrow" {
            let (x, y) = self.arrow_label_position(el, text);
            let mut moved = text.clone();
            moved.x = x;
            moved.y = y;
            self.box_polygon(&moved)
        } else {
            self.box_polygon(text)
        };
        polygon_includes(p, &poly)
    }

    /// `hitElement` of `App.tsx`: a selected element is also hit inside its selection box; bound
    /// text counts as part of its container.
    fn hit_element(&self, el: &Element, p: Point, zoom: f64) -> bool {
        let threshold = COLLISION_THRESHOLD / zoom;
        // A frame is also hit on its name label (`frameNameBound`).
        if crate::frame::is_frame(el)
            && let Some(r) = self.frame_name_rect(&el.id, zoom)
            && p.x >= r.x
            && p.x <= r.x + r.width
            && p.y >= r.y
            && p.y <= r.y + r.height
        {
            return true;
        }
        if self.selection.contains(&el.id) && show_bounding_box(&[el]) {
            let padding = if el.kind == "image" { 0.0 } else { threshold };
            if polygon_includes(p, &self.selection_box_polygon(el, padding)) {
                return true;
            }
        }
        if self.hit_bound_text(el, p) {
            return true;
        }
        self.hit_itself(el, p, threshold)
    }

    /// `getSelectionBoxShape`: the element's absolute box grown by `padding`, rotated.
    pub(crate) fn selection_box_polygon(&self, el: &Element, padding: f64) -> Vec<Point> {
        let [x1, y1, x2, y2, cx, cy] = self.abs_coords(el);
        let c = Point::new(cx, cy);
        [
            (x1 - padding, y1 - padding),
            (x2 + padding, y1 - padding),
            (x2 + padding, y2 + padding),
            (x1 - padding, y2 + padding),
        ]
        .into_iter()
        .map(|(x, y)| rotate(Point::new(x, y), c, el.angle))
        .collect()
    }

    /// Whether `p` is inside the frame an element belongs to (hitting a frame child from outside
    /// the frame is not a hit, because children are clipped).
    fn cursor_in_frame(&self, el: &Element, p: Point) -> bool {
        match el.frame_id.as_deref().and_then(|f| self.element(f)) {
            Some(f) if crate::frame::is_frame(f) => crate::frame::frame_contains_point(f, p),
            _ => true,
        }
    }

    /// `getElementsAtPosition`: live, unlocked, non-bound-text elements hit at `p`, back to front.
    pub(crate) fn elements_at_position(&self, p: Point, zoom: f64) -> Vec<&Element> {
        self.elements_at_position_with(p, zoom, false)
    }

    /// [`Document::elements_at_position`], with locked elements too when `include_locked`
    /// (`includeLockedElements`).
    fn elements_at_position_with(&self, p: Point, zoom: f64, include_locked: bool) -> Vec<&Element> {
        self.scene
            .elements
            .iter()
            .filter(|e| {
                !e.is_deleted && (include_locked || !e.locked) && !(e.kind == "text" && e.container_id.is_some())
            })
            .filter(|e| !e.is_invisibly_small())
            .filter(|e| self.hit_element(e, p, zoom))
            .filter(|e| self.cursor_in_frame(e, p))
            .collect()
    }

    /// The element a click at `p` selects: the topmost hit, bound text resolves to its container
    /// (`getElementAtPosition`). With `prefer_selected`, an already selected element among
    /// several hits wins, so overlapping elements can still be dragged.
    pub fn element_at(&self, p: Point, zoom: f64, prefer_selected: bool) -> Option<String> {
        self.element_at_with(p, zoom, prefer_selected, false)
    }

    /// The element a right-click at `p` is on (`handleCanvasContextMenu`: `getElementAtPosition`
    /// with `preferSelected` and `includeLockedElements`), so a locked element can still be
    /// selected there and unlocked.
    pub fn context_menu_target(&self, p: Point, zoom: f64) -> Option<String> {
        self.element_at_with(p, zoom, true, true)
    }

    fn element_at_with(&self, p: Point, zoom: f64, prefer_selected: bool, include_locked: bool) -> Option<String> {
        let hits = self.elements_at_position_with(p, zoom, include_locked);
        match hits.len() {
            0 => None,
            1 => Some(hits[0].id.clone()),
            n => {
                if prefer_selected && let Some(e) = hits.iter().rev().find(|e| self.selection.contains(&e.id)) {
                    return Some(e.id.clone());
                }
                let top = hits[n - 1];
                // Hitting the topmost element only through its bounding box while also hitting
                // another element: the other one wins.
                if self.hit_itself(top, p, COLLISION_THRESHOLD / zoom / 2.0) {
                    Some(top.id.clone())
                } else {
                    Some(hits[n - 2].id.clone())
                }
            }
        }
    }

    /// Whether any of the elements hit at `p` is selected (`someHitElementIsSelected`).
    pub fn hits_selected_element(&self, p: Point, zoom: f64) -> bool {
        self.elements_at_position(p, zoom).iter().any(|e| self.selection.contains(&e.id))
    }

    /// Whether `p` hits the element itself: filled shapes inside, transparent ones only near the
    /// stroke (`hitElementItself`), or its bound text.
    pub fn hits_element(&self, id: &str, p: Point, zoom: f64) -> bool {
        self.element(id).is_some_and(|e| !e.is_deleted && self.hit_element(e, p, zoom))
    }

    /// Ids of the elements a selection box `rect` takes (the box selection of
    /// `onPointerMoveFromPointerDownHandler`: `getElementsWithinSelection(elements,
    /// selectionElement, elementsMap, false)`). A frame and its children can come out together:
    /// the box selection does not drop the children of a boxed frame.
    pub fn elements_in_box(&self, rect: Rect) -> Vec<String> {
        let live: Vec<&Element> = self.elements().iter().filter(|e| !e.is_deleted).collect();
        let selection = [rect.x, rect.y, rect.x + rect.width, rect.y + rect.height];
        self.elements_within_selection(&live, selection, false).into_iter().map(|e| e.id.clone()).collect()
    }

    /// `getElementsWithinSelection`: of `elements`, the unlocked ones that are not bound text and
    /// whose bounds, cut to their frame's, lie inside `selection` (`[x1, y1, x2, y2]`); with
    /// `exclude_elements_in_frames` the children of frames among them are dropped
    /// (`excludeElementsInFramesFromSelection`); an element in a frame only counts where it
    /// overlaps that frame (`elementOverlapsWithFrame`), as it is clipped to it.
    pub(crate) fn elements_within_selection<'a>(
        &'a self,
        elements: &[&'a Element],
        selection: [f64; 4],
        exclude_elements_in_frames: bool,
    ) -> Vec<&'a Element> {
        let [sx1, sy1, sx2, sy2] = selection;
        // `getContainingFrame` over the non-deleted elements.
        let containing_frame =
            |e: &Element| e.frame_id.as_deref().and_then(|f| self.element(f)).filter(|f| !f.is_deleted);
        let mut within: Vec<&Element> = elements
            .iter()
            .copied()
            .filter(|e| {
                let [mut x1, mut y1, mut x2, mut y2] = self.element_bounds(e);
                if let Some(frame) = containing_frame(e) {
                    let [fx1, fy1, fx2, fy2] = self.element_bounds(frame);
                    x1 = x1.max(fx1);
                    y1 = y1.max(fy1);
                    x2 = x2.min(fx2);
                    y2 = y2.min(fy2);
                }
                !e.locked && e.container_id.is_none() && sx1 <= x1 && sy1 <= y1 && sx2 >= x2 && sy2 >= y2
            })
            .collect();
        if exclude_elements_in_frames {
            let frames: Vec<&str> =
                within.iter().filter(|e| crate::frame::is_frame(e)).map(|e| e.id.as_str()).collect();
            within.retain(|e| e.frame_id.as_deref().is_none_or(|f| !frames.contains(&f)));
        }
        within.retain(|e| containing_frame(e).is_none_or(|frame| self.overlaps_frame(e, frame)));
        within
    }

    /// Live selected elements, in z-order.
    pub(crate) fn selected_elements(&self) -> Vec<&Element> {
        self.scene.elements.iter().filter(|e| !e.is_deleted && self.selection.contains(&e.id)).collect()
    }

    /// The transform handle of the current selection under `p`, if any (`resizeTest.ts`).
    pub fn handle_at(&self, p: Point, zoom: f64) -> Option<HandleKind> {
        let selected = self.selected_elements();
        match selected.len() {
            0 => None,
            1 => {
                let el = selected[0];
                if !show_bounding_box(&[el]) {
                    return None;
                }
                let handles = get_transform_handles(self, el, zoom, OMIT_DEFAULT);
                if let Some(kind) = handle_under(&handles.handles, p) {
                    return Some(kind);
                }
                // Resizing from the sides: the (padded) selection border is a handle, except for
                // lines with two points.
                if is_linear(el) && el.points.len() <= 2 {
                    return None;
                }
                let [x1, y1, x2, y2, cx, cy] = self.abs_coords(el);
                let spacing = if el.kind == "image" { 0.0 } else { SIDE_RESIZING_THRESHOLD / zoom };
                side_under(
                    [x1 - spacing, y1 - spacing, x2 + spacing, y2 + spacing],
                    Point::new(cx, cy),
                    el.angle,
                    p,
                    SIDE_RESIZING_THRESHOLD / zoom,
                )
            }
            _ => {
                let [x1, y1, x2, y2] = crate::bounds::common_bounds_array(self, &selected)?;
                let handles = handles_from_coords(
                    [x1, y1, x2, y2, (x1 + x2) / 2.0, (y1 + y2) / 2.0],
                    0.0,
                    zoom,
                    OMIT_DEFAULT,
                    4.0,
                    2.0,
                );
                if let Some(kind) = handle_under(&handles.handles, p) {
                    return Some(kind);
                }
                let spacing = SIDE_RESIZING_THRESHOLD / zoom;
                side_under(
                    [x1 - spacing, y1 - spacing, x2 + spacing, y2 + spacing],
                    Point::new((x1 + x2) / 2.0, (y1 + y2) / 2.0),
                    0.0,
                    p,
                    spacing,
                )
            }
        }
    }

    /// A point handle of the single selected line or arrow under `p`: `(element id, point index)`
    /// (`LinearElementEditor.getPointIndexUnderCursor`).
    pub fn linear_point_at(&self, p: Point, zoom: f64) -> Option<(String, usize)> {
        let selected = self.selected_elements();
        let [el] = selected.as_slice() else { return None };
        if !is_linear(el) || el.locked {
            return None;
        }
        let points = self.linear_points_global(el);
        points
            .iter()
            .enumerate()
            .rev()
            .find(|(_, q)| crate::math::distance(p, **q) * zoom < POINT_HANDLE_SIZE + 1.0)
            .map(|(i, _)| (el.id.clone(), i))
    }

    /// `getPointsGlobalCoordinates`: the points of a line in scene space (rotated).
    pub(crate) fn linear_points_global(&self, el: &Element) -> Vec<Point> {
        let [_, _, _, _, cx, cy] = self.abs_coords(el);
        let c = Point::new(cx, cy);
        el.points.iter().map(|p| rotate(Point::new(el.x + p[0], el.y + p[1]), c, el.angle)).collect()
    }

    /// Whether `p` is inside the common bounding box of a multi-selection
    /// (`isHittingCommonBoundingBoxOfSelectedElements`).
    pub fn hits_selection_box(&self, p: Point, zoom: f64) -> bool {
        let selected = self.selected_elements();
        if selected.len() < 2 {
            return false;
        }
        let threshold = COLLISION_THRESHOLD / zoom;
        crate::bounds::common_bounds_array(self, &selected).is_some_and(|[x1, y1, x2, y2]| {
            p.x > x1 - threshold && p.x < x2 + threshold && p.y > y1 - threshold && p.y < y2 + threshold
        })
    }

    /// The pointer-down / hover decision in Excalidraw's priority order: handles, line points,
    /// elements, the selection box. The element is `getElementAtPosition` without `preferSelected`,
    /// as `handleSelectionOnPointerDown` asks for it: the topmost one, even when a selected element
    /// below is hit too (through its selection box, say a selected frame's), so a click there picks
    /// the topmost one while a drag still moves the selection ([`Document::hits_selected_element`]).
    pub fn hover_target(&self, p: Point, zoom: f64) -> HoverTarget {
        if let Some(h) = self.handle_at(p, zoom) {
            return HoverTarget::Handle(h);
        }
        if let Some((element, index)) = self.linear_point_at(p, zoom) {
            return HoverTarget::LinearPoint { element, index };
        }
        if let Some(id) = self.element_at(p, zoom, false) {
            return HoverTarget::Element(id);
        }
        if self.hits_selection_box(p, zoom) {
            return HoverTarget::SelectionBox;
        }
        HoverTarget::Nothing
    }

    /// Ids of live elements the pointer touches while moving from `a` to `b`, for the eraser:
    /// `getElementsAtPosition` sampled along the segment every threshold, like `handleEraser`.
    pub fn elements_hit_by_segment(&self, a: Point, b: Point, zoom: f64) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let distance = crate::math::distance(a, b);
        let threshold = COLLISION_THRESHOLD / zoom;
        let mut at = 0.0;
        loop {
            let t = if distance == 0.0 { 0.0 } else { at / distance };
            let p = Point::new((1.0 - t) * a.x + t * b.x, (1.0 - t) * a.y + t * b.y);
            for e in self.elements_at_position(p, zoom) {
                if !out.contains(&e.id) {
                    out.push(e.id.clone());
                }
            }
            if at >= distance {
                break;
            }
            at = (at + threshold).min(distance);
        }
        out
    }

    /// The element an arrow end point dropped at `p` would bind to (`getHoveredElementForBinding`),
    /// for the highlight while dragging.
    pub fn binding_target_at(&self, p: Point, zoom: f64) -> Option<String> {
        self.hovered_element_for_binding(p, zoom)
    }
}

/// First handle whose (axis-aligned) rectangle contains `p`, rotation first like `resizeTest`.
fn handle_under(handles: &[crate::Handle], p: Point) -> Option<HandleKind> {
    let inside = |h: &crate::Handle| p.x >= h.x && p.x <= h.x + h.width && p.y >= h.y && p.y <= h.y + h.height;
    handles
        .iter()
        .find(|h| h.kind == HandleKind::Rotation && inside(h))
        .or_else(|| handles.iter().find(|h| h.kind != HandleKind::Rotation && inside(h)))
        .map(|h| h.kind)
}

/// `getSelectionBorders` + `pointOnLineSegment`: which side border of the (rotated) box is at `p`.
fn side_under(b: [f64; 4], center: Point, angle: f64, p: Point, threshold: f64) -> Option<HandleKind> {
    let [x1, y1, x2, y2] = b;
    let tl = rotate(Point::new(x1, y1), center, angle);
    let tr = rotate(Point::new(x2, y1), center, angle);
    let bl = rotate(Point::new(x1, y2), center, angle);
    let br = rotate(Point::new(x2, y2), center, angle);
    [(HandleKind::N, tl, tr), (HandleKind::E, tr, br), (HandleKind::S, br, bl), (HandleKind::W, bl, tl)]
        .into_iter()
        .find(|(_, a, b)| point_on_segment(p, *a, *b, threshold))
        .map(|(k, _, _)| k)
}
