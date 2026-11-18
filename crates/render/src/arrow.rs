//! Arrowheads and elbow arrows.

use crate::{
    color::Rgba,
    linear::Part,
    model::Element,
    rough::{Generator, Options, PathSeg, Point},
};

pub fn elbow_arrow_segments(points: &[Point], _radius: f64) -> Vec<PathSeg> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| if i == 0 { PathSeg::M(p[0], p[1]) } else { PathSeg::L(p[0], p[1]) })
        .collect()
}

pub fn arrowhead_parts(
    _el: &Element,
    _parts: &mut Vec<Part>,
    _generator: &Generator,
    _options: &Options,
    _stroke: Rgba,
    _background: Rgba,
) {
}
