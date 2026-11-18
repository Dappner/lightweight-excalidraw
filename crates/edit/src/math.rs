//! Plain 2D geometry helpers (ports of the `@excalidraw/math` functions the editing code uses).

use crate::Point;

/// `pointRotateRads`: rotate `p` about `center` by `angle` radians (clockwise on screen, y down).
pub(crate) fn rotate(p: Point, center: Point, angle: f64) -> Point {
    let (sin, cos) = angle.sin_cos();
    let (dx, dy) = (p.x - center.x, p.y - center.y);
    Point::new(dx * cos - dy * sin + center.x, dx * sin + dy * cos + center.y)
}

pub(crate) fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// `distanceToLineSegment`.
pub(crate) fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (aa, bb) = (p.x - a.x, p.y - a.y);
    let (cc, dd) = (b.x - a.x, b.y - a.y);
    let dot = aa * cc + bb * dd;
    let len_sq = cc * cc + dd * dd;
    let param = if len_sq != 0.0 { dot / len_sq } else { -1.0 };
    let (xx, yy) = if param < 0.0 {
        (a.x, a.y)
    } else if param > 1.0 {
        (b.x, b.y)
    } else {
        (a.x + param * cc, a.y + param * dd)
    };
    (p.x - xx).hypot(p.y - yy)
}

/// `pointOnLineSegment`: within `threshold` of the segment.
pub(crate) fn point_on_segment(p: Point, a: Point, b: Point, threshold: f64) -> bool {
    let d = distance_to_segment(p, a, b);
    d == 0.0 || d < threshold
}

/// `polygonIncludesPoint`: even-odd ray casting.
pub(crate) fn polygon_includes(p: Point, polygon: &[Point]) -> bool {
    let mut inside = false;
    let mut j = polygon.len().wrapping_sub(1);
    for i in 0..polygon.len() {
        let (pi, pj) = (polygon[i], polygon[j]);
        if ((pi.y > p.y && pj.y <= p.y) || (pi.y <= p.y && pj.y > p.y))
            && p.x < (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// `pointOnPolygon`: within `threshold` of the polygon's outline (the polygon is closed).
pub(crate) fn point_on_polygon(p: Point, polygon: &[Point], threshold: f64) -> bool {
    let n = polygon.len();
    (0..n).any(|i| point_on_segment(p, polygon[i], polygon[(i + 1) % n], threshold))
}

/// An ellipse: centre, rotation and half axes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ellipse {
    pub center: Point,
    pub angle: f64,
    pub half_width: f64,
    pub half_height: f64,
}

/// `pointInEllipse`.
pub(crate) fn point_in_ellipse(p: Point, e: &Ellipse) -> bool {
    let r = rotate(Point::new(p.x - e.center.x, p.y - e.center.y), Point::default(), -e.angle);
    (r.x / e.half_width).powi(2) + (r.y / e.half_height).powi(2) <= 1.0
}

/// `distanceToEllipse`: iterative closest point on the ellipse outline.
pub(crate) fn distance_to_ellipse(p: Point, e: &Ellipse) -> f64 {
    let (a, b) = (e.half_width, e.half_height);
    let r = rotate(Point::new(p.x - e.center.x, p.y - e.center.y), Point::default(), -e.angle);
    let (px, py) = (r.x.abs(), r.y.abs());
    let (mut tx, mut ty) = (0.707_f64, 0.707_f64);
    for _ in 0..3 {
        let (x, y) = (a * tx, b * ty);
        let ex = (a * a - b * b) * tx.powi(3) / a;
        let ey = (b * b - a * a) * ty.powi(3) / b;
        let (rx, ry) = (x - ex, y - ey);
        let (qx, qy) = (px - ex, py - ey);
        let rr = ry.hypot(rx);
        let q = qy.hypot(qx);
        tx = ((qx * rr / q + ex) / a).clamp(0.0, 1.0);
        ty = ((qy * rr / q + ey) / b).clamp(0.0, 1.0);
        let t = ty.hypot(tx);
        tx /= t;
        ty /= t;
    }
    let (min_x, min_y) = (a * tx * sign(r.x), b * ty * sign(r.y));
    (r.x - min_x).hypot(r.y - min_y)
}

/// JavaScript's `Math.sign` (0 stays 0).
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `pointOnEllipse`.
pub(crate) fn point_on_ellipse(p: Point, e: &Ellipse, threshold: f64) -> bool {
    distance_to_ellipse(p, e) <= threshold
}

/// A point on a cubic bezier.
pub(crate) fn bezier_point(c: &[Point; 4], t: f64) -> Point {
    let m = 1.0 - t;
    let (a, b, cc, d) = (m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t);
    Point::new(a * c[0].x + b * c[1].x + cc * c[2].x + d * c[3].x, a * c[0].y + b * c[1].y + cc * c[2].y + d * c[3].y)
}

/// `pointOnCurve`: the curve flattened into 10 segments, then a polyline distance test.
pub(crate) fn point_on_curve(p: Point, c: &[Point; 4], threshold: f64) -> bool {
    let mut prev = bezier_point(c, 0.0);
    for i in 1..=10 {
        let next = bezier_point(c, f64::from(i) / 10.0);
        if point_on_segment(p, prev, next, threshold) {
            return true;
        }
        prev = next;
    }
    false
}

/// Do the segments `a1-a2` and `b1-b2` cross (touching counts)?
pub(crate) fn segments_intersect(a1: Point, a2: Point, b1: Point, b2: Point) -> bool {
    let d = (a2.x - a1.x) * (b2.y - b1.y) - (a2.y - a1.y) * (b2.x - b1.x);
    if d.abs() < 1e-12 {
        return false;
    }
    let t = ((b1.x - a1.x) * (b2.y - b1.y) - (b1.y - a1.y) * (b2.x - b1.x)) / d;
    let u = ((b1.x - a1.x) * (a2.y - a1.y) - (b1.y - a1.y) * (a2.x - a1.x)) / d;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}

/// `getGridPoint`-free angle helper: `normalizeRadians`-style wrap into `[0, 2π)`.
pub(crate) fn normalize_angle(a: f64) -> f64 {
    let two_pi = std::f64::consts::TAU;
    let r = a % two_pi;
    if r < 0.0 { r + two_pi } else { r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_is_clockwise_on_screen() {
        let p = rotate(Point::new(1.0, 0.0), Point::default(), std::f64::consts::FRAC_PI_2);
        assert!((p.x).abs() < 1e-12 && (p.y - 1.0).abs() < 1e-12);
    }

    #[test]
    fn segment_distance_and_polygon_tests() {
        let (a, b) = (Point::new(0.0, 0.0), Point::new(10.0, 0.0));
        assert_eq!(distance_to_segment(Point::new(5.0, 3.0), a, b), 3.0);
        assert_eq!(distance_to_segment(Point::new(-4.0, 3.0), a, b), 5.0);
        let sq = [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(10.0, 10.0), Point::new(0.0, 10.0)];
        assert!(polygon_includes(Point::new(5.0, 5.0), &sq));
        assert!(!polygon_includes(Point::new(15.0, 5.0), &sq));
        assert!(point_on_polygon(Point::new(5.0, 0.5), &sq, 1.0));
        assert!(!point_on_polygon(Point::new(5.0, 5.0), &sq, 1.0));
    }

    #[test]
    fn ellipse_distance() {
        let e = Ellipse { center: Point::new(0.0, 0.0), angle: 0.0, half_width: 10.0, half_height: 5.0 };
        assert!((distance_to_ellipse(Point::new(10.0, 0.0), &e)).abs() < 1e-6);
        assert!((distance_to_ellipse(Point::new(15.0, 0.0), &e) - 5.0).abs() < 1e-6);
        assert!(point_in_ellipse(Point::new(9.0, 0.0), &e));
        assert!(!point_in_ellipse(Point::new(9.0, 3.0), &e));
    }
}
