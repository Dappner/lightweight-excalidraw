//! Arrowheads and elbow arrows, ported from Excalidraw 0.18.1 (`scene/Shape.ts` `getArrowheadShapes`,
//! `element/bounds.ts` `getArrowheadPoints`, `generateElbowArrowShape`), the version the reference
//! renders are made with.
//!
//! Like the original, the `options` object is shared and mutated while generating the start and end
//! heads (for instance the dash is dropped by the first solid head), and those mutations are kept.

use std::f64::consts::PI;

use crate::{
    color::Rgba,
    linear::Part,
    model::Element,
    rough::{Drawable, FillStyle, Generator, Op, Options, PathSeg, Point, SetKind},
};

/// `generateElbowArrowShape`.
pub fn elbow_arrow_segments(points: &[Point], radius: f64) -> Vec<PathSeg> {
    let heading_is_horizontal = |p: Point, o: Point| {
        let (x, y) = (p[0] - o[0], p[1] - o[1]);
        // `vectorToHeading`: right if x > |y|, left if x <= -|y|, otherwise vertical.
        x > y.abs() || x <= -y.abs()
    };
    let dist = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]);

    let mut subpoints: Vec<Point> = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, point, next) = (points[i - 1], points[i], points[i + 1]);
        let prev_is_horizontal = heading_is_horizontal(point, prev);
        let next_is_horizontal = heading_is_horizontal(next, point);
        let corner = radius.min(dist(point, next) / 2.0).min(dist(point, prev) / 2.0);

        if prev_is_horizontal {
            if prev[0] < point[0] {
                subpoints.push([point[0] - corner, point[1]]);
            } else {
                subpoints.push([point[0] + corner, point[1]]);
            }
        } else if prev[1] < point[1] {
            subpoints.push([point[0], point[1] - corner]);
        } else {
            subpoints.push([point[0], point[1] + corner]);
        }

        subpoints.push(point);

        if next_is_horizontal {
            if next[0] < point[0] {
                subpoints.push([point[0] - corner, point[1]]);
            } else {
                subpoints.push([point[0] + corner, point[1]]);
            }
        } else if next[1] < point[1] {
            subpoints.push([point[0], point[1] - corner]);
        } else {
            subpoints.push([point[0], point[1] + corner]);
        }
    }

    let mut d = vec![PathSeg::M(points[0][0], points[0][1])];
    for chunk in subpoints.chunks(3) {
        if let [a, b, c] = chunk {
            d.push(PathSeg::L(a[0], a[1]));
            d.push(PathSeg::Q(b[0], b[1], c[0], c[1]));
        }
    }
    let last = points[points.len() - 1];
    d.push(PathSeg::L(last[0], last[1]));
    d
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    Start,
    End,
}

/// The names used by Excalidraw 0.18.1, mapping the newer `cardinality_*` names onto their
/// crow's-foot equivalents.
fn canonical_arrowhead(name: &str) -> &str {
    match name {
        "cardinality_one" => "crowfoot_one",
        "cardinality_many" => "crowfoot_many",
        "cardinality_one_or_many" => "crowfoot_one_or_many",
        other => other,
    }
}

/// `getArrowheadSize` (px).
fn arrowhead_size(arrowhead: &str) -> f64 {
    match arrowhead {
        "arrow" => 25.0,
        "diamond" | "diamond_outline" => 12.0,
        "crowfoot_many" | "crowfoot_one" | "crowfoot_one_or_many" => 20.0,
        _ => 15.0,
    }
}

/// `getArrowheadAngle` (degrees).
fn arrowhead_angle(arrowhead: &str) -> f64 {
    match arrowhead {
        "bar" => 90.0,
        "arrow" => 20.0,
        _ => 25.0,
    }
}

fn rotate(p: (f64, f64), center: (f64, f64), angle: f64) -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    ((p.0 - center.0) * c - (p.1 - center.1) * s + center.0, (p.0 - center.0) * s + (p.1 - center.1) * c + center.1)
}

/// `getArrowheadPoints`. `None` when the arrow's curve has no usable operations.
fn arrowhead_points(el: &Element, line: &Drawable, position: Position, arrowhead: &str) -> Option<Vec<f64>> {
    let set = line.sets.iter().find(|s| s.kind == SetKind::Path).or_else(|| line.sets.first())?;
    let ops = &set.ops;
    if ops.is_empty() {
        return None;
    }
    let index = if position == Position::Start { 1 } else { ops.len() - 1 };
    let Op::BCurveTo(a, b, c, d, e, f) = *ops.get(index)? else { return None };
    let (p3, p2, p1) = ((e, f), (c, d), (a, b));

    let p0 = match index.checked_sub(1).and_then(|i| ops.get(i)) {
        Some(Op::Move(x, y)) => (*x, *y),
        Some(Op::BCurveTo(_, _, _, _, x, y)) => (*x, *y),
        _ => (0.0, 0.0),
    };

    let equation = |t: f64, idx: usize| {
        let pick = |p: (f64, f64)| if idx == 0 { p.0 } else { p.1 };
        (1.0 - t).powi(3) * pick(p3)
            + 3.0 * t * (1.0 - t).powi(2) * pick(p2)
            + 3.0 * t.powi(2) * (1.0 - t) * pick(p1)
            + pick(p0) * t.powi(3)
    };

    let (x2, y2) = if position == Position::Start { p0 } else { p3 };
    let (x1, y1) = (equation(0.3, 0), equation(0.3, 1));
    let distance = (x2 - x1).hypot(y2 - y1);
    let nx = (x2 - x1) / distance;
    let ny = (y2 - y1) / distance;

    let size = arrowhead_size(arrowhead);
    let pts = &el.points;
    let length = {
        let [cx, cy] = if position == Position::End { *pts.last()? } else { *pts.first()? };
        let [px, py] = if pts.len() > 1 {
            if position == Position::End { pts[pts.len() - 2] } else { pts[1] }
        } else {
            [0.0, 0.0]
        };
        (cx - px).hypot(cy - py)
    };

    let length_multiplier = if arrowhead == "diamond" || arrowhead == "diamond_outline" { 0.25 } else { 0.5 };
    let min_size = size.min(length * length_multiplier);
    let xs = x2 - nx * min_size;
    let ys = y2 - ny * min_size;

    if matches!(arrowhead, "dot" | "circle" | "circle_outline") {
        let diameter = (ys - y2).hypot(xs - x2) + el.stroke_width - 2.0;
        return Some(vec![x2, y2, diameter]);
    }

    let angle = arrowhead_angle(arrowhead);
    let deg = |a: f64| a * PI / 180.0;

    if arrowhead == "crowfoot_many" || arrowhead == "crowfoot_one_or_many" {
        let (x3, y3) = rotate((x2, y2), (xs, ys), deg(-angle));
        let (x4, y4) = rotate((x2, y2), (xs, ys), deg(angle));
        return Some(vec![xs, ys, x3, y3, x4, y4]);
    }

    let (x3, y3) = rotate((xs, ys), (x2, y2), -angle * PI / 180.0);
    let (x4, y4) = rotate((xs, ys), (x2, y2), deg(angle));

    if arrowhead == "diamond" || arrowhead == "diamond_outline" {
        let (ox, oy) = if position == Position::Start {
            let [px, py] = if pts.len() > 1 { pts[1] } else { [0.0, 0.0] };
            rotate((x2 + min_size * 2.0, y2), (x2, y2), (py - y2).atan2(px - x2))
        } else {
            let [px, py] = if pts.len() > 1 { pts[pts.len() - 2] } else { [0.0, 0.0] };
            rotate((x2 - min_size * 2.0, y2), (x2, y2), (y2 - py).atan2(x2 - px))
        };
        return Some(vec![x2, y2, x3, y3, ox, oy, x4, y4]);
    }

    Some(vec![x2, y2, x3, y3, x4, y4])
}

/// `getArrowheadShapes` for one end.
#[allow(clippy::too_many_arguments)]
fn arrowhead_shapes(
    el: &Element,
    first: &Drawable,
    position: Position,
    arrowhead: &str,
    generator: &Generator,
    options: &mut Options,
    stroke: Rgba,
    background: Rgba,
) -> Vec<Part> {
    let arrowhead = canonical_arrowhead(arrowhead);
    let Some(points) = arrowhead_points(el, first, position, arrowhead) else {
        return Vec::new();
    };
    let outline = arrowhead.ends_with("_outline");
    let fill_color = if outline { background } else { stroke };

    let crowfoot_one = |points: Option<Vec<f64>>, options: &Options| -> Vec<Part> {
        match points {
            Some(p) if p.len() >= 6 => {
                vec![Part { drawable: generator.line(p[2], p[3], p[4], p[5], options), stroke, fill: None }]
            }
            _ => Vec::new(),
        }
    };

    match arrowhead {
        "dot" | "circle" | "circle_outline" => {
            // always use a solid stroke for the arrowhead
            options.stroke_line_dash = None;
            let mut o = options.clone();
            o.has_fill = true;
            o.fill_style = FillStyle::Solid;
            o.roughness = options.roughness.min(0.5);
            vec![Part {
                drawable: generator.circle(points[0], points[1], points[2], &o),
                stroke,
                fill: Some(fill_color),
            }]
        }
        "triangle" | "triangle_outline" => {
            options.stroke_line_dash = None;
            let mut o = options.clone();
            o.has_fill = true;
            o.fill_style = FillStyle::Solid;
            o.roughness = options.roughness.min(1.0);
            let (x, y, x2, y2, x3, y3) = (points[0], points[1], points[2], points[3], points[4], points[5]);
            vec![Part {
                drawable: generator.polygon(&[[x, y], [x2, y2], [x3, y3], [x, y]], &o),
                stroke,
                fill: Some(fill_color),
            }]
        }
        "diamond" | "diamond_outline" => {
            options.stroke_line_dash = None;
            let mut o = options.clone();
            o.has_fill = true;
            o.fill_style = FillStyle::Solid;
            o.roughness = options.roughness.min(1.0);
            let p = &points;
            vec![Part {
                drawable: generator
                    .polygon(&[[p[0], p[1]], [p[2], p[3]], [p[4], p[5]], [p[6], p[7]], [p[0], p[1]]], &o),
                stroke,
                fill: Some(fill_color),
            }]
        }
        "crowfoot_one" => crowfoot_one(Some(points), options),
        // "bar", "arrow", "crowfoot_many", "crowfoot_one_or_many" and anything unknown
        _ => {
            if el.stroke_style == "dotted" {
                // for dotted arrow caps, reduce the gap to make it more legible
                let dash = [1.5, 6.0 + (el.stroke_width - 1.0)];
                options.stroke_line_dash = Some(vec![dash[0], dash[1] - 1.0]);
            } else {
                // for solid/dashed, keep a solid arrow cap
                options.stroke_line_dash = None;
            }
            options.roughness = options.roughness.min(1.0);
            let (x2, y2, x3, y3, x4, y4) = (points[0], points[1], points[2], points[3], points[4], points[5]);
            let mut parts = vec![
                Part { drawable: generator.line(x3, y3, x2, y2, options), stroke, fill: None },
                Part { drawable: generator.line(x4, y4, x2, y2, options), stroke, fill: None },
            ];
            if arrowhead == "crowfoot_one_or_many" {
                let one = arrowhead_points(el, first, position, "crowfoot_one");
                parts.extend(crowfoot_one(one, options));
            }
            parts
        }
    }
}

/// Append the start and end arrowheads of `el` (an arrow) to `parts`; `parts[0]` is the line.
pub fn arrowhead_parts(
    el: &Element,
    parts: &mut Vec<Part>,
    generator: &Generator,
    options: &Options,
    stroke: Rgba,
    background: Rgba,
) {
    let mut options = options.clone();
    let start = el.start_arrowhead.as_deref();
    // A missing `endArrowhead` key means a plain arrow; an explicit null means none.
    let end = match &el.end_arrowhead {
        None => Some("arrow"),
        Some(v) => v.as_deref(),
    };
    // Heads are generated against the line's rough curve; keep a copy so pushing parts is simple.
    let line = parts[0].drawable.clone();
    if let Some(head) = start {
        let shapes = arrowhead_shapes(el, &line, Position::Start, head, generator, &mut options, stroke, background);
        parts.extend(shapes);
    }
    if let Some(head) = end {
        let shapes = arrowhead_shapes(el, &line, Position::End, head, generator, &mut options, stroke, background);
        parts.extend(shapes);
    }
}

#[cfg(test)]
mod tests {
    use crate::{linear::linear_parts, load_str, shape::ShapeContext};

    #[test]
    fn arrowhead_sits_on_the_line_end() {
        let scene = load_str(
            r##"{"type":"excalidraw","elements":[{"id":"a","type":"arrow","x":0,"y":0,"width":200,"height":0,"strokeColor":"#000",
              "strokeWidth":2,"roughness":0,"seed":3,"points":[[0,0],[200,0]],"startArrowhead":null,"endArrowhead":"arrow"}],"appState":{}}"##,
        )
        .unwrap();
        let ctx = ShapeContext { background: crate::color::Rgba::WHITE, scene: &scene };
        let parts = linear_parts(&scene.elements[0], &ctx);
        // the line and the two wings of the arrowhead
        assert_eq!(parts.len(), 3);
        for wing in &parts[1..] {
            let ops = &wing.drawable.sets[0].ops;
            let crate::rough::Op::BCurveTo(.., ex, ey) = ops[1] else { panic!("expected a curve") };
            // both wings end on the tip of the arrow
            assert!((ex - 200.0).abs() < 1e-6 && ey.abs() < 1e-6, "({ex}, {ey})");
        }
    }

    #[test]
    fn missing_end_arrowhead_key_means_arrow_but_null_means_none() {
        let make = |extra: &str| {
            let json = format!(
                r##"{{"type":"excalidraw","elements":[{{"id":"a","type":"arrow","x":0,"y":0,"width":100,"height":0,"seed":3,
                  "points":[[0,0],[100,0]]{extra}}}],"appState":{{}}}}"##
            );
            let scene = load_str(&json).unwrap();
            let ctx = ShapeContext { background: crate::color::Rgba::WHITE, scene: &scene };
            linear_parts(&scene.elements[0], &ctx).len()
        };
        assert_eq!(make(""), 3);
        assert_eq!(make(r#","endArrowhead":null"#), 1);
        assert_eq!(make(r#","endArrowhead":"triangle""#), 2);
    }

    #[test]
    fn elbow_corners_are_rounded() {
        use super::{PathSeg, elbow_arrow_segments};
        let segs = elbow_arrow_segments(&[[0.0, 0.0], [100.0, 0.0], [100.0, 60.0]], 16.0);
        assert_eq!(segs.first(), Some(&PathSeg::M(0.0, 0.0)));
        assert!(segs.contains(&PathSeg::Q(100.0, 0.0, 100.0, 16.0)));
        assert_eq!(segs.last(), Some(&PathSeg::L(100.0, 60.0)));
    }
}
