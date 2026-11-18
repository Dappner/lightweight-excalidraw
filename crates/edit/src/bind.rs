//! Arrow bindings: arrows bound to shapes follow them, and an arrow end dropped on a shape binds.
//!
//! Ported from `binding.ts` (0.18.1: `bindOrUnbindLinearElement`, `bindLinearElement`,
//! `getHoveredElementForBinding`, `bindingBorderTest`, `maxBindingGap`, `updateBoundElements`,
//! `updateBoundPoint`, `calculateFocusAndGap`, `determineFocusDistance`, `determineFocusPoint`),
//! `distance.ts` and `collision.ts` (`intersectElementWithLineSegment`).
//!
//! Differences: elbow arrows are not re-routed (they stay as they are), and the outline used for
//! the gap and the intersections ignores the rounding of corners.

use crate::{
    Binding, BoundElement, Document, Element, Point,
    bounds::is_linear,
    math::{Ellipse, distance, distance_to_ellipse, distance_to_segment, rotate},
};

/// `BINDING_HIGHLIGHT_THICKNESS` and `BINDING_HIGHLIGHT_OFFSET`.
const HIGHLIGHT_THICKNESS: f64 = 10.0;
const HIGHLIGHT_OFFSET: f64 = 4.0;

/// `isBindableElement`.
pub(crate) fn is_bindable(el: &Element) -> bool {
    matches!(
        el.kind.as_str(),
        "rectangle" | "diamond" | "ellipse" | "image" | "iframe" | "embeddable" | "frame" | "magicframe"
    ) || (el.kind == "text" && el.container_id.is_none())
}

/// `maxBindingGap`.
pub(crate) fn max_binding_gap(el: &Element, width: f64, height: f64, zoom: f64) -> f64 {
    let zoom_value = if zoom < 1.0 { zoom } else { 1.0 };
    let ratio = if el.kind == "diamond" { 1.0 / 2.0_f64.sqrt() } else { 1.0 };
    let smaller = ratio * width.min(height);
    16.0_f64.max((0.25 * smaller).min(32.0)).max(HIGHLIGHT_THICKNESS / zoom_value + HIGHLIGHT_OFFSET)
}

fn is_transparent(color: &str) -> bool {
    (color.len() == 5 && color.ends_with('0')) || (color.len() == 9 && color.ends_with("00")) || color == "transparent"
}

/// `isBindingFallthroughEnabled`.
fn fallthrough_enabled(el: &Element) -> bool {
    el.fill_style != "solid" || is_transparent(&el.background_color)
}

type Cross = f64;
fn cross(a: Point, b: Point) -> Cross {
    a.x * b.y - a.y * b.x
}
fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}
fn add(a: Point, b: Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y)
}
fn scale(a: Point, s: f64) -> Point {
    Point::new(a.x * s, a.y * s)
}
fn normalize(a: Point) -> Point {
    let m = a.x.hypot(a.y);
    if m == 0.0 { Point::default() } else { Point::new(a.x / m, a.y / m) }
}

/// `lineSegmentIntersectionPoints`: where the segments cross, with Excalidraw's tolerance.
fn segment_intersection(l: (Point, Point), s: (Point, Point)) -> Option<Point> {
    const PRECISION: f64 = 10e-5;
    let (a1, a2) = (l.1.y - l.0.y, l.0.x - l.1.x);
    let (b1, b2) = (s.1.y - s.0.y, s.0.x - s.1.x);
    let d = a1 * b2 - b1 * a2;
    if d == 0.0 {
        return None;
    }
    let c1 = a1 * l.0.x + a2 * l.0.y;
    let c2 = b1 * s.0.x + b2 * s.0.y;
    let p = Point::new((c1 * b2 - c2 * a2) / d, (a1 * c2 - b1 * c1) / d);
    let on = |seg: (Point, Point)| {
        let dist = distance_to_segment(p, seg.0, seg.1);
        dist == 0.0 || dist < PRECISION
    };
    (on(s) && on(l)).then_some(p)
}

impl Document {
    fn center_of(el: &Element) -> Point {
        Point::new(el.x + el.width / 2.0, el.y + el.height / 2.0)
    }

    /// `bindingBorderTest`: is `p` within the binding gap of the element's outline (or, with
    /// `full_shape`, inside its box)?
    pub(crate) fn binding_border_test(&self, el: &Element, p: Point, zoom: f64, full_shape: bool) -> bool {
        let threshold = max_binding_gap(el, el.width, el.height, zoom);
        let shape = self.element_shape(el);
        let on = match &shape {
            crate::hit::Shape::Polygon(poly) => crate::math::point_on_polygon(p, poly, threshold),
            crate::hit::Shape::Ellipse(e) => crate::math::point_on_ellipse(p, e, threshold),
            _ => false,
        };
        on || (full_shape && crate::math::polygon_includes(p, &self.box_polygon_axis(el)))
    }

    /// `aabbForElement`: the rotated rectangle (the element's box).
    fn box_polygon_axis(&self, el: &Element) -> Vec<Point> {
        let c = Self::center_of(el);
        [(el.x, el.y), (el.x + el.width, el.y), (el.x + el.width, el.y + el.height), (el.x, el.y + el.height)]
            .into_iter()
            .map(|(x, y)| rotate(Point::new(x, y), c, el.angle))
            .collect()
    }

    /// `getHoveredElementForBinding`: the topmost bindable element whose outline is within the
    /// binding gap of `p`.
    pub(crate) fn hovered_element_for_binding(&self, p: Point, zoom: f64) -> Option<String> {
        self.scene
            .elements
            .iter()
            .rev()
            .filter(|e| !e.is_deleted && is_bindable(e))
            .find(|e| {
                let full = !fallthrough_enabled(e) && !matches!(e.kind.as_str(), "frame" | "magicframe");
                self.binding_border_test(e, p, zoom, full)
            })
            .map(|e| e.id.clone())
    }

    /// `distanceToBindableElement`: distance from `p` to the element's outline.
    fn distance_to_bindable(&self, el: &Element, p: Point) -> f64 {
        let c = Self::center_of(el);
        let q = rotate(p, c, -el.angle);
        match el.kind.as_str() {
            "ellipse" => distance_to_ellipse(
                q,
                &Ellipse { center: c, angle: 0.0, half_width: el.width / 2.0, half_height: el.height / 2.0 },
            ),
            "diamond" => {
                let pts = diamond_corners(el);
                polygon_distance(q, &pts)
            }
            _ => {
                let pts = rect_corners(el, 0.0);
                polygon_distance(q, &pts)
            }
        }
    }

    /// `intersectElementWithLineSegment` with an outward `offset`.
    fn intersect_with_segment(&self, el: &Element, a: Point, b: Point, offset: f64) -> Vec<Point> {
        let c = Self::center_of(el);
        let (ra, rb) = (rotate(a, c, -el.angle), rotate(b, c, -el.angle));
        let mut out: Vec<Point> = match el.kind.as_str() {
            "ellipse" => ellipse_line_intersections(c, el.width / 2.0 + offset, el.height / 2.0 + offset, ra, rb),
            "diamond" => polygon_segment_intersections(&offset_polygon(&diamond_corners(el), offset), ra, rb),
            _ => polygon_segment_intersections(&rect_corners(el, offset), ra, rb),
        };
        out = out.into_iter().map(|p| rotate(p, c, el.angle)).collect();
        let mut dedup: Vec<Point> = Vec::new();
        for p in out {
            if !dedup.iter().any(|q| distance(p, *q) < 1e-6) {
                dedup.push(p);
            }
        }
        dedup
    }

    /// `determineFocusDistance`: the signed ratio (-1 to 1) describing which "focus line" the
    /// arrow segment `a`-`b` lies on.
    fn focus_distance(&self, el: &Element, a: Point, b: Point) -> f64 {
        let center = Self::center_of(el);
        if a == b {
            return 0.0;
        }
        let (ra, rb) = (rotate(a, center, -el.angle), rotate(b, center, -el.angle));
        let sign = -cross(sub(rb, a), sub(rb, center)).signum_js();
        let len = (el.width * 2.0).max(el.height * 2.0);
        let interceptor = (rb, add(rb, scale(normalize(sub(rb, ra)), len)));
        let (x, y, w, h) = (el.x, el.y, el.width, el.height);
        let diamond = el.kind == "diamond";
        let axes: [(Point, Point); 2] = if diamond {
            [
                (Point::new(x + w / 2.0, y), Point::new(x + w / 2.0, y + h)),
                (Point::new(x, y + h / 2.0), Point::new(x + w, y + h / 2.0)),
            ]
        } else {
            [(Point::new(x, y), Point::new(x + w, y + h)), (Point::new(x + w, y), Point::new(x, y + h))]
        };
        let interceptees: [(Point, Point); 2] = if diamond {
            [
                (Point::new(x + w / 2.0, y - h), Point::new(x + w / 2.0, y + h * 2.0)),
                (Point::new(x - w, y + h / 2.0), Point::new(x + w * 2.0, y + h / 2.0)),
            ]
        } else {
            [
                (Point::new(x - w, y - h), Point::new(x + w * 2.0, y + h * 2.0)),
                (Point::new(x + w * 2.0, y - h), Point::new(x - w, y + h * 2.0)),
            ]
        };
        let mut hits: Vec<Point> = interceptees.iter().filter_map(|s| segment_intersection(interceptor, *s)).collect();
        hits.sort_by(|g, h| {
            let (dg, dh) = (dist_sq(*g, rb), dist_sq(*h, rb));
            dg.partial_cmp(&dh).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut ratios: Vec<f64> = hits
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                let denom = if diamond {
                    distance(axes[idx].0, axes[idx].1) / 2.0
                } else {
                    (el.width.powi(2) + el.height.powi(2)).sqrt() / 2.0
                };
                sign * distance(center, *p) / denom
            })
            .collect();
        ratios.sort_by(|g, h| g.abs().partial_cmp(&h.abs()).unwrap_or(std::cmp::Ordering::Equal));
        ratios.first().copied().unwrap_or(0.0)
    }

    /// `determineFocusPoint`.
    fn focus_point(&self, el: &Element, focus: f64, adjacent: Point) -> Point {
        let center = Self::center_of(el);
        if focus == 0.0 {
            return center;
        }
        let (x, y, w, h) = (el.x, el.y, el.width, el.height);
        let base: [Point; 4] = if el.kind == "diamond" {
            [
                Point::new(x, y + h / 2.0),
                Point::new(x + w / 2.0, y),
                Point::new(x + w, y + h / 2.0),
                Point::new(x + w / 2.0, y + h),
            ]
        } else {
            [Point::new(x, y), Point::new(x + w, y), Point::new(x + w, y + h), Point::new(x, y + h)]
        };
        let c: Vec<Point> = base
            .iter()
            .map(|p| add(center, scale(sub(*p, center), focus.abs())))
            .map(|p| rotate(p, center, el.angle))
            .collect();
        let side = |i: usize, j: usize| cross(sub(adjacent, c[i]), sub(c[j], c[i]));
        let selected = [
            side(0, 1) > 0.0 && if focus > 0.0 { side(1, 2) < 0.0 } else { side(3, 0) < 0.0 },
            side(1, 2) > 0.0 && if focus > 0.0 { side(2, 3) < 0.0 } else { side(0, 1) < 0.0 },
            side(2, 3) > 0.0 && if focus > 0.0 { side(3, 0) < 0.0 } else { side(1, 2) < 0.0 },
            side(3, 0) > 0.0 && if focus > 0.0 { side(0, 1) < 0.0 } else { side(2, 3) < 0.0 },
        ];
        if selected[0] {
            if focus > 0.0 { c[1] } else { c[0] }
        } else if selected[1] {
            if focus > 0.0 { c[2] } else { c[1] }
        } else if selected[2] {
            if focus > 0.0 { c[3] } else { c[2] }
        } else if focus > 0.0 {
            c[0]
        } else {
            c[3]
        }
    }

    /// `calculateFocusAndGap`.
    fn focus_and_gap(&self, arrow: &Element, hovered: &Element, start: bool) -> (f64, f64) {
        let direction: isize = if start { -1 } else { 1 };
        let edge_index = if start { 0 } else { arrow.points.len() as isize - 1 };
        let adjacent_index = edge_index - direction;
        let edge = self.linear_point_global(arrow, edge_index);
        let adjacent = self.linear_point_global(arrow, adjacent_index);
        (self.focus_distance(hovered, adjacent, edge), self.distance_to_bindable(hovered, edge).max(1.0))
    }

    /// `bindLinearElement`: bind an end of the arrow to `hovered`.
    pub(crate) fn bind_linear_element(&mut self, arrow_id: &str, hovered_id: &str, start: bool) {
        let (Some(arrow), Some(hovered)) = (self.element(arrow_id).cloned(), self.element(hovered_id).cloned()) else {
            return;
        };
        if arrow.kind != "arrow" {
            return;
        }
        let (focus, mut gap) = self.focus_and_gap(&arrow, &hovered, start);
        // `normalizePointBinding`
        if gap > max_binding_gap(&hovered, hovered.width, hovered.height, 1.0) {
            gap = HIGHLIGHT_THICKNESS + HIGHLIGHT_OFFSET;
        }
        let binding = Binding { element_id: hovered_id.to_string(), focus, gap, fixed_point: None };
        self.update(arrow_id, |e| {
            if start {
                e.start_binding = Some(binding);
            } else {
                e.end_binding = Some(binding);
            }
        });
        let already = hovered.bound_elements.as_ref().is_some_and(|b| b.iter().any(|b| b.id == arrow_id));
        if !already {
            let entry = BoundElement { id: arrow_id.to_string(), kind: "arrow".into() };
            self.update(hovered_id, |e| e.bound_elements.get_or_insert_with(Vec::new).push(entry));
        }
    }

    /// `unbindLinearElement`: returns the id of the element it was bound to.
    fn unbind_linear_element(&mut self, arrow_id: &str, start: bool) -> Option<String> {
        let arrow = self.element(arrow_id)?;
        let binding = if start { arrow.start_binding.clone() } else { arrow.end_binding.clone() }?;
        self.update(arrow_id, |e| {
            if start {
                e.start_binding = None;
            } else {
                e.end_binding = None;
            }
        });
        Some(binding.element_id)
    }

    /// Remove `arrow_id` from the `boundElements` of `element_id`.
    fn remove_bound_arrow(&mut self, element_id: &str, arrow_id: &str) {
        let has = self.element(element_id).is_some_and(|e| {
            e.bound_elements.as_ref().is_some_and(|b| b.iter().any(|b| b.kind == "arrow" && b.id == arrow_id))
        });
        if has {
            self.update(element_id, |e| {
                if let Some(b) = e.bound_elements.as_mut() {
                    b.retain(|b| !(b.kind == "arrow" && b.id == arrow_id));
                }
            });
        }
    }

    /// `bindOrUnbindLinearElement`: `Some(Some(id))` binds the end to that element, `Some(None)`
    /// unbinds it, `None` keeps it.
    pub(crate) fn bind_or_unbind_linear_element(
        &mut self,
        arrow_id: &str,
        start: Option<Option<String>>,
        end: Option<Option<String>>,
    ) {
        let mut bound_to: Vec<String> = Vec::new();
        let mut unbound_from: Vec<String> = Vec::new();
        for (is_start, target, other) in [(true, &start, &end), (false, &end, &start)] {
            let Some(target) = target else { continue };
            match target {
                None => {
                    if let Some(id) = self.unbind_linear_element(arrow_id, is_start) {
                        unbound_from.push(id);
                    }
                }
                Some(id) => {
                    let Some(arrow) = self.element(arrow_id) else { return };
                    let simple = arrow.points.len() < 3;
                    let allowed = if !simple {
                        true
                    } else {
                        match other {
                            // The other end is being unbound.
                            Some(None) => true,
                            // Keep: refuse to bind both ends of a simple arrow to the same shape.
                            None => {
                                let other_binding = if is_start { &arrow.end_binding } else { &arrow.start_binding };
                                other_binding.as_ref().map(|b| b.element_id.as_str()) != Some(id.as_str())
                            }
                            // Both ends rebind: start wins.
                            Some(Some(other_id)) => is_start || other_id != id,
                        }
                    };
                    if allowed {
                        self.bind_linear_element(arrow_id, id, is_start);
                        bound_to.push(id.clone());
                    }
                }
            }
        }
        for id in unbound_from {
            if !bound_to.contains(&id) {
                self.remove_bound_arrow(&id, arrow_id);
            }
        }
    }

    /// `updateBoundPoint`: where the end of the arrow should be so it stays glued to `bindable`.
    fn updated_bound_point(
        &self,
        arrow: &Element,
        start: bool,
        binding: &Binding,
        bindable: &Element,
    ) -> Option<[f64; 2]> {
        if binding.element_id != bindable.id && arrow.points.len() > 2 {
            return None;
        }
        let direction: isize = if start { -1 } else { 1 };
        let edge_index = if start { 0 } else { arrow.points.len() as isize - 1 };
        let adjacent = self.linear_point_global(arrow, edge_index - direction);
        let focus_point = self.focus_point(bindable, binding.focus, adjacent);
        let new_edge = if binding.gap == 0.0 {
            focus_point
        } else {
            let edge = self.linear_point_global(arrow, edge_index);
            let center = Self::center_of(bindable);
            let interceptor_length =
                distance(adjacent, edge) + distance(adjacent, center) + bindable.width.max(bindable.height) * 2.0;
            let end = add(adjacent, scale(normalize(sub(focus_point, adjacent)), interceptor_length));
            let mut hits = self.intersect_with_segment(bindable, adjacent, end, binding.gap);
            hits.sort_by(|g, h| {
                dist_sq(*g, adjacent).partial_cmp(&dist_sq(*h, adjacent)).unwrap_or(std::cmp::Ordering::Equal)
            });
            match hits.len() {
                0 => edge,
                1 => focus_point,
                _ => hits[0],
            }
        };
        Some(self.point_from_absolute(arrow, new_edge))
    }

    /// `updateBoundElements`: after `changed` moved, resized or rotated, re-aim the arrows bound
    /// to it. `new_size` is the size the element is about to get (the gap scales with it);
    /// `simultaneously_updated` are elements moved in the same gesture (arrows among them only
    /// get their binding updated, their points move with them).
    pub(crate) fn update_bound_elements(
        &mut self,
        changed_id: &str,
        new_size: Option<(f64, f64)>,
        simultaneously_updated: &[String],
    ) {
        let Some(changed) = self.element(changed_id).cloned() else { return };
        if !is_bindable(&changed) {
            return;
        }
        let arrow_ids: Vec<String> =
            changed.bound_elements.iter().flatten().filter(|b| b.kind == "arrow").map(|b| b.id.clone()).collect();
        for arrow_id in arrow_ids {
            let Some(arrow) = self.element(&arrow_id).cloned() else { continue };
            if !is_linear(&arrow) || arrow.is_deleted {
                continue;
            }
            let needs = arrow.start_binding.as_ref().is_some_and(|b| b.element_id == changed.id)
                || arrow.end_binding.as_ref().is_some_and(|b| b.element_id == changed.id);
            if !needs {
                continue;
            }
            let start_el = arrow.start_binding.as_ref().and_then(|b| self.element(&b.element_id)).cloned();
            let end_el = arrow.end_binding.as_ref().and_then(|b| self.element(&b.element_id)).cloned();
            let bounds_intersect = match (&start_el, &end_el) {
                (Some(s), Some(e)) => {
                    let (a, b) = (self.element_bounds(s), self.element_bounds(e));
                    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
                }
                _ => false,
            };
            let scaled = |b: &Option<Binding>| -> Option<Binding> {
                let b = b.as_ref()?;
                let Some((nw, nh)) = new_size else { return Some(b.clone()) };
                let gap = 1.0_f64.max(
                    max_binding_gap(&changed, nw, nh, 1.0)
                        .min(b.gap * if nw < nh { nw / changed.width } else { nh / changed.height }),
                );
                Some(Binding { gap, ..b.clone() })
            };
            let (start_binding, end_binding) = (scaled(&arrow.start_binding), scaled(&arrow.end_binding));
            if simultaneously_updated.contains(&arrow_id) {
                self.update(&arrow_id, |e| {
                    e.start_binding = start_binding;
                    e.end_binding = end_binding;
                });
                continue;
            }
            // Elbow arrows are not re-routed.
            if arrow.elbowed {
                continue;
            }
            let mut updates: Vec<(usize, [f64; 2])> = Vec::new();
            for (is_start, binding, bindable) in [(true, &start_binding, &start_el), (false, &end_binding, &end_el)] {
                let (Some(binding), Some(bindable)) = (binding, bindable) else { continue };
                let other = if is_start { &arrow.end_binding } else { &arrow.start_binding };
                let applies = changed.id == binding.element_id
                    || (other.as_ref().is_some_and(|o| o.element_id == changed.id) && !bounds_intersect);
                if !applies {
                    continue;
                }
                // Use the changed element's current (pre-resize) state only through the bindable lookup
                // done by id, so a resize in progress is seen in its new geometry.
                let bindable = if bindable.id == changed.id { changed.clone() } else { bindable.clone() };
                if let Some(p) = self.updated_bound_point(&arrow, is_start, binding, &bindable) {
                    updates.push((if is_start { 0 } else { arrow.points.len() - 1 }, p));
                }
            }
            let own_start = if changed.id == arrow.start_binding.as_ref().map_or("", |b| b.element_id.as_str()) {
                Some(start_binding.clone())
            } else {
                None
            };
            let own_end = if changed.id == arrow.end_binding.as_ref().map_or("", |b| b.element_id.as_str()) {
                Some(end_binding.clone())
            } else {
                None
            };
            self.move_points(&arrow_id, &updates, (own_start, own_end));
            self.redraw_arrow_label(&arrow_id);
        }
    }
}

trait SignumJs {
    fn signum_js(self) -> f64;
}
impl SignumJs for f64 {
    /// `Math.sign`: 0 stays 0.
    fn signum_js(self) -> f64 {
        if self > 0.0 {
            1.0
        } else if self < 0.0 {
            -1.0
        } else {
            0.0
        }
    }
}

fn dist_sq(a: Point, b: Point) -> f64 {
    (a.x - b.x).powi(2) + (a.y - b.y).powi(2)
}

/// Corners of the unrotated box grown by `offset` (rectangle-like elements).
fn rect_corners(el: &Element, offset: f64) -> Vec<Point> {
    let (x1, y1, x2, y2) = (el.x - offset, el.y - offset, el.x + el.width + offset, el.y + el.height + offset);
    vec![Point::new(x1, y1), Point::new(x2, y1), Point::new(x2, y2), Point::new(x1, y2)]
}

/// Tips of the unrotated diamond.
fn diamond_corners(el: &Element) -> Vec<Point> {
    let (x, y, w, h) = (el.x, el.y, el.width, el.height);
    vec![
        Point::new(x + w / 2.0, y),
        Point::new(x + w, y + h / 2.0),
        Point::new(x + w / 2.0, y + h),
        Point::new(x, y + h / 2.0),
    ]
}

fn polygon_distance(p: Point, poly: &[Point]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| distance_to_segment(p, poly[i], poly[(i + 1) % n])).fold(f64::INFINITY, f64::min)
}

/// A convex polygon grown outward by `offset` (each edge moved along its normal, corners mitred).
fn offset_polygon(poly: &[Point], offset: f64) -> Vec<Point> {
    if offset == 0.0 {
        return poly.to_vec();
    }
    let n = poly.len();
    // Orientation: positive area means the winding matches the screen's clockwise order.
    let area: f64 = (0..n).map(|i| cross(poly[i], poly[(i + 1) % n])).sum();
    let outward = if area > 0.0 { 1.0 } else { -1.0 };
    let lines: Vec<(Point, Point)> = (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let d = normalize(sub(b, a));
            let normal = Point::new(d.y * outward, -d.x * outward);
            let shift = scale(normal, offset);
            (add(a, shift), add(b, shift))
        })
        .collect();
    (0..n)
        .map(|i| {
            let prev = lines[(i + n - 1) % n];
            let next = lines[i];
            infinite_line_intersection(prev, next).unwrap_or(next.0)
        })
        .collect()
}

fn infinite_line_intersection(a: (Point, Point), b: (Point, Point)) -> Option<Point> {
    let (a1, a2) = (a.1.y - a.0.y, a.0.x - a.1.x);
    let (b1, b2) = (b.1.y - b.0.y, b.0.x - b.1.x);
    let d = a1 * b2 - b1 * a2;
    if d == 0.0 {
        return None;
    }
    let c1 = a1 * a.0.x + a2 * a.0.y;
    let c2 = b1 * b.0.x + b2 * b.0.y;
    Some(Point::new((c1 * b2 - c2 * a2) / d, (a1 * c2 - b1 * c1) / d))
}

fn polygon_segment_intersections(poly: &[Point], a: Point, b: Point) -> Vec<Point> {
    let n = poly.len();
    (0..n).filter_map(|i| segment_intersection((a, b), (poly[i], poly[(i + 1) % n]))).collect()
}

/// `ellipseLineIntersectionPoints`: both crossings of the infinite line `a`-`b` with the ellipse.
fn ellipse_line_intersections(center: Point, hw: f64, hh: f64, a: Point, b: Point) -> Vec<Point> {
    let (x1, y1) = (a.x - center.x, a.y - center.y);
    let (x2, y2) = (b.x - center.x, b.y - center.y);
    let qa = (x2 - x1).powi(2) / hw.powi(2) + (y2 - y1).powi(2) / hh.powi(2);
    let qb = 2.0 * (x1 * (x2 - x1) / hw.powi(2) + y1 * (y2 - y1) / hh.powi(2));
    let qc = x1.powi(2) / hw.powi(2) + y1.powi(2) / hh.powi(2) - 1.0;
    let disc = (qb * qb - 4.0 * qa * qc).sqrt();
    let candidates: Vec<Point> = [(-qb + disc) / (2.0 * qa), (-qb - disc) / (2.0 * qa)]
        .into_iter()
        .map(|t| Point::new(x1 + t * (x2 - x1) + center.x, y1 + t * (y2 - y1) + center.y))
        .filter(|p| !p.x.is_nan() && !p.y.is_nan())
        .collect();
    if candidates.len() == 2 && distance(candidates[0], candidates[1]) < 1e-6 {
        vec![candidates[0]]
    } else {
        candidates
    }
}

impl Document {
    /// The element at an arrow end's position that it would (re)bind to
    /// (`getElligibleElementForBindingElement`).
    fn eligible_element_for_end(&self, arrow: &Element, start: bool, zoom: f64) -> Option<String> {
        let p = self.linear_point_global(arrow, if start { 0 } else { -1 });
        self.hovered_element_for_binding(p, zoom)
    }

    /// Whether the arrow's end is still within the binding gap of the shape it is bound to
    /// (`getOriginalBindingIfStillCloseOfLinearElementEdge`).
    fn still_close_to_binding(&self, arrow: &Element, start: bool, zoom: f64) -> bool {
        let binding = if start { &arrow.start_binding } else { &arrow.end_binding };
        let Some(el) = binding.as_ref().and_then(|b| self.element(&b.element_id)) else { return false };
        let p = self.linear_point_global(arrow, if start { 0 } else { -1 });
        is_bindable(el) && !el.is_deleted && self.binding_border_test(el, p, zoom, false)
    }

    /// `bindOrUnbindLinearElements` for a whole arrow or its inner joints dragged
    /// (`getBindingStrategyForDraggingArrowOrJoints`).
    pub(crate) fn rebind_after_arrow_moved(&mut self, arrow_id: &str, zoom: f64, binding_enabled: bool) {
        let Some(arrow) = self.element(arrow_id).cloned() else { return };
        if arrow.kind != "arrow" || arrow.elbowed {
            return;
        }
        let strategy = |close: bool, start: bool| -> Option<String> {
            if close && binding_enabled { self.eligible_element_for_end(&arrow, start, zoom) } else { None }
        };
        let start = strategy(self.still_close_to_binding(&arrow, true, zoom), true);
        let end = strategy(self.still_close_to_binding(&arrow, false, zoom), false);
        self.bind_or_unbind_linear_element(arrow_id, Some(start), Some(end));
    }

    /// `getBindingStrategyForDraggingArrowEndpoints`: after dragging the start and/or end point.
    pub(crate) fn rebind_after_endpoint_drag(
        &mut self,
        arrow_id: &str,
        start_dragged: bool,
        end_dragged: bool,
        zoom: f64,
        binding_enabled: bool,
    ) {
        let Some(arrow) = self.element(arrow_id).cloned() else { return };
        if arrow.kind != "arrow" {
            return;
        }
        let strategy = |dragged: bool, start: bool| -> Option<String> {
            if dragged && !binding_enabled { None } else { self.eligible_element_for_end(&arrow, start, zoom) }
        };
        let start = strategy(start_dragged, true);
        let end = strategy(end_dragged, false);
        // Elbow arrows keep a binding they have.
        if arrow.elbowed {
            return;
        }
        self.bind_or_unbind_linear_element(arrow_id, Some(start), Some(end));
    }

    /// Bind the end of a freshly drawn arrow to the shape it was dropped on (`maybeBindLinearElement`).
    pub(crate) fn bind_new_arrow(
        &mut self,
        arrow_id: &str,
        start_target: Option<String>,
        zoom: f64,
        binding_enabled: bool,
    ) {
        let Some(arrow) = self.element(arrow_id).cloned() else { return };
        if arrow.kind != "arrow" {
            return;
        }
        if let Some(start) = start_target
            && binding_enabled
        {
            self.bind_linear_element(arrow_id, &start, true);
        }
        let end = binding_enabled.then(|| self.eligible_element_for_end(&arrow, false, zoom)).flatten();
        if let Some(end) = end {
            let already_on_other_edge = arrow.points.len() < 3
                && self.element(arrow_id).and_then(|a| a.start_binding.as_ref()).is_some_and(|b| b.element_id == end);
            if !already_on_other_edge {
                self.bind_linear_element(arrow_id, &end, false);
            }
        }
    }
}
