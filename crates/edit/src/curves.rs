//! Rounded outlines and bezier math used by binding: ports of `deconstructRectanguloidElement` and
//! `deconstructDiamondElement` (`element/utils.ts`) and `curveIntersectLineSegment`,
//! `curveClosestPoint`, `curvePointDistance` (`math/curve.ts`), which Excalidraw 0.18.1 uses for
//! the gap between an arrow and the shape it is bound to.

use excalidraw_render::Element;

use crate::{Point, math::distance};

pub(crate) type Curve = [Point; 4];
pub(crate) type Segment = (Point, Point);

fn add(a: Point, b: Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y)
}

fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}

/// `vectorScale(vectorNormalize(v), s)`.
fn unit_scaled(v: Point, s: f64) -> Point {
    let m = v.x.hypot(v.y);
    if m == 0.0 { Point::default() } else { Point::new(v.x / m * s, v.y / m * s) }
}

/// `getDiamondPoints`: top, right, bottom, left (element-local).
pub(crate) fn diamond_points(el: &Element) -> [Point; 4] {
    let top_x = (el.width / 2.0).floor() + 1.0;
    let right_y = (el.height / 2.0).floor() + 1.0;
    [Point::new(top_x, 0.0), Point::new(el.width, right_y), Point::new(top_x, el.height), Point::new(0.0, right_y)]
}

/// `deconstructRectanguloidElement`: the four sides and (for rounded rectangles) four corner
/// curves of an unrotated rectangle-like element, pushed outwards by `offset`.
pub(crate) fn deconstruct_rectanguloid(el: &Element, offset: f64) -> (Vec<Segment>, Vec<Curve>) {
    let radius = excalidraw_render::corner_radius(el.width.min(el.height), el);
    let p = Point::new;
    if radius <= 0.0 {
        let (x1, y1, x2, y2) = (el.x - offset, el.y - offset, el.x + el.width + offset, el.y + el.height + offset);
        return (
            vec![(p(x1, y1), p(x2, y1)), (p(x2, y1), p(x2, y2)), (p(x1, y2), p(x2, y2)), (p(x1, y2), p(x1, y1))],
            Vec::new(),
        );
    }
    let center = p(el.x + el.width / 2.0, el.y + el.height / 2.0);
    let (x1, y1, x2, y2) = (el.x, el.y, el.x + el.width, el.y + el.height);
    let top = (p(x1 + radius, y1), p(x2 - radius, y1));
    let right = (p(x2, y1 + radius), p(x2, y2 - radius));
    let bottom = (p(x1 + radius, y2), p(x2 - radius, y2));
    let left = (p(x1, y2 - radius), p(x1, y1 + radius));
    let off = |dx: f64, dy: f64| unit_scaled(sub(p(dx, dy), center), offset);
    let offsets = [
        off(x1 - offset, y1 - offset),
        off(x2 + offset, y1 - offset),
        off(x2 + offset, y2 + offset),
        off(x1 - offset, y2 + offset),
    ];
    let third = |a: Point, b: Point| p(a.x + (2.0 / 3.0) * (b.x - a.x), a.y + (2.0 / 3.0) * (b.y - a.y));
    let corners: Vec<Curve> = vec![
        [
            add(offsets[0], left.1),
            add(offsets[0], third(left.1, p(x1, y1))),
            add(offsets[0], third(top.0, p(x1, y1))),
            add(offsets[0], top.0),
        ],
        [
            add(offsets[1], top.1),
            add(offsets[1], p(top.1.x + (2.0 / 3.0) * (x2 - top.1.x), top.1.y + (2.0 / 3.0) * (y1 - top.1.y))),
            add(offsets[1], p(right.0.x + (2.0 / 3.0) * (x2 - right.0.x), right.0.y + (2.0 / 3.0) * (y1 - right.0.y))),
            add(offsets[1], right.0),
        ],
        [
            add(offsets[2], right.1),
            add(offsets[2], third(right.1, p(x2, y2))),
            add(offsets[2], third(bottom.1, p(x2, y2))),
            add(offsets[2], bottom.1),
        ],
        [
            add(offsets[3], bottom.0),
            add(
                offsets[3],
                p(bottom.0.x + (2.0 / 3.0) * (x1 - bottom.0.x), bottom.0.y + (2.0 / 3.0) * (y2 - bottom.0.y)),
            ),
            add(offsets[3], p(left.0.x + (2.0 / 3.0) * (x1 - left.0.x), left.0.y + (2.0 / 3.0) * (y2 - left.0.y))),
            add(offsets[3], left.0),
        ],
    ];
    let sides = vec![
        (corners[0][3], corners[1][0]),
        (corners[1][3], corners[2][0]),
        (corners[2][3], corners[3][0]),
        (corners[3][3], corners[0][0]),
    ];
    (sides, corners)
}

/// `deconstructDiamondElement`.
pub(crate) fn deconstruct_diamond(el: &Element, offset: f64) -> (Vec<Segment>, Vec<Curve>) {
    let [t, r, b, l] = diamond_points(el);
    let vertical_radius = excalidraw_render::corner_radius((t.x - l.x).abs(), el);
    let horizontal_radius = excalidraw_render::corner_radius((r.y - t.y).abs(), el);
    let p = Point::new;
    let at = |q: Point| p(el.x + q.x, el.y + q.y);
    if el.roundness.is_none() {
        let top = p(el.x + t.x, el.y + t.y - offset);
        let right = p(el.x + r.x + offset, el.y + r.y);
        let bottom = p(el.x + b.x, el.y + b.y + offset);
        let left = p(el.x + l.x - offset, el.y + l.y);
        let (vr, hr) = (vertical_radius, horizontal_radius);
        return (
            vec![
                (p(top.x + vr, top.y + hr), p(right.x - vr, right.y - hr)),
                (p(right.x - vr, right.y + hr), p(bottom.x + vr, bottom.y - hr)),
                (p(bottom.x - vr, bottom.y - hr), p(left.x + vr, left.y + hr)),
                (p(left.x + vr, left.y - hr), p(top.x - vr, top.y + hr)),
            ],
            Vec::new(),
        );
    }
    let center = p(el.x + el.width / 2.0, el.y + el.height / 2.0);
    let (top, right, bottom, left) = (at(t), at(r), at(b), at(l));
    let (vr, hr) = (vertical_radius, horizontal_radius);
    let offsets = [
        unit_scaled(sub(right, center), offset),
        unit_scaled(sub(bottom, center), offset),
        unit_scaled(sub(left, center), offset),
        unit_scaled(sub(top, center), offset),
    ];
    let corners: Vec<Curve> = vec![
        [
            add(offsets[0], p(right.x - vr, right.y - hr)),
            add(offsets[0], right),
            add(offsets[0], right),
            add(offsets[0], p(right.x - vr, right.y + hr)),
        ],
        [
            add(offsets[1], p(bottom.x + vr, bottom.y - hr)),
            add(offsets[1], bottom),
            add(offsets[1], bottom),
            add(offsets[1], p(bottom.x - vr, bottom.y - hr)),
        ],
        [
            add(offsets[2], p(left.x + vr, left.y + hr)),
            add(offsets[2], left),
            add(offsets[2], left),
            add(offsets[2], p(left.x + vr, left.y - hr)),
        ],
        [
            add(offsets[3], p(top.x - vr, top.y + hr)),
            add(offsets[3], top),
            add(offsets[3], top),
            add(offsets[3], p(top.x + vr, top.y + hr)),
        ],
    ];
    let sides = vec![
        (corners[0][3], corners[1][0]),
        (corners[1][3], corners[2][0]),
        (corners[2][3], corners[3][0]),
        (corners[3][3], corners[0][0]),
    ];
    (sides, corners)
}

fn bezier(c: &Curve, t: f64) -> Point {
    let m = 1.0 - t;
    Point::new(
        m.powi(3) * c[0].x + 3.0 * m * m * t * c[1].x + 3.0 * m * t * t * c[2].x + t.powi(3) * c[3].x,
        m.powi(3) * c[0].y + 3.0 * m * m * t * c[1].y + 3.0 * m * t * t * c[2].y + t.powi(3) * c[3].y,
    )
}

/// `curveClosestPoint`.
pub(crate) fn curve_closest_point(c: &Curve, p: Point) -> Option<Point> {
    const TOLERANCE: f64 = 1e-3;
    let max_steps = 30;
    let mut closest = 0;
    let mut min = f64::INFINITY;
    for step in 0..max_steps {
        let d = distance(p, bezier(c, f64::from(step) / f64::from(max_steps)));
        if d < min {
            min = d;
            closest = step;
        }
    }
    let t0 = ((f64::from(closest) - 1.0) / f64::from(max_steps)).max(0.0);
    let t1 = ((f64::from(closest) + 1.0) / f64::from(max_steps)).min(1.0);
    let f = |t: f64| distance(p, bezier(c, t));
    let (mut m, mut n) = (t0, t1);
    let mut k: Option<f64> = None;
    while n - m > TOLERANCE {
        let mid = (n + m) / 2.0;
        k = Some(mid);
        if f(mid - TOLERANCE) < f(mid + TOLERANCE) {
            n = mid;
        } else {
            m = mid;
        }
    }
    // JavaScript: `if (!solution) return null` (also for t = 0).
    k.filter(|k| *k != 0.0).map(|k| bezier(c, k))
}

/// `curvePointDistance`.
pub(crate) fn curve_point_distance(c: &Curve, p: Point) -> f64 {
    curve_closest_point(c, p).map_or(0.0, |q| distance(p, q))
}

/// `lineSegmentIntersectionPoints` (infinite lines, then both segments within a tolerance).
pub(crate) fn segment_intersection(l: Segment, s: Segment) -> Option<Point> {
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
    let on = |seg: Segment| {
        let dist = crate::math::distance_to_segment(p, seg.0, seg.1);
        dist == 0.0 || dist < PRECISION
    };
    (on(s) && on(l)).then_some(p)
}

fn gradient(f: &dyn Fn(f64, f64) -> f64, t0: f64, s0: f64) -> [f64; 2] {
    const DELTA: f64 = 1e-6;
    [(f(t0 + DELTA, s0) - f(t0 - DELTA, s0)) / (2.0 * DELTA), (f(t0, s0 + DELTA) - f(t0, s0 - DELTA)) / (2.0 * DELTA)]
}

/// Newton's method on a 2D function, as `math/curve.ts` `solve`.
fn solve(f: &dyn Fn(f64, f64) -> [f64; 2], mut t0: f64, mut s0: f64) -> Option<[f64; 2]> {
    const TOLERANCE: f64 = 1e-3;
    const ITER_LIMIT: u32 = 10;
    let mut error = f64::INFINITY;
    let mut iter = 0;
    while error >= TOLERANCE {
        if iter >= ITER_LIMIT {
            return None;
        }
        let y0 = f(t0, s0);
        let j0 = gradient(&|t, s| f(t, s)[0], t0, s0);
        let j1 = gradient(&|t, s| f(t, s)[1], t0, s0);
        let det = j0[0] * j1[1] - j0[1] * j1[0];
        if det == 0.0 {
            return None;
        }
        let inv = [[j1[1] / det, -j0[1] / det], [-j1[0] / det, j0[0] / det]];
        let b = [-y0[0], -y0[1]];
        t0 += inv[0][0] * b[0] + inv[0][1] * b[1];
        s0 += inv[1][0] * b[0] + inv[1][1] * b[1];
        let e = f(t0, s0);
        error = e[0].abs().max(e[1].abs());
        iter += 1;
    }
    Some([t0, s0])
}

/// `curveIntersectLineSegment`: at most one intersection point.
pub(crate) fn curve_intersect_line_segment(c: &Curve, l: Segment) -> Vec<Point> {
    // Cheap bounding box test first: the segment must cross the box's border.
    let (min_x, max_x) = c.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.x), b.max(p.x)));
    let (min_y, max_y) = c.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.y), b.max(p.y)));
    let r = |x, y| Point::new(x, y);
    let edges = [
        (r(min_x, min_y), r(max_x, min_y)),
        (r(max_x, min_y), r(max_x, max_y)),
        (r(max_x, max_y), r(min_x, max_y)),
        (r(min_x, max_y), r(min_x, min_y)),
    ];
    if edges.iter().all(|e| segment_intersection(l, *e).is_none()) {
        return Vec::new();
    }
    let line = |s: f64| Point::new(l.0.x + s * (l.1.x - l.0.x), l.0.y + s * (l.1.y - l.0.y));
    let f = |t: f64, s: f64| {
        let b = bezier(c, t);
        let q = line(s);
        [b.x - q.x, b.y - q.y]
    };
    for guess in [0.5, 0.2, 0.8] {
        if let Some([t, s]) = solve(&f, guess, 0.0)
            && (0.0..=1.0).contains(&t)
            && (0.0..=1.0).contains(&s)
        {
            return vec![bezier(c, t)];
        }
    }
    Vec::new()
}
