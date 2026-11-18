//! Freehand strokes: a port of `perfect-freehand` 1.2.0 (`getStroke`) with the options Excalidraw
//! 0.18.1 passes, plus `getFreeDrawSvgPath`.

use tiny_skia::{FillRule, PathBuilder};

use crate::{
    color::Rgba,
    display::StyledPath,
    model::Element,
    rough::{Generator, Options, simplify},
    shape::{Built, bounds_of, drawable_paths, generate_rough_options, rotate_point, to_bounds},
};

type V2 = [f64; 2];

fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: V2, s: f64) -> V2 {
    [a[0] * s, a[1] * s]
}
fn perp(a: V2) -> V2 {
    [a[1], -a[0]]
}
fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn neg(a: V2) -> V2 {
    [-a[0], -a[1]]
}
fn dist2(a: V2, b: V2) -> f64 {
    let d = sub(a, b);
    d[0] * d[0] + d[1] * d[1]
}
fn normalize(a: V2) -> V2 {
    let len = a[0].hypot(a[1]);
    [a[0] / len, a[1] / len]
}
/// `lrp(a, b, t)`: `a + (b - a) * t`.
fn lerp(a: V2, b: V2, t: f64) -> V2 {
    add(a, mul(sub(b, a), t))
}
/// Rotate `p` around `center` by `angle` radians.
fn rot(p: V2, center: V2, angle: f64) -> V2 {
    let (s, c) = angle.sin_cos();
    let (x, y) = (p[0] - center[0], p[1] - center[1]);
    [x * c - y * s + center[0], x * s + y * c + center[1]]
}

/// `[x, y, pressure]`; pressure is NaN when absent.
type Input = [f64; 3];

struct StrokePoint {
    point: V2,
    pressure: f64,
    vector: V2,
    distance: f64,
    running_length: f64,
}

const RATE_OF_PRESSURE_CHANGE: f64 = 0.275;
const FIXED_PI: f64 = std::f64::consts::PI + 1e-4;

struct StrokeOptions {
    size: f64,
    thinning: f64,
    smoothing: f64,
    streamline: f64,
    simulate_pressure: bool,
    last: bool,
    easing: fn(f64) -> f64,
}

fn ease_out_sine(t: f64) -> f64 {
    (t * std::f64::consts::PI / 2.0).sin()
}

/// `getStrokePoints`.
fn stroke_points(points: &[Input], o: &StrokeOptions) -> Vec<StrokePoint> {
    if points.is_empty() {
        return Vec::new();
    }
    let t = 0.15 + (1.0 - o.streamline) * 0.85;
    let mut pts: Vec<Input> = points.to_vec();
    if pts.len() == 2 {
        let last = pts[1];
        pts.truncate(1);
        for i in 1..5 {
            let p = lerp([pts[0][0], pts[0][1]], [last[0], last[1]], i as f64 / 4.0);
            pts.push([p[0], p[1], f64::NAN]);
        }
    }
    if pts.len() == 1 {
        let p = pts[0];
        pts.push([p[0] + 1.0, p[1] + 1.0, p[2]]);
    }
    let pressure_or = |p: f64, default: f64| if p >= 0.0 { p } else { default };

    let mut out = vec![StrokePoint {
        point: [pts[0][0], pts[0][1]],
        pressure: pressure_or(pts[0][2], 0.25),
        vector: [1.0, 1.0],
        distance: 0.0,
        running_length: 0.0,
    }];
    let mut has_reached_minimum_length = false;
    let mut running_length = 0.0;
    let max = pts.len() - 1;
    for (i, input) in pts.iter().enumerate().skip(1) {
        let point = if o.last && i == max {
            [input[0], input[1]]
        } else {
            lerp(out.last().unwrap().point, [input[0], input[1]], t)
        };
        let prev = out.last().unwrap();
        if prev.point == point {
            continue;
        }
        let distance = (point[1] - prev.point[1]).hypot(point[0] - prev.point[0]);
        running_length += distance;
        if i < max && !has_reached_minimum_length {
            if running_length < o.size {
                continue;
            }
            has_reached_minimum_length = true;
        }
        let vector = normalize(sub(prev.point, point));
        out.push(StrokePoint { point, pressure: pressure_or(input[2], 0.5), vector, distance, running_length });
    }
    out[0].vector = out.get(1).map_or([0.0, 0.0], |p| p.vector);
    out
}

fn stroke_size(size: f64, thinning: f64, pressure: f64, easing: fn(f64) -> f64) -> f64 {
    size * easing(0.5 - thinning * (0.5 - pressure))
}

/// `getStrokeOutlinePoints` with default caps and no tapering.
fn stroke_outline(points: &[StrokePoint], o: &StrokeOptions) -> Vec<V2> {
    let size = o.size;
    if points.is_empty() || size <= 0.0 {
        return Vec::new();
    }
    let total_length = points.last().unwrap().running_length;
    let min_distance = (size * o.smoothing).powi(2);
    let mut left: Vec<V2> = Vec::new();
    let mut right: Vec<V2> = Vec::new();

    let mut prev_pressure = points.iter().take(10).fold(points[0].pressure, |acc, curr| {
        let mut pressure = curr.pressure;
        if o.simulate_pressure {
            let sp = (curr.distance / size).min(1.0);
            let rp = (1.0 - sp).min(1.0);
            pressure = (acc + (rp - acc) * (sp * RATE_OF_PRESSURE_CHANGE)).min(1.0);
        }
        (acc + pressure) / 2.0
    });
    let mut radius = stroke_size(size, o.thinning, points.last().unwrap().pressure, o.easing);
    let mut first_radius: Option<f64> = None;
    let mut prev_vector = points[0].vector;
    let mut pl = points[0].point;
    let mut pr = pl;
    let mut tl;
    let mut tr;
    let mut is_prev_sharp = false;

    let len = points.len();
    for i in 0..len {
        let mut pressure = points[i].pressure;
        let (point, vector, distance, running_length) =
            (points[i].point, points[i].vector, points[i].distance, points[i].running_length);
        if i < len - 1 && total_length - running_length < 3.0 {
            continue;
        }
        if o.thinning != 0.0 {
            if o.simulate_pressure {
                let sp = (distance / size).min(1.0);
                let rp = (1.0 - sp).min(1.0);
                pressure = (prev_pressure + (rp - prev_pressure) * (sp * RATE_OF_PRESSURE_CHANGE)).min(1.0);
            }
            radius = stroke_size(size, o.thinning, pressure, o.easing);
        } else {
            radius = size / 2.0;
        }
        if first_radius.is_none() {
            first_radius = Some(radius);
        }
        // no taper: the start and end factors are 1
        radius = (radius * 1.0f64).max(0.01);

        let next_vector = if i < len - 1 { points[i + 1].vector } else { points[i].vector };
        let next_dpr = if i < len - 1 { dot(vector, next_vector) } else { 1.0 };
        let prev_dpr = dot(vector, prev_vector);
        let is_point_sharp = prev_dpr < 0.0 && !is_prev_sharp;
        let is_next_sharp = next_dpr < 0.0;

        if is_point_sharp || is_next_sharp {
            let offset = mul(perp(prev_vector), radius);
            let step = 1.0 / 13.0;
            let mut t = 0.0;
            tl = pl;
            tr = pr;
            while t <= 1.0 {
                tl = rot(sub(point, offset), point, FIXED_PI * t);
                left.push(tl);
                tr = rot(add(point, offset), point, FIXED_PI * -t);
                right.push(tr);
                t += step;
            }
            pl = tl;
            pr = tr;
            if is_next_sharp {
                is_prev_sharp = true;
            }
            continue;
        }
        is_prev_sharp = false;

        if i == len - 1 {
            let offset = mul(perp(vector), radius);
            left.push(sub(point, offset));
            right.push(add(point, offset));
            continue;
        }

        let offset = mul(perp(lerp(next_vector, vector, next_dpr)), radius);
        tl = sub(point, offset);
        if i <= 1 || dist2(pl, tl) > min_distance {
            left.push(tl);
            pl = tl;
        }
        tr = add(point, offset);
        if i <= 1 || dist2(pr, tr) > min_distance {
            right.push(tr);
            pr = tr;
        }
        prev_pressure = pressure;
        prev_vector = vector;
    }

    let first_point = [points[0].point[0], points[0].point[1]];
    let last_point =
        if len > 1 { [points[len - 1].point[0], points[len - 1].point[1]] } else { add(points[0].point, [1.0, 1.0]) };

    let mut start_cap: Vec<V2> = Vec::new();
    let mut end_cap: Vec<V2> = Vec::new();
    if len == 1 {
        // a single point: a dot (no tapering is configured, so this always applies)
        let r = first_radius.filter(|r| *r != 0.0).unwrap_or(radius);
        let start = add(first_point, mul(normalize(perp(sub(first_point, last_point))), -r));
        let mut dot_points = Vec::new();
        let step = 1.0 / 13.0;
        let mut t = step;
        while t <= 1.0 {
            dot_points.push(rot(start, first_point, FIXED_PI * 2.0 * t));
            t += step;
        }
        return dot_points;
    } else {
        let step = 1.0 / 13.0;
        let mut t = step;
        while t <= 1.0 {
            start_cap.push(rot(right[0], first_point, FIXED_PI * t));
            t += step;
        }
        let direction = perp(neg(points[len - 1].vector));
        let start_point = add(last_point, mul(direction, radius));
        let step = 1.0 / 29.0;
        let mut t = step;
        while t < 1.0 {
            end_cap.push(rot(start_point, last_point, FIXED_PI * 3.0 * t));
            t += step;
        }
    }

    right.reverse();
    let mut out = left;
    out.extend(end_cap);
    out.extend(right);
    out.extend(start_cap);
    out
}

/// `getStroke`.
fn get_stroke(points: &[Input], o: &StrokeOptions) -> Vec<V2> {
    stroke_outline(&stroke_points(points, o), o)
}

/// Truncate to two decimals the way Excalidraw's `TO_FIXED_PRECISION` regex does.
fn trunc2(v: f64) -> f32 {
    ((v * 100.0).trunc() / 100.0) as f32
}

/// `getSvgPathFromStroke`: quadratic segments through the midpoints of the outline.
fn outline_path(points: &[V2]) -> Option<tiny_skia::Path> {
    if points.is_empty() {
        return None;
    }
    let med = |a: V2, b: V2| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let mut pb = PathBuilder::new();
    pb.move_to(trunc2(points[0][0]), trunc2(points[0][1]));
    let max = points.len() - 1;
    for (i, p) in points.iter().enumerate() {
        let end = if i == max { med(*p, points[0]) } else { med(*p, points[i + 1]) };
        pb.quad_to(trunc2(p[0]), trunc2(p[1]), trunc2(end[0]), trunc2(end[1]));
    }
    pb.line_to(trunc2(points[0][0]), trunc2(points[0][1]));
    pb.close();
    pb.finish()
}

pub fn build_freedraw(el: &Element) -> Option<Built> {
    let input: Vec<Input> = if el.simulate_pressure {
        el.points.iter().map(|p| [p[0], p[1], f64::NAN]).collect()
    } else if el.points.is_empty() {
        vec![[0.0, 0.0, 0.5]]
    } else {
        el.points
            .iter()
            .enumerate()
            .map(|(i, p)| [p[0], p[1], el.pressures.get(i).copied().unwrap_or(f64::NAN)])
            .collect()
    };
    let opts = StrokeOptions {
        size: el.stroke_width * 4.25,
        thinning: 0.6,
        smoothing: 0.5,
        streamline: 0.5,
        simulate_pressure: el.simulate_pressure,
        last: el.last_committed_point.is_some(),
        easing: ease_out_sine,
    };
    let outline = get_stroke(&input, &opts);

    let (mut options, stroke, fill): (Options, Rgba, Option<Rgba>) = generate_rough_options(el, false);
    let mut paths: Vec<StyledPath> = Vec::new();

    // (1) background fill of closed strokes: a rough curve through the simplified points
    if fill.is_some() && crate::shape::is_path_a_loop(&el.points) {
        let simplified = simplify(&el.points, 0.75);
        options.has_stroke = false;
        let drawable = Generator::new().curve(&simplified, &options);
        paths.extend(drawable_paths(&drawable, stroke, fill));
    }

    // (2) the stroke itself, filled with the stroke colour
    if let Some(path) = outline_path(&outline) {
        paths.push(StyledPath { path, fill: Some((stroke, FillRule::Winding)), stroke: None });
    }

    // `getFreeDrawElementAbsoluteCoords`: bounds of the points.
    let pts: Vec<(f64, f64)> =
        if el.points.is_empty() { vec![(0.0, 0.0)] } else { el.points.iter().map(|p| (p[0], p[1])).collect() };
    let b = bounds_of(&pts);
    let center = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let rotated: Vec<(f64, f64)> = pts.iter().map(|p| rotate_point(*p, center, el.angle)).collect();
    let rb = bounds_of(&rotated);

    Some(Built {
        paths,
        knockout: None,
        image: None,
        origin: (el.x, el.y),
        angle: el.angle,
        center,
        opacity: el.opacity_fraction(),
        export_bounds: to_bounds([rb[0] + el.x, rb[1] + el.y, rb[2] + el.x, rb[3] + el.y]),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Outlines captured from the real perfect-freehand 1.2.0 (`tools/rough-reference`).
    #[test]
    fn outline_matches_perfect_freehand() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../tests/data/freehand_reference.json")).unwrap();
        for case in &cases {
            let name = case["name"].as_str().unwrap();
            let simulate = case["simulatePressure"].as_bool().unwrap();
            let input: Vec<Input> = case["points"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let pressure = if simulate { f64::NAN } else { case["pressures"][i].as_f64().unwrap() };
                    [p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), pressure]
                })
                .collect();
            let opts = StrokeOptions {
                size: case["strokeWidth"].as_f64().unwrap() * 4.25,
                thinning: 0.6,
                smoothing: 0.5,
                streamline: 0.5,
                simulate_pressure: simulate,
                last: case["last"].as_bool().unwrap(),
                easing: ease_out_sine,
            };
            let ours = get_stroke(&input, &opts);
            let expected = case["outline"].as_array().unwrap();
            assert_eq!(ours.len(), expected.len(), "{name}: outline length");
            for (i, (a, b)) in ours.iter().zip(expected).enumerate() {
                for k in 0..2 {
                    let e = b[k].as_f64().unwrap();
                    assert!((a[k] - e).abs() < 1e-6, "{name}: point {i}[{k}] = {} expected {e}", a[k]);
                }
            }
        }
    }
}
