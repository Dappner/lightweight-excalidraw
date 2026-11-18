//! Editing the points of lines and arrows.
//!
//! Ported from `linearElementEditor.ts` (`movePoints`, `_updatePoints`, `createPointAt`,
//! `pointFromAbsoluteCoords`, `_getShiftLockedDelta`) and `sizeHelpers.ts`
//! (`getLockedLinearCursorAlignSize`).

use crate::{Document, Element, Point, math::rotate};

/// `SHIFT_LOCKING_ANGLE`: 15 degrees.
pub(crate) const SHIFT_LOCKING_ANGLE: f64 = std::f64::consts::PI / 12.0;

/// `getSizeFromPoints`.
pub(crate) fn size_from_points(points: &[[f64; 2]]) -> (f64, f64) {
    let (a, b, c, d) = crate::bounds::points_bounds(points);
    (c - a, d - b)
}

/// Set the points of a linear element and its width/height like `mutateElement` does.
pub(crate) fn set_points(e: &mut Element, points: Vec<[f64; 2]>) {
    let (w, h) = size_from_points(&points);
    e.points = points;
    e.width = w;
    e.height = h;
}

/// `getLockedLinearCursorAlignSize`: the delta from `origin` to the cursor snapped to the nearest
/// 15 degree direction.
pub(crate) fn locked_align_size(origin: Point, x: f64, y: f64) -> (f64, f64) {
    let mut width = x - origin.x;
    let mut height = y - origin.y;
    let locked = (height / width).atan() / SHIFT_LOCKING_ANGLE;
    let locked = if locked.is_nan() { std::f64::consts::FRAC_PI_2 } else { locked.round() * SHIFT_LOCKING_ANGLE };
    if locked == 0.0 {
        height = 0.0;
    } else if (locked - std::f64::consts::FRAC_PI_2).abs() < 1e-12 {
        width = 0.0;
    } else {
        let a1 = locked.tan();
        let b1 = -1.0;
        let c1 = origin.y - a1 * origin.x;
        let a2 = -1.0 / a1;
        let b2 = -1.0;
        let c2 = y - a2 * x;
        let ix = (b1 * c2 - b2 * c1) / (a1 * b2 - a2 * b1);
        let iy = (c1 * a2 - c2 * a1) / (a1 * b2 - a2 * b1);
        width = ix - origin.x;
        height = iy - origin.y;
    }
    (width, height)
}

impl Document {
    /// `getPointAtIndexGlobalCoordinates`: scene position of point `index` (negative from the end).
    pub(crate) fn linear_point_global(&self, el: &Element, index: isize) -> Point {
        let i = if index < 0 { el.points.len() as isize + index } else { index };
        let [_, _, _, _, cx, cy] = self.abs_coords(el);
        let c = Point::new(cx, cy);
        match usize::try_from(i).ok().and_then(|i| el.points.get(i)) {
            Some(p) => rotate(Point::new(el.x + p[0], el.y + p[1]), c, el.angle),
            None => rotate(Point::new(el.x, el.y), c, el.angle),
        }
    }

    /// `createPointAt`: the element-local point for a scene position.
    pub(crate) fn create_point_at(&self, el: &Element, scene: Point) -> [f64; 2] {
        let [_, _, _, _, cx, cy] = self.abs_coords(el);
        let r = rotate(scene, Point::new(cx, cy), -el.angle);
        [r.x - el.x, r.y - el.y]
    }

    /// `pointFromAbsoluteCoords`.
    pub(crate) fn point_from_absolute(&self, el: &Element, scene: Point) -> [f64; 2] {
        self.create_point_at(el, scene)
    }

    /// `_getShiftLockedDelta`: with Shift held, the dragged point is snapped to 15 degree steps
    /// from the neighbouring point `reference` (element-local). Returns the new local point.
    pub(crate) fn shift_locked_point(&self, el: &Element, reference: [f64; 2], pointer: Point) -> [f64; 2] {
        let [_, _, _, _, cx, cy] = self.abs_coords(el);
        let reference_global =
            rotate(Point::new(el.x + reference[0], el.y + reference[1]), Point::new(cx, cy), el.angle);
        let (w, h) = locked_align_size(reference_global, pointer.x, pointer.y);
        let d = rotate(Point::new(w, h), Point::default(), -el.angle);
        [d.x + reference[0], d.y + reference[1]]
    }

    /// `LinearElementEditor.movePoints` for non-elbow elements: move the given points (local
    /// coordinates) and keep point 0 at `(0, 0)` by moving `x`/`y` instead. `binding_updates`
    /// carries binding changes applied in the same mutation.
    pub(crate) fn move_points(
        &mut self,
        id: &str,
        targets: &[(usize, [f64; 2])],
        bindings: (Option<Option<crate::Binding>>, Option<Option<crate::Binding>>),
    ) {
        let Some(el) = self.element(id).cloned() else { return };
        if el.points.is_empty() {
            return;
        }
        let [dx, dy] = targets.iter().find(|(i, _)| *i == 0).map_or([0.0, 0.0], |(_, p)| *p);
        let (offset_x, offset_y) = (dx - el.points[0][0], dy - el.points[0][1]);
        let next: Vec<[f64; 2]> = el
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let cur = targets.iter().find(|(t, _)| *t == i).map_or(*p, |(_, q)| *q);
                [cur[0] - offset_x, cur[1] - offset_y]
            })
            .collect();
        // Shift x/y by the change of the curve's centre, rotated, like `_updatePoints`.
        let prev_bounds = self.linear_geometry(&el).bounds.unwrap_or_else(|| {
            let (a, b, c, d) = crate::bounds::points_bounds(&el.points);
            [a, b, c, d]
        });
        let mut probe = el.clone();
        probe.points = next.clone();
        let next_bounds = excalidraw_render::linear_geometry(&probe).bounds.unwrap_or_else(|| {
            let (a, b, c, d) = crate::bounds::points_bounds(&next);
            [a, b, c, d]
        });
        let (prev_cx, prev_cy) = ((prev_bounds[0] + prev_bounds[2]) / 2.0, (prev_bounds[1] + prev_bounds[3]) / 2.0);
        let (next_cx, next_cy) = ((next_bounds[0] + next_bounds[2]) / 2.0, (next_bounds[1] + next_bounds[3]) / 2.0);
        let rotated =
            rotate(Point::new(offset_x, offset_y), Point::new(prev_cx - next_cx, prev_cy - next_cy), el.angle);
        self.update(id, |e| {
            if let Some(b) = bindings.0.clone() {
                e.start_binding = b;
            }
            if let Some(b) = bindings.1.clone() {
                e.end_binding = b;
            }
            set_points(e, next);
            e.x = el.x + rotated.x;
            e.y = el.y + rotated.y;
        });
    }
}
