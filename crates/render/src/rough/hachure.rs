//! Port of `hachure-fill` 0.5.2 (`hachureLines`).

use super::Point;

pub type Line = [Point; 2];

fn rotate_points(points: &mut [Point], degrees: f64) {
    let angle = (PI_OVER_180) * degrees;
    let (cos, sin) = (angle.cos(), angle.sin());
    for p in points.iter_mut() {
        let [x, y] = *p;
        // rotation centre is always (0, 0) here
        p[0] = (x * cos) - (y * sin);
        p[1] = (x * sin) + (y * cos);
    }
}

const PI_OVER_180: f64 = std::f64::consts::PI / 180.0;

#[derive(Clone, Copy)]
struct Edge {
    ymin: f64,
    ymax: f64,
    x: f64,
    islope: f64,
}

pub fn hachure_lines(polygons: &[Vec<Point>], hachure_gap: f64, hachure_angle: f64, step_offset: f64) -> Vec<Line> {
    let angle = hachure_angle;
    let gap = hachure_gap.max(0.1);
    let mut polygon_list: Vec<Vec<Point>> = polygons.to_vec();
    if angle != 0.0 {
        for polygon in polygon_list.iter_mut() {
            rotate_points(polygon, angle);
        }
    }
    let mut lines = straight_hachure_lines(&polygon_list, gap, step_offset);
    if angle != 0.0 {
        // Rough.js also rotates the input polygons back (which only matters for the float drift of
        // the caller's copy); the lines are rotated back with the same transform.
        let mut flat: Vec<Point> = lines.iter().flat_map(|l| l.iter().copied()).collect();
        rotate_points(&mut flat, -angle);
        for (i, line) in lines.iter_mut().enumerate() {
            line[0] = flat[i * 2];
            line[1] = flat[i * 2 + 1];
        }
    }
    lines
}

fn straight_hachure_lines(polygons: &[Vec<Point>], gap: f64, step_offset: f64) -> Vec<Line> {
    let mut vertex_array: Vec<Vec<Point>> = Vec::new();
    for polygon in polygons {
        let mut vertices = polygon.clone();
        if vertices.is_empty() {
            continue;
        }
        if vertices[0] != vertices[vertices.len() - 1] {
            vertices.push([vertices[0][0], vertices[0][1]]);
        }
        if vertices.len() > 2 {
            vertex_array.push(vertices);
        }
    }

    let mut lines: Vec<Line> = Vec::new();
    let gap = gap.max(0.1);

    // Sorted edges table.
    let mut edges: Vec<Edge> = Vec::new();
    for vertices in &vertex_array {
        for i in 0..vertices.len() - 1 {
            let p1 = vertices[i];
            let p2 = vertices[i + 1];
            if p1[1] != p2[1] {
                let ymin = p1[1].min(p2[1]);
                edges.push(Edge {
                    ymin,
                    ymax: p1[1].max(p2[1]),
                    x: if ymin == p1[1] { p1[0] } else { p2[0] },
                    islope: (p2[0] - p1[0]) / (p2[1] - p1[1]),
                });
            }
        }
    }

    // JS Array.prototype.sort is stable; `sort_by` is stable as well.
    edges.sort_by(|e1, e2| {
        use std::cmp::Ordering::*;
        if e1.ymin < e2.ymin {
            return Less;
        }
        if e1.ymin > e2.ymin {
            return Greater;
        }
        if e1.x < e2.x {
            return Less;
        }
        if e1.x > e2.x {
            return Greater;
        }
        if e1.ymax == e2.ymax {
            return Equal;
        }
        if (e1.ymax - e2.ymax) / (e1.ymax - e2.ymax).abs() < 0.0 { Less } else { Greater }
    });
    if edges.is_empty() {
        return lines;
    }
    // hachure-fill scans every `step_offset` (usually 1 unit) from the top to the bottom with no
    // limit; a file-supplied shape millions of units tall (or with a non-finite size) is left unfilled.
    let top = edges[0].ymin;
    let bottom = edges.iter().fold(f64::NEG_INFINITY, |m, e| m.max(e.ymax));
    let scans = (bottom - top) / step_offset;
    if scans.is_nan() || scans > MAX_SCAN_STEPS as f64 {
        return Vec::new();
    }

    let mut active: Vec<(f64, Edge)> = Vec::new();
    let mut y = edges[0].ymin;
    let mut iteration: u64 = 0;
    let mut edges: std::collections::VecDeque<Edge> = edges.into();
    while !active.is_empty() || !edges.is_empty() {
        if !edges.is_empty() {
            let mut ix: i64 = -1;
            for (i, e) in edges.iter().enumerate() {
                if e.ymin > y {
                    break;
                }
                ix = i as i64;
            }
            for _ in 0..(ix + 1) {
                let edge = edges.pop_front().unwrap();
                active.push((y, edge));
            }
        }
        active.retain(|(_, e)| e.ymax > y);
        active.sort_by(|a, b| {
            if a.1.x == b.1.x {
                std::cmp::Ordering::Equal
            } else if a.1.x < b.1.x {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        });

        if (step_offset != 1.0 || (iteration as f64 % gap) == 0.0) && active.len() > 1 {
            let mut i = 0;
            while i < active.len() {
                let nexti = i + 1;
                if nexti >= active.len() {
                    break;
                }
                let ce = active[i].1;
                let ne = active[nexti].1;
                lines.push([[js_round(ce.x), y], [js_round(ne.x), y]]);
                i += 2;
            }
        }
        y += step_offset;
        for (_, e) in active.iter_mut() {
            e.x += step_offset * e.islope;
        }
        iteration += 1;
        // Far from the origin `y += step_offset` can stop advancing, and many crossing edges can
        // emit many lines per scan line: give up on the fill rather than loop or allocate without end.
        if iteration > 2 * MAX_SCAN_STEPS || lines.len() > MAX_LINES {
            return Vec::new();
        }
    }
    lines
}

/// Most scan lines one fill may take (hachure-fill has no limit): a shape a million units tall at
/// the usual step of 1. Real drawings are a few thousand to a hundred thousand units across.
const MAX_SCAN_STEPS: u64 = 1_000_000;

/// Most hachure lines one fill may produce: a 10,000-unit square with Excalidraw's thinnest stroke
/// (gap 4) has about 3,500, so this is only reached by absurd sizes or file-supplied tiny gaps.
const MAX_LINES: usize = 200_000;

/// `Math.round`: rounds half up (towards +infinity), unlike `f64::round`.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}
