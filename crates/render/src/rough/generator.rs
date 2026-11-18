//! Port of Rough.js `RoughGenerator` (the shape constructors Excalidraw calls).

use super::{
    FillStyle, Op, OpSet, Options, Point, SetKind,
    path::{PathSeg, normalize, points_on_path},
    points::{curve_to_bezier, points_on_bezier_curves},
    renderer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Line,
    Rectangle,
    Ellipse,
    Circle,
    LinearPath,
    Curve,
    Polygon,
    Path,
}

/// What Rough.js calls a `Drawable`: the operation sets plus the options they were made with.
#[derive(Debug, Clone)]
pub struct Drawable {
    pub shape: Shape,
    pub sets: Vec<OpSet>,
    pub options: Options,
}

impl Drawable {
    /// Rough.js' canvas/SVG renderers fill `curve`, `polygon` and `path` shapes with `evenodd`.
    pub fn fill_rule_even_odd(&self) -> bool {
        matches!(self.shape, Shape::Curve | Shape::Polygon | Shape::Path)
    }
}

#[derive(Default)]
pub struct Generator;

impl Generator {
    pub fn new() -> Self {
        Self
    }

    fn drawable(&self, shape: Shape, sets: Vec<OpSet>, mut options: Options) -> Drawable {
        // The PRNG state is only meaningful while generating.
        options.drop_randomizer();
        Drawable { shape, sets, options }
    }

    pub fn line(&self, x1: f64, y1: f64, x2: f64, y2: f64, options: &Options) -> Drawable {
        let mut o = options.clone();
        let set = renderer::line(x1, y1, x2, y2, &mut o);
        self.drawable(Shape::Line, vec![set], o)
    }

    pub fn rectangle(&self, x: f64, y: f64, width: f64, height: f64, options: &Options) -> Drawable {
        let mut o = options.clone();
        let mut paths = Vec::new();
        let outline = renderer::rectangle(x, y, width, height, &mut o);
        if o.has_fill {
            let points = vec![[x, y], [x + width, y], [x + width, y + height], [x, y + height]];
            if o.fill_style == FillStyle::Solid {
                paths.push(renderer::solid_fill_polygon(&[points], &mut o));
            } else {
                paths.push(renderer::pattern_fill_polygons(&[points], &mut o));
            }
        }
        if o.has_stroke {
            paths.push(outline);
        }
        self.drawable(Shape::Rectangle, paths, o)
    }

    pub fn ellipse(&self, x: f64, y: f64, width: f64, height: f64, options: &Options) -> Drawable {
        let mut o = options.clone();
        let mut paths = Vec::new();
        let params = renderer::generate_ellipse_params(width, height, &mut o);
        let response = renderer::ellipse_with_params(x, y, &mut o, &params);
        if o.has_fill {
            if o.fill_style == FillStyle::Solid {
                let mut shape = renderer::ellipse_with_params(x, y, &mut o, &params).opset;
                shape.kind = SetKind::FillPath;
                paths.push(shape);
            } else {
                paths.push(renderer::pattern_fill_polygons(std::slice::from_ref(&response.estimated_points), &mut o));
            }
        }
        if o.has_stroke {
            paths.push(response.opset);
        }
        self.drawable(Shape::Ellipse, paths, o)
    }

    pub fn circle(&self, x: f64, y: f64, diameter: f64, options: &Options) -> Drawable {
        let mut d = self.ellipse(x, y, diameter, diameter, options);
        d.shape = Shape::Circle;
        d
    }

    pub fn linear_path(&self, points: &[Point], options: &Options) -> Drawable {
        let mut o = options.clone();
        let set = renderer::linear_path(points, false, &mut o);
        self.drawable(Shape::LinearPath, vec![set], o)
    }

    pub fn curve(&self, points: &[Point], options: &Options) -> Drawable {
        let mut o = options.clone();
        let mut paths = Vec::new();
        let outline = renderer::curve(points, &mut o);
        if o.has_fill && points.len() >= 3 {
            if o.fill_style == FillStyle::Solid {
                let mut fill_options = o.clone();
                fill_options.disable_multi_stroke = true;
                fill_options.roughness = fill_roughness(&o);
                let fill_shape = renderer::curve(points, &mut fill_options);
                paths.push(OpSet { kind: SetKind::FillPath, ops: merged_shape(&fill_shape.ops) });
            } else {
                let bcurve = curve_to_bezier(points);
                let poly_points = points_on_bezier_curves(&bcurve, 10.0, Some((1.0 + o.roughness) / 2.0));
                paths.push(renderer::pattern_fill_polygons(&[poly_points], &mut o));
            }
        }
        if o.has_stroke {
            paths.push(outline);
        }
        self.drawable(Shape::Curve, paths, o)
    }

    pub fn polygon(&self, points: &[Point], options: &Options) -> Drawable {
        let mut o = options.clone();
        let mut paths = Vec::new();
        let outline = renderer::linear_path(points, true, &mut o);
        if o.has_fill {
            if o.fill_style == FillStyle::Solid {
                paths.push(renderer::solid_fill_polygon(&[points.to_vec()], &mut o));
            } else {
                paths.push(renderer::pattern_fill_polygons(&[points.to_vec()], &mut o));
            }
        }
        if o.has_stroke {
            paths.push(outline);
        }
        self.drawable(Shape::Polygon, paths, o)
    }

    /// `path(d)` for an already parsed absolute path.
    pub fn path(&self, segments: &[PathSeg], options: &Options) -> Drawable {
        let mut o = options.clone();
        let mut paths = Vec::new();
        if segments.is_empty() {
            return self.drawable(Shape::Path, paths, o);
        }
        let has_fill = o.has_fill;
        let has_stroke = o.has_stroke;
        let distance = (1.0 + o.roughness) / 2.0;
        let normalized = normalize(segments);
        let sets = points_on_path(&normalized, 1.0, Some(distance));
        let shape = renderer::svg_path(&normalized, &mut o);
        if has_fill {
            if o.fill_style == FillStyle::Solid {
                if sets.len() == 1 {
                    let mut fill_options = o.clone();
                    fill_options.disable_multi_stroke = true;
                    fill_options.roughness = fill_roughness(&o);
                    let fill_shape = renderer::svg_path(&normalized, &mut fill_options);
                    paths.push(OpSet { kind: SetKind::FillPath, ops: merged_shape(&fill_shape.ops) });
                } else {
                    paths.push(renderer::solid_fill_polygon(&sets, &mut o));
                }
            } else {
                paths.push(renderer::pattern_fill_polygons(&sets, &mut o));
            }
        }
        if has_stroke {
            paths.push(shape);
        }
        self.drawable(Shape::Path, paths, o)
    }
}

fn fill_roughness(o: &Options) -> f64 {
    if o.roughness != 0.0 { o.roughness + o.fill_shape_roughness_gain } else { 0.0 }
}

/// `_mergedShape`: drop every `move` except the first so the fill is one subpath.
fn merged_shape(input: &[Op]) -> Vec<Op> {
    input.iter().enumerate().filter(|(i, op)| *i == 0 || !matches!(op, Op::Move(..))).map(|(_, op)| *op).collect()
}
