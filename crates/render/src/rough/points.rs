//! Port of `points-on-curve` 0.2.0 (the version Rough.js 4.6.4 depends on).

use super::Point;

fn distance_sq(p1: Point, p2: Point) -> f64 {
    (p1[0] - p2[0]).powi(2) + (p1[1] - p2[1]).powi(2)
}

fn distance(p1: Point, p2: Point) -> f64 {
    distance_sq(p1, p2).sqrt()
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn distance_to_segment_sq(p: Point, v: Point, w: Point) -> f64 {
    let l2 = distance_sq(v, w);
    if l2 == 0.0 {
        return distance_sq(p, v);
    }
    let mut t = ((p[0] - v[0]) * (w[0] - v[0]) + (p[1] - v[1]) * (w[1] - v[1])) / l2;
    t = t.clamp(0.0, 1.0);
    distance_sq(p, lerp(v, w, t))
}

fn flatness(points: &[Point], offset: usize) -> f64 {
    let p1 = points[offset];
    let p2 = points[offset + 1];
    let p3 = points[offset + 2];
    let p4 = points[offset + 3];
    let mut ux = 3.0 * p2[0] - 2.0 * p1[0] - p4[0];
    ux *= ux;
    let mut uy = 3.0 * p2[1] - 2.0 * p1[1] - p4[1];
    uy *= uy;
    let mut vx = 3.0 * p3[0] - 2.0 * p4[0] - p1[0];
    vx *= vx;
    let mut vy = 3.0 * p3[1] - 2.0 * p4[1] - p1[1];
    vy *= vy;
    if ux < vx {
        ux = vx;
    }
    if uy < vy {
        uy = vy;
    }
    ux + uy
}

/// Deepest a Bezier is halved while flattening (points-on-curve has no limit). Each halving cuts
/// the flatness about 16-fold, so 16 levels cover curves bulging some 4e9 units at tolerance 1;
/// without it a file-supplied huge (or infinite) curve splits into billions of points or recurses
/// until the stack overflows.
const MAX_SPLIT_DEPTH: u32 = 16;

/// `getPointsOnBezierCurveWithSplitting`.
fn split_bezier(points: &[Point], offset: usize, tolerance: f64, out: &mut Vec<Point>, depth: u32) {
    let flatness = flatness(points, offset);
    // A NaN flatness (non-finite input) counts as flat.
    if flatness < tolerance || flatness.is_nan() || depth >= MAX_SPLIT_DEPTH {
        let p0 = points[offset];
        if let Some(&last) = out.last() {
            if distance(last, p0) > 1.0 {
                out.push(p0);
            }
        } else {
            out.push(p0);
        }
        out.push(points[offset + 3]);
    } else {
        let t = 0.5;
        let p1 = points[offset];
        let p2 = points[offset + 1];
        let p3 = points[offset + 2];
        let p4 = points[offset + 3];
        let q1 = lerp(p1, p2, t);
        let q2 = lerp(p2, p3, t);
        let q3 = lerp(p3, p4, t);
        let r1 = lerp(q1, q2, t);
        let r2 = lerp(q2, q3, t);
        let red = lerp(r1, r2, t);
        split_bezier(&[p1, q1, r1, red], 0, tolerance, out, depth + 1);
        split_bezier(&[red, r2, q3, p4], 0, tolerance, out, depth + 1);
    }
}

/// Ramer-Douglas-Peucker.
pub fn simplify(points: &[Point], distance: f64) -> Vec<Point> {
    let mut out = Vec::new();
    simplify_points(points, 0, points.len(), distance, &mut out);
    out
}

fn simplify_points(points: &[Point], start: usize, end: usize, epsilon: f64, out: &mut Vec<Point>) {
    let s = points[start];
    let e = points[end - 1];
    let mut max_dist_sq = 0.0;
    let mut max_ndx = 1;
    for (i, p) in points.iter().enumerate().take(end.saturating_sub(1)).skip(start + 1) {
        let d = distance_to_segment_sq(*p, s, e);
        if d > max_dist_sq {
            max_dist_sq = d;
            max_ndx = i;
        }
    }
    if max_dist_sq.sqrt() > epsilon {
        simplify_points(points, start, max_ndx + 1, epsilon, out);
        simplify_points(points, max_ndx, end, epsilon, out);
    } else {
        if out.is_empty() {
            out.push(s);
        }
        out.push(e);
    }
}

/// `pointsOnBezierCurves(points, tolerance, distance)`; `points` is a chain `p0 c1 c2 p1 c3 c4 p2 ...`.
pub fn points_on_bezier_curves(points: &[Point], tolerance: f64, distance: Option<f64>) -> Vec<Point> {
    let mut out = Vec::new();
    let num_segments = (points.len().saturating_sub(1)) / 3;
    for i in 0..num_segments {
        split_bezier(points, i * 3, tolerance, &mut out, 0);
    }
    match distance {
        Some(d) if d > 0.0 && !out.is_empty() => {
            let mut simplified = Vec::new();
            simplify_points(&out, 0, out.len(), d, &mut simplified);
            simplified
        }
        _ => out,
    }
}

/// `curveToBezier(points, 0)`: Catmull-Rom style points to a cubic Bezier chain.
pub fn curve_to_bezier(points_in: &[Point]) -> Vec<Point> {
    let len = points_in.len();
    assert!(len >= 3, "A curve must have at least three points.");
    let mut out = Vec::new();
    if len == 3 {
        out.extend([points_in[0], points_in[1], points_in[2], points_in[2]]);
    } else {
        let mut points: Vec<Point> = vec![points_in[0], points_in[0]];
        for (i, p) in points_in.iter().enumerate().skip(1) {
            points.push(*p);
            if i == len - 1 {
                points.push(*p);
            }
        }
        let s = 1.0;
        out.push(points[0]);
        let mut i = 1;
        while i + 2 < points.len() {
            let c = points[i];
            let b1 = [
                c[0] + (s * points[i + 1][0] - s * points[i - 1][0]) / 6.0,
                c[1] + (s * points[i + 1][1] - s * points[i - 1][1]) / 6.0,
            ];
            let b2 = [
                points[i + 1][0] + (s * points[i][0] - s * points[i + 2][0]) / 6.0,
                points[i + 1][1] + (s * points[i][1] - s * points[i + 2][1]) / 6.0,
            ];
            let b3 = [points[i + 1][0], points[i + 1][1]];
            out.extend([b1, b2, b3]);
            i += 1;
        }
    }
    out
}
