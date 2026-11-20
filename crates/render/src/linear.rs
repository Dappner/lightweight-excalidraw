//! Lines and arrows: `_generateElementShape`'s `line`/`arrow` branch.

use crate::{
    color::Rgba,
    model::Element,
    rough::{Drawable, Generator, Point},
    shape::{
        Built, ShapeContext, bounds_of, curve_ops_bounds, drawable_paths, generate_rough_options, rotate_point,
        to_bounds,
    },
};

/// A rough drawable together with the colours it is painted with.
pub struct Part {
    pub drawable: Drawable,
    pub stroke: Rgba,
    pub fill: Option<Rgba>,
}

/// The rough shapes of a line or arrow: the line itself first, arrowheads after.
pub fn linear_parts(el: &Element, ctx: &ShapeContext) -> Vec<Part> {
    let generator = Generator::new();
    let (options, stroke, fill) = generate_rough_options(el, false);
    let points: Vec<Point> = if el.points.is_empty() { vec![[0.0, 0.0]] } else { el.points.clone() };
    let first = if el.kind == "arrow" && el.elbowed {
        let (opts, _, _) = generate_rough_options(el, true);
        generator.path(&crate::arrow::elbow_arrow_segments(&points, 16.0), &opts)
    } else if el.roundness.is_none() {
        if fill.is_some() { generator.polygon(&points, &options) } else { generator.linear_path(&points, &options) }
    } else {
        generator.curve(&points, &options)
    };
    let mut parts = vec![Part { drawable: first, stroke, fill }];
    if el.kind == "arrow" {
        crate::arrow::arrowhead_parts(el, &mut parts, &generator, &options, stroke, ctx.background);
    }
    parts
}

/// The hand-drawn centre line of a line or arrow, for hit testing and bounds.
#[derive(Debug, Clone, Default)]
pub struct LinearGeometry {
    /// Cubic bezier segments `[p0, p1, p2, p3]` of the rough curve in element-local coordinates
    /// (`getCurveShape`'s polycurve; straight segments are degenerate curves).
    pub curves: Vec<[[f64; 2]; 4]>,
    /// `[min_x, min_y, max_x, max_y]` of the rough curve in element-local coordinates
    /// (`getMinMaxXYFromCurvePathOps`), `None` if the element has fewer than two points.
    pub bounds: Option<[f64; 4]>,
}

/// The rough curve of a line or arrow (without arrowheads), exactly as the renderer draws it.
pub fn linear_geometry(el: &Element) -> LinearGeometry {
    use crate::rough::{Op, SetKind};
    if el.points.len() < 2 {
        return LinearGeometry::default();
    }
    let generator = Generator::new();
    let (options, _, fill) = generate_rough_options(el, false);
    let points: Vec<Point> = el.points.clone();
    let drawable = if el.kind == "arrow" && el.elbowed {
        let (opts, _, _) = generate_rough_options(el, true);
        generator.path(&crate::arrow::elbow_arrow_segments(&points, 16.0), &opts)
    } else if el.roundness.is_none() {
        if fill.is_some() { generator.polygon(&points, &options) } else { generator.linear_path(&points, &options) }
    } else {
        generator.curve(&points, &options)
    };
    let bounds = curve_ops_bounds(&drawable, |x, y| (x, y)).filter(|b| b.iter().all(|v| v.is_finite()));
    let mut curves = Vec::new();
    if let Some(set) = drawable.sets.iter().find(|s| s.kind == SetKind::Path).or_else(|| drawable.sets.first()) {
        let mut current = [0.0, 0.0];
        for op in &set.ops {
            match *op {
                Op::Move(x, y) => current = [x, y],
                Op::LineTo(x, y) => {
                    curves.push([current, current, [x, y], [x, y]]);
                    current = [x, y];
                }
                Op::BCurveTo(a, b, c, d, e, f) => {
                    curves.push([current, [a, b], [c, d], [e, f]]);
                    current = [e, f];
                }
            }
        }
    }
    LinearGeometry { curves, bounds }
}

impl LinearGeometry {
    /// [`crate::linear_label_position`] using this (the element's own) geometry instead of
    /// generating the rough curve again.
    pub fn label_position(&self, el: &Element, center: (f64, f64), label: &Element) -> (f64, f64) {
        crate::shape::label_position(el, center, label, |end| curve_segment_midpoint(&self.curves, end))
    }
}

/// `getSegmentMidPoint`'s curved branch (Excalidraw 0.18.1 `linearElementEditor.ts` and
/// `shapes.tsx`): the point half way along the bezier of the rough curve that ends nearest `end`
/// (`getControlPointsForBezierCurve`, over both strokes), measured on 20 samples
/// (`getBezierCurveArcLengths`, `mapIntervalToBezierT`, `getBezierXY`). The sampling quirks are
/// kept: samples run from t = 1 down while t > 0, so the last one is t ≈ 0.05, not the end.
pub(crate) fn curve_segment_midpoint(curves: &[[[f64; 2]; 4]], end: [f64; 2]) -> Option<[f64; 2]> {
    let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut best = None;
    let mut min_distance = f64::INFINITY;
    for c in curves {
        let d = dist(c[3], end);
        if d < min_distance {
            min_distance = d;
            best = Some(c);
        }
    }
    let [p0, p1, p2, p3] = *best?;
    // `getBezierXY`: t = 1 is p0, t = 0 is p3.
    let xy = |t: f64| {
        let f = |i: usize| {
            (1.0 - t).powi(3) * p3[i]
                + 3.0 * t * (1.0 - t).powi(2) * p2[i]
                + 3.0 * t.powi(2) * (1.0 - t) * p1[i]
                + p0[i] * t.powi(3)
        };
        [f(0), f(1)]
    };
    // `getPointsInBezierCurve`.
    let mut points = Vec::with_capacity(22);
    let mut t = 1.0;
    while t > 0.0 {
        points.push(xy(t));
        t -= 0.05;
    }
    // `pointsEqual` (PRECISION = 10e-5).
    if points.last().is_some_and(|p| (p[0] - end[0]).abs() < 10e-5 && (p[1] - end[1]).abs() < 10e-5) {
        points.push(end);
    }
    // `getBezierCurveArcLengths`.
    let mut arc = vec![0.0];
    for w in points.windows(2) {
        arc.push(arc[arc.len() - 1] + dist(w[0], w[1]));
    }
    // `mapIntervalToBezierT(.., 0.5)`.
    let count = arc.len() - 1;
    let target = 0.5 * arc[count];
    let (mut low, mut high, mut index) = (0, count, 0);
    while low < high {
        index = low + (high - low) / 2;
        if arc[index] < target {
            low = index + 1;
        } else {
            high = index;
        }
    }
    if arc[index] > target {
        index -= 1;
    }
    let t = if arc[index] == target {
        index as f64 / count as f64
    } else {
        1.0 - (index as f64 + (target - arc[index]) / (arc[index + 1] - arc[index])) / count as f64
    };
    Some(xy(t))
}

pub fn build_linear(el: &Element, ctx: &ShapeContext) -> Option<Built> {
    let parts = linear_parts(el, ctx);
    let first = &parts[0].drawable;

    // `LinearElementEditor.getElementAbsoluteCoords`: bounds of the rough curve.
    let local = curve_ops_bounds(first, |x, y| (x, y)).filter(|b| b.iter().all(|v| v.is_finite()));
    let (center, export_bounds) = match local {
        Some(b) => {
            let center = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let abs_center = (center.0 + el.x, center.1 + el.y);
            let rotated = curve_ops_bounds(first, |x, y| rotate_point((el.x + x, el.y + y), abs_center, el.angle))
                .unwrap_or([el.x, el.y, el.x, el.y]);
            (center, to_bounds(rotated))
        }
        None => {
            let p = el.points.first().copied().unwrap_or([0.0, 0.0]);
            let pt = (el.x + p[0], el.y + p[1]);
            ((p[0], p[1]), to_bounds(bounds_of(&[pt])))
        }
    };

    let mut paths = Vec::new();
    for part in &parts {
        paths.extend(drawable_paths(&part.drawable, part.stroke, part.fill));
    }
    Some(Built {
        paths,
        knockout: None,
        image: None,
        origin: (el.x, el.y),
        angle: el.angle,
        center,
        opacity: el.opacity_fraction(),
        export_bounds,
    })
}
