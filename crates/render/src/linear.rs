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
