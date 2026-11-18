//! Port of the Rough.js pattern fillers Excalidraw exposes: hachure, cross-hatch, zigzag.

use super::{
    FillStyle, Op, OpSet, Options, Point, SetKind,
    hachure::{Line, hachure_lines},
    renderer::double_line_fill_ops,
};

fn line_length(l: &Line) -> f64 {
    ((l[0][0] - l[1][0]).powi(2) + (l[0][1] - l[1][1]).powi(2)).sqrt()
}

/// `polygonHachureLines` from `scan-line-hachure.ts`.
fn polygon_hachure_lines(polygons: &[Vec<Point>], o: &mut Options) -> Vec<Line> {
    let angle = o.hachure_angle + 90.0;
    let mut gap = o.hachure_gap;
    if gap < 0.0 {
        gap = o.stroke_width * 4.0;
    }
    gap = gap.max(0.1);
    let mut skip_offset = 1.0;
    if o.roughness >= 1.0 {
        // `(o.randomizer?.next() || Math.random()) > 0.7`
        let r = o.random_if_started().filter(|r| *r != 0.0).unwrap_or(0.5);
        if r > 0.7 {
            skip_offset = gap;
        }
    }
    hachure_lines(polygons, gap, angle, if skip_offset == 0.0 { 1.0 } else { skip_offset })
}

fn render_lines(lines: &[Line], o: &mut Options) -> Vec<Op> {
    let mut ops = Vec::new();
    for line in lines {
        ops.extend(double_line_fill_ops(line[0][0], line[0][1], line[1][0], line[1][1], o));
    }
    ops
}

fn hachure_ops(polygons: &[Vec<Point>], o: &mut Options) -> Vec<Op> {
    let lines = polygon_hachure_lines(polygons, o);
    render_lines(&lines, o)
}

pub fn get_filler_ops(polygons: &[Vec<Point>], o: &mut Options) -> OpSet {
    let ops = match o.fill_style {
        FillStyle::Zigzag => zigzag_ops(polygons, o),
        FillStyle::CrossHatch => {
            let mut ops = hachure_ops(polygons, o);
            let mut o2 = o.clone();
            o2.hachure_angle += 90.0;
            ops.extend(hachure_ops(polygons, &mut o2));
            ops
        }
        FillStyle::Hachure | FillStyle::Solid => hachure_ops(polygons, o),
    };
    OpSet { kind: SetKind::FillSketch, ops }
}

fn zigzag_ops(polygons: &[Vec<Point>], o: &mut Options) -> Vec<Op> {
    let mut gap = o.hachure_gap;
    if gap < 0.0 {
        gap = o.stroke_width * 4.0;
    }
    gap = gap.max(0.1);
    let mut o2 = o.clone();
    o2.hachure_gap = gap;
    let lines = polygon_hachure_lines(polygons, &mut o2);
    let zigzag_angle = (std::f64::consts::PI / 180.0) * o.hachure_angle;
    let mut zigzag_lines: Vec<Line> = Vec::new();
    let dgx = gap * 0.5 * zigzag_angle.cos();
    let dgy = gap * 0.5 * zigzag_angle.sin();
    for [p1, p2] in lines {
        if line_length(&[p1, p2]) != 0.0 {
            zigzag_lines.push([[p1[0] - dgx, p1[1] + dgy], p2]);
            zigzag_lines.push([[p1[0] + dgx, p1[1] - dgy], p2]);
        }
    }
    render_lines(&zigzag_lines, o)
}
