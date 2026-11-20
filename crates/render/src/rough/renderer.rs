//! Port of Rough.js `renderer.ts`.

use std::f64::consts::PI;

use super::{Op, OpSet, Options, Point, SetKind, fill::get_filler_ops, path::NSeg};

pub fn line(x1: f64, y1: f64, x2: f64, y2: f64, o: &mut Options) -> OpSet {
    OpSet { kind: SetKind::Path, ops: double_line(x1, y1, x2, y2, o, false) }
}

pub fn linear_path(points: &[Point], close: bool, o: &mut Options) -> OpSet {
    let len = points.len();
    if len > 2 {
        let mut ops = Vec::new();
        for i in 0..len - 1 {
            ops.extend(double_line(points[i][0], points[i][1], points[i + 1][0], points[i + 1][1], o, false));
        }
        if close {
            ops.extend(double_line(points[len - 1][0], points[len - 1][1], points[0][0], points[0][1], o, false));
        }
        OpSet { kind: SetKind::Path, ops }
    } else if len == 2 {
        line(points[0][0], points[0][1], points[1][0], points[1][1], o)
    } else {
        OpSet { kind: SetKind::Path, ops: Vec::new() }
    }
}

pub fn polygon(points: &[Point], o: &mut Options) -> OpSet {
    linear_path(points, true, o)
}

pub fn rectangle(x: f64, y: f64, width: f64, height: f64, o: &mut Options) -> OpSet {
    let points = [[x, y], [x + width, y], [x + width, y + height], [x, y + height]];
    polygon(&points, o)
}

pub fn curve(points: &[Point], o: &mut Options) -> OpSet {
    let mut o1 = curve_with_offset(points, 1.0 * (1.0 + o.roughness * 0.2), o);
    if !o.disable_multi_stroke {
        let mut alt = o.clone_alter_seed();
        let o2 = curve_with_offset(points, 1.5 * (1.0 + o.roughness * 0.22), &mut alt);
        o1.extend(o2);
    }
    OpSet { kind: SetKind::Path, ops: o1 }
}

pub struct EllipseParams {
    pub increment: f64,
    pub rx: f64,
    pub ry: f64,
}

pub struct EllipseResult {
    pub estimated_points: Vec<Point>,
    pub opset: OpSet,
}

/// Most steps round an ellipse (Rough.js has no limit). With the default `curveStepCount` of 9 it
/// is reached at an RMS radius of about 39 million units, so real drawings never get near it; it
/// keeps a file-supplied absurd size (or an infinite circumference estimate) from making the step
/// zero and the point loop endless.
const MAX_ELLIPSE_STEPS: f64 = 10_000.0;

/// Most iterations of one point loop in [`compute_ellipse_points`]: a step count of
/// [`MAX_ELLIPSE_STEPS`] at the quarter step the roughness-0 loop uses, plus slack. It only bites
/// when the angle stops advancing (a huge file-supplied roughness pushes the start angle so far
/// that `angle + increment == angle`).
const MAX_ELLIPSE_LOOP: usize = 4 * MAX_ELLIPSE_STEPS as usize + 8;

pub fn generate_ellipse_params(width: f64, height: f64, o: &mut Options) -> EllipseParams {
    let psq = (PI * 2.0 * (((width / 2.0).powi(2) + (height / 2.0).powi(2)) / 2.0).sqrt()).sqrt();
    let step_count = o.curve_step_count.max(o.curve_step_count / 200f64.sqrt() * psq).ceil().min(MAX_ELLIPSE_STEPS);
    let increment = (PI * 2.0) / step_count;
    let mut rx = (width / 2.0).abs();
    let mut ry = (height / 2.0).abs();
    let curve_fit_randomness = 1.0 - o.curve_fitting;
    rx += offset_opt(rx * curve_fit_randomness, o, 1.0);
    ry += offset_opt(ry * curve_fit_randomness, o, 1.0);
    EllipseParams { increment, rx, ry }
}

pub fn ellipse_with_params(x: f64, y: f64, o: &mut Options, p: &EllipseParams) -> EllipseResult {
    // The argument evaluation order matters: `_offset(0.1, _offset(0.4, 1, o), o)`.
    let inner = offset(0.4, 1.0, o, 1.0);
    let overlap = p.increment * offset(0.1, inner, o, 1.0);
    let (ap1, cp1) = compute_ellipse_points(p.increment, x, y, p.rx, p.ry, 1.0, overlap, o);
    let mut o1 = curve_ops(&ap1, None, o);
    if !o.disable_multi_stroke && o.roughness != 0.0 {
        let (ap2, _) = compute_ellipse_points(p.increment, x, y, p.rx, p.ry, 1.5, 0.0, o);
        let o2 = curve_ops(&ap2, None, o);
        o1.extend(o2);
    }
    EllipseResult { estimated_points: cp1, opset: OpSet { kind: SetKind::Path, ops: o1 } }
}

/// `svgPath`: only absolute-normalised `M`, `L`, `C`, `Z` segments reach this point.
pub fn svg_path(segments: &[NSeg], o: &mut Options) -> OpSet {
    let mut ops = Vec::new();
    let mut first = [0.0, 0.0];
    let mut current = [0.0, 0.0];
    for seg in segments {
        match *seg {
            NSeg::M(x, y) => {
                current = [x, y];
                first = [x, y];
            }
            NSeg::L(x, y) => {
                ops.extend(double_line(current[0], current[1], x, y, o, false));
                current = [x, y];
            }
            NSeg::C(x1, y1, x2, y2, x, y) => {
                ops.extend(bezier_to(x1, y1, x2, y2, x, y, current, o));
                current = [x, y];
            }
            NSeg::Z => {
                ops.extend(double_line(current[0], current[1], first[0], first[1], o, false));
                current = first;
            }
        }
    }
    OpSet { kind: SetKind::Path, ops }
}

pub fn solid_fill_polygon(polygons: &[Vec<Point>], o: &mut Options) -> OpSet {
    let mut ops = Vec::new();
    for points in polygons {
        if !points.is_empty() {
            let off = o.max_randomness_offset;
            let len = points.len();
            if len > 2 {
                let x = points[0][0] + offset_opt(off, o, 1.0);
                let y = points[0][1] + offset_opt(off, o, 1.0);
                ops.push(Op::Move(x, y));
                for p in &points[1..len] {
                    let x = p[0] + offset_opt(off, o, 1.0);
                    let y = p[1] + offset_opt(off, o, 1.0);
                    ops.push(Op::LineTo(x, y));
                }
            }
        }
    }
    OpSet { kind: SetKind::FillPath, ops }
}

pub fn pattern_fill_polygons(polygons: &[Vec<Point>], o: &mut Options) -> OpSet {
    get_filler_ops(polygons, o)
}

pub(super) fn offset(min: f64, max: f64, o: &mut Options, roughness_gain: f64) -> f64 {
    o.roughness * roughness_gain * (o.random() * (max - min) + min)
}

pub(super) fn offset_opt(x: f64, o: &mut Options, roughness_gain: f64) -> f64 {
    offset(-x, x, o, roughness_gain)
}

/// `doubleLineFillOps`.
pub(super) fn double_line_fill_ops(x1: f64, y1: f64, x2: f64, y2: f64, o: &mut Options) -> Vec<Op> {
    double_line(x1, y1, x2, y2, o, true)
}

fn double_line(x1: f64, y1: f64, x2: f64, y2: f64, o: &mut Options, filling: bool) -> Vec<Op> {
    let single_stroke = if filling { o.disable_multi_stroke_fill } else { o.disable_multi_stroke };
    let mut o1 = line_ops(x1, y1, x2, y2, o, true, false);
    if single_stroke {
        return o1;
    }
    let o2 = line_ops(x1, y1, x2, y2, o, true, true);
    o1.extend(o2);
    o1
}

fn line_ops(x1: f64, y1: f64, x2: f64, y2: f64, o: &mut Options, move_: bool, overlay: bool) -> Vec<Op> {
    let length_sq = (x1 - x2).powi(2) + (y1 - y2).powi(2);
    let length = length_sq.sqrt();
    let roughness_gain = if length < 200.0 {
        1.0
    } else if length > 500.0 {
        0.4
    } else {
        (-0.0016668) * length + 1.233334
    };

    let mut off = o.max_randomness_offset;
    if off * off * 100.0 > length_sq {
        off = length / 10.0;
    }
    let half_offset = off / 2.0;
    let diverge_point = 0.2 + o.random() * 0.2;
    let mut mid_disp_x = o.bowing * o.max_randomness_offset * (y2 - y1) / 200.0;
    let mut mid_disp_y = o.bowing * o.max_randomness_offset * (x1 - x2) / 200.0;
    mid_disp_x = offset_opt(mid_disp_x, o, roughness_gain);
    mid_disp_y = offset_opt(mid_disp_y, o, roughness_gain);

    let mut ops = Vec::new();
    let preserve = o.preserve_vertices;

    if move_ {
        if overlay {
            let dx = if preserve { 0.0 } else { offset_opt(half_offset, o, roughness_gain) };
            let dy = if preserve { 0.0 } else { offset_opt(half_offset, o, roughness_gain) };
            ops.push(Op::Move(x1 + dx, y1 + dy));
        } else {
            let dx = if preserve { 0.0 } else { offset_opt(off, o, roughness_gain) };
            let dy = if preserve { 0.0 } else { offset_opt(off, o, roughness_gain) };
            ops.push(Op::Move(x1 + dx, y1 + dy));
        }
    }

    let spread = if overlay { half_offset } else { off };
    let c1x = mid_disp_x + x1 + (x2 - x1) * diverge_point + offset_opt(spread, o, roughness_gain);
    let c1y = mid_disp_y + y1 + (y2 - y1) * diverge_point + offset_opt(spread, o, roughness_gain);
    let c2x = mid_disp_x + x1 + 2.0 * (x2 - x1) * diverge_point + offset_opt(spread, o, roughness_gain);
    let c2y = mid_disp_y + y1 + 2.0 * (y2 - y1) * diverge_point + offset_opt(spread, o, roughness_gain);
    let ex = x2 + if preserve { 0.0 } else { offset_opt(spread, o, roughness_gain) };
    let ey = y2 + if preserve { 0.0 } else { offset_opt(spread, o, roughness_gain) };
    ops.push(Op::BCurveTo(c1x, c1y, c2x, c2y, ex, ey));
    ops
}

fn curve_with_offset(points: &[Point], off: f64, o: &mut Options) -> Vec<Op> {
    let mut ps: Vec<Point> = Vec::with_capacity(points.len() + 2);
    for _ in 0..2 {
        let x = points[0][0] + offset_opt(off, o, 1.0);
        let y = points[0][1] + offset_opt(off, o, 1.0);
        ps.push([x, y]);
    }
    for i in 1..points.len() {
        let x = points[i][0] + offset_opt(off, o, 1.0);
        let y = points[i][1] + offset_opt(off, o, 1.0);
        ps.push([x, y]);
        if i == points.len() - 1 {
            let x = points[i][0] + offset_opt(off, o, 1.0);
            let y = points[i][1] + offset_opt(off, o, 1.0);
            ps.push([x, y]);
        }
    }
    curve_ops(&ps, None, o)
}

fn curve_ops(points: &[Point], close_point: Option<Point>, o: &mut Options) -> Vec<Op> {
    let len = points.len();
    let mut ops = Vec::new();
    if len > 3 {
        let s = 1.0 - o.curve_tightness;
        ops.push(Op::Move(points[1][0], points[1][1]));
        let mut i = 1;
        while i + 2 < len {
            let p = points[i];
            let b1 = [
                p[0] + (s * points[i + 1][0] - s * points[i - 1][0]) / 6.0,
                p[1] + (s * points[i + 1][1] - s * points[i - 1][1]) / 6.0,
            ];
            let b2 = [
                points[i + 1][0] + (s * points[i][0] - s * points[i + 2][0]) / 6.0,
                points[i + 1][1] + (s * points[i][1] - s * points[i + 2][1]) / 6.0,
            ];
            let b3 = [points[i + 1][0], points[i + 1][1]];
            ops.push(Op::BCurveTo(b1[0], b1[1], b2[0], b2[1], b3[0], b3[1]));
            i += 1;
        }
        if let Some(cp) = close_point {
            let ro = o.max_randomness_offset;
            let x = cp[0] + offset_opt(ro, o, 1.0);
            let y = cp[1] + offset_opt(ro, o, 1.0);
            ops.push(Op::LineTo(x, y));
        }
    } else if len == 3 {
        ops.push(Op::Move(points[1][0], points[1][1]));
        ops.push(Op::BCurveTo(points[1][0], points[1][1], points[2][0], points[2][1], points[2][0], points[2][1]));
    } else if len == 2 {
        ops.extend(double_line(points[0][0], points[0][1], points[1][0], points[1][1], o, false));
    }
    ops
}

#[allow(clippy::too_many_arguments)]
fn compute_ellipse_points(
    increment: f64,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    offset: f64,
    overlap: f64,
    o: &mut Options,
) -> (Vec<Point>, Vec<Point>) {
    let core_only = o.roughness == 0.0;
    let mut core_points: Vec<Point> = Vec::new();
    let mut all_points: Vec<Point> = Vec::new();

    if core_only {
        let increment = increment / 4.0;
        all_points.push([cx + rx * (-increment).cos(), cy + ry * (-increment).sin()]);
        let mut angle = 0.0;
        while angle <= PI * 2.0 && core_points.len() < MAX_ELLIPSE_LOOP {
            let p = [cx + rx * angle.cos(), cy + ry * angle.sin()];
            core_points.push(p);
            all_points.push(p);
            angle += increment;
        }
        all_points.push([cx + rx * 0f64.cos(), cy + ry * 0f64.sin()]);
        all_points.push([cx + rx * increment.cos(), cy + ry * increment.sin()]);
    } else {
        // Rough.js starts from a control point 10% inside the outline and ends on points 2% and 10%
        // inside it, which curls each stroke's end inward. Without hooks those points sit on the
        // outline, the last one past the end so the stroke carries on round. The random offsets are
        // drawn the same either way, so nothing else about the drawing changes.
        let (inner, end_in, end_ctrl) = if o.ellipse_hooks { (0.9, 0.98, 0.5) } else { (1.0, 1.0, 1.5) };
        let rad_offset = offset_opt(0.5, o, 1.0) - PI / 2.0;
        {
            let x = offset_opt(offset, o, 1.0) + cx + inner * rx * (rad_offset - increment).cos();
            let y = offset_opt(offset, o, 1.0) + cy + inner * ry * (rad_offset - increment).sin();
            all_points.push([x, y]);
        }
        let end_angle = PI * 2.0 + rad_offset - 0.01;
        let mut angle = rad_offset;
        while angle < end_angle && core_points.len() < MAX_ELLIPSE_LOOP {
            let x = offset_opt(offset, o, 1.0) + cx + rx * angle.cos();
            let y = offset_opt(offset, o, 1.0) + cy + ry * angle.sin();
            let p = [x, y];
            core_points.push(p);
            all_points.push(p);
            angle += increment;
        }
        {
            let x = offset_opt(offset, o, 1.0) + cx + rx * (rad_offset + PI * 2.0 + overlap * 0.5).cos();
            let y = offset_opt(offset, o, 1.0) + cy + ry * (rad_offset + PI * 2.0 + overlap * 0.5).sin();
            all_points.push([x, y]);
        }
        {
            let x = offset_opt(offset, o, 1.0) + cx + end_in * rx * (rad_offset + overlap).cos();
            let y = offset_opt(offset, o, 1.0) + cy + end_in * ry * (rad_offset + overlap).sin();
            all_points.push([x, y]);
        }
        {
            let angle = rad_offset + overlap * end_ctrl;
            let x = offset_opt(offset, o, 1.0) + cx + inner * rx * angle.cos();
            let y = offset_opt(offset, o, 1.0) + cy + inner * ry * angle.sin();
            all_points.push([x, y]);
        }
    }
    (all_points, core_points)
}

#[allow(clippy::too_many_arguments)]
fn bezier_to(x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64, current: Point, o: &mut Options) -> Vec<Op> {
    let mut ops = Vec::new();
    let base = if o.max_randomness_offset != 0.0 { o.max_randomness_offset } else { 1.0 };
    let ros = [base, base + 0.3];
    let iterations = if o.disable_multi_stroke { 1 } else { 2 };
    let preserve = o.preserve_vertices;
    for (i, &ro) in ros.iter().enumerate().take(iterations) {
        if i == 0 {
            ops.push(Op::Move(current[0], current[1]));
        } else {
            let dx = if preserve { 0.0 } else { offset_opt(ros[0], o, 1.0) };
            let dy = if preserve { 0.0 } else { offset_opt(ros[0], o, 1.0) };
            ops.push(Op::Move(current[0] + dx, current[1] + dy));
        }
        let f = if preserve {
            [x, y]
        } else {
            let fx = x + offset_opt(ro, o, 1.0);
            let fy = y + offset_opt(ro, o, 1.0);
            [fx, fy]
        };
        let a = x1 + offset_opt(ro, o, 1.0);
        let b = y1 + offset_opt(ro, o, 1.0);
        let c = x2 + offset_opt(ro, o, 1.0);
        let d = y2 + offset_opt(ro, o, 1.0);
        ops.push(Op::BCurveTo(a, b, c, d, f[0], f[1]));
    }
    ops
}

#[cfg(test)]
mod ellipse_end_tests {
    use super::*;

    /// The points of one rough ellipse stroke (a tiny roughness, so the random offsets don't move
    /// them), how far inside the ellipse the deepest one is (0 = on it, as a fraction of the
    /// radius), and the next random number after drawing them.
    fn stroke(hooks: bool) -> (Vec<Point>, f64, f64) {
        let mut o = Options { seed: 7.0, roughness: 1e-9, ellipse_hooks: hooks, ..Options::default() };
        let (rx, ry) = (400.0, 300.0);
        let (points, _) = compute_ellipse_points(0.3, 0.0, 0.0, rx, ry, 1.0, 0.05, &mut o);
        let depth = points.iter().map(|p| 1.0 - ((p[0] / rx).powi(2) + (p[1] / ry).powi(2)).sqrt()).fold(0.0, f64::max);
        (points, depth, o.random())
    }

    #[test]
    fn without_hooks_the_stroke_ends_on_the_ellipse_and_nothing_else_changes() {
        let (hooked, hooked_depth, hooked_next) = stroke(true);
        let (smooth, smooth_depth, smooth_next) = stroke(false);
        assert!(hooked_depth > 0.05, "Rough.js' ends curl 10% inside: {hooked_depth}");
        assert!(smooth_depth < 1e-6, "every point on the ellipse: {smooth_depth}");
        assert_eq!(hooked.len(), smooth.len());
        assert_eq!(hooked[1..hooked.len() - 3], smooth[1..smooth.len() - 3], "the outline itself is the same");
        assert_eq!(hooked_next, smooth_next, "the same random numbers were drawn");
    }
}
