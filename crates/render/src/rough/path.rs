//! Path data handling: the absolute subset of `path-data-parser` (`normalize`) and
//! `points-on-path`. Excalidraw only ever feeds Rough.js paths made of `M`, `L`, `Q`, `C` (and
//! `Z`), so segments are built directly instead of parsing a path string.

use super::{Point, points::points_on_bezier_curves, points::simplify};

/// Absolute path segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSeg {
    M(f64, f64),
    L(f64, f64),
    /// Quadratic: control point, end point.
    Q(f64, f64, f64, f64),
    /// Cubic: control 1, control 2, end point.
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

/// Normalised segment: only `M`, `L`, `C`, `Z`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NSeg {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

/// `normalize(absolutize(segments))` for already absolute input: quadratics become cubics.
pub fn normalize(segments: &[PathSeg]) -> Vec<NSeg> {
    let mut out = Vec::with_capacity(segments.len());
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut subx, mut suby) = (0.0, 0.0);
    for seg in segments {
        match *seg {
            PathSeg::M(x, y) => {
                out.push(NSeg::M(x, y));
                (cx, cy) = (x, y);
                (subx, suby) = (x, y);
            }
            PathSeg::L(x, y) => {
                out.push(NSeg::L(x, y));
                (cx, cy) = (x, y);
            }
            PathSeg::C(x1, y1, x2, y2, x, y) => {
                out.push(NSeg::C(x1, y1, x2, y2, x, y));
                (cx, cy) = (x, y);
            }
            PathSeg::Q(x1, y1, x, y) => {
                let cx1 = cx + 2.0 * (x1 - cx) / 3.0;
                let cy1 = cy + 2.0 * (y1 - cy) / 3.0;
                let cx2 = x + 2.0 * (x1 - x) / 3.0;
                let cy2 = y + 2.0 * (y1 - y) / 3.0;
                out.push(NSeg::C(cx1, cy1, cx2, cy2, x, y));
                (cx, cy) = (x, y);
            }
            PathSeg::Z => {
                out.push(NSeg::Z);
                (cx, cy) = (subx, suby);
            }
        }
    }
    out
}

/// `pointsOnPath(path, tolerance, distance)`.
pub fn points_on_path(segments: &[NSeg], tolerance: f64, distance: Option<f64>) -> Vec<Vec<Point>> {
    let mut sets: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let mut start = [0.0, 0.0];
    let mut pending: Vec<Point> = Vec::new();

    fn append_pending_curve(current: &mut Vec<Point>, pending: &mut Vec<Point>, tolerance: f64) {
        if pending.len() >= 4 {
            current.extend(points_on_bezier_curves(pending, tolerance, None));
        }
        pending.clear();
    }

    for seg in segments {
        match *seg {
            NSeg::M(x, y) => {
                append_pending_curve(&mut current, &mut pending, tolerance);
                if !current.is_empty() {
                    sets.push(std::mem::take(&mut current));
                }
                start = [x, y];
                current.push(start);
            }
            NSeg::L(x, y) => {
                append_pending_curve(&mut current, &mut pending, tolerance);
                current.push([x, y]);
            }
            NSeg::C(x1, y1, x2, y2, x, y) => {
                if pending.is_empty() {
                    let last = current.last().copied().unwrap_or(start);
                    pending.push([last[0], last[1]]);
                }
                pending.push([x1, y1]);
                pending.push([x2, y2]);
                pending.push([x, y]);
            }
            NSeg::Z => {
                append_pending_curve(&mut current, &mut pending, tolerance);
                current.push([start[0], start[1]]);
            }
        }
    }
    append_pending_curve(&mut current, &mut pending, tolerance);
    if !current.is_empty() {
        sets.push(std::mem::take(&mut current));
    }

    let Some(distance) = distance.filter(|d| *d != 0.0) else {
        return sets;
    };
    let mut out = Vec::new();
    for set in sets {
        let simplified = simplify(&set, distance);
        if !simplified.is_empty() {
            out.push(simplified);
        }
    }
    out
}
