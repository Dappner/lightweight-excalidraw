//! Element to styled paths: a port of Excalidraw's `generateRoughOptions` and
//! `_generateElementShape` (`packages/element/src/shape.ts`) plus the SVG scene's placement rules
//! (`staticSvgScene.ts`).

use tiny_skia::{FillRule, PathBuilder, Rect, Transform};

use crate::{
    Bounds,
    color::Rgba,
    display::{ImagePaint, Item, StrokeStyle, StyledPath, transformed_bounds},
    model::{Element, Scene},
    rough::{Drawable, FillStyle, Generator, Op, Options, PathSeg, SetKind},
    text,
};

pub struct ShapeContext<'a> {
    /// Canvas background, used by the `*_outline` arrowheads.
    pub background: Rgba,
    pub scene: &'a Scene,
}

pub struct Built {
    pub paths: Vec<StyledPath>,
    pub knockout: Option<Rect>,
    pub image: Option<ImagePaint>,
    /// Element origin in scene space.
    pub origin: (f64, f64),
    pub angle: f64,
    /// Rotation centre in element-local coordinates.
    pub center: (f64, f64),
    pub opacity: f32,
    /// The element's bounds as `getElementBounds` reports them.
    pub export_bounds: Bounds,
}

impl Built {
    pub fn into_item(self) -> Option<Item> {
        if self.paths.is_empty() && self.image.is_none() {
            return None;
        }
        // translate(x, y) * rotate(angle, cx, cy)
        let (cx, cy) = (self.center.0 as f32, self.center.1 as f32);
        let transform = Transform::from_translate(self.origin.0 as f32, self.origin.1 as f32)
            .pre_concat(Transform::from_rotate_at(self.angle.to_degrees() as f32, cx, cy));
        let mut union: Option<Rect> = self.image.as_ref().and_then(|i| Rect::from_xywh(0.0, 0.0, i.width, i.height));
        let mut margin = 0.0f32;
        for p in &self.paths {
            let b = p.path.bounds();
            union = Some(match union {
                None => b,
                Some(u) => Rect::from_ltrb(
                    u.left().min(b.left()),
                    u.top().min(b.top()),
                    u.right().max(b.right()),
                    u.bottom().max(b.bottom()),
                )
                .unwrap_or(u),
            });
            if let Some(s) = &p.stroke {
                margin = margin.max(s.width);
            }
        }
        let bounds = transformed_bounds(union?, transform, margin + 2.0);
        Some(Item {
            transform,
            opacity: self.opacity,
            paths: std::sync::Arc::new(self.paths),
            image: self.image,
            knockout: self.knockout,
            clip: None,
            bounds,
            id: "".into(),
            key: 0,
            frame_label: false,
        })
    }
}

const ROUNDNESS_LEGACY: i32 = 1;
const ROUNDNESS_PROPORTIONAL: i32 = 2;
const ROUNDNESS_ADAPTIVE: i32 = 3;
const DEFAULT_PROPORTIONAL_RADIUS: f64 = 0.25;
const DEFAULT_ADAPTIVE_RADIUS: f64 = 32.0;
const LINE_CONFIRM_THRESHOLD: f64 = 8.0;

/// `getCornerRadius`.
pub fn corner_radius(x: f64, el: &Element) -> f64 {
    match el.roundness {
        Some(r) if r.kind == ROUNDNESS_PROPORTIONAL || r.kind == ROUNDNESS_LEGACY => x * DEFAULT_PROPORTIONAL_RADIUS,
        Some(r) if r.kind == ROUNDNESS_ADAPTIVE => {
            let fixed = r.value.unwrap_or(DEFAULT_ADAPTIVE_RADIUS);
            let cutoff = fixed / DEFAULT_PROPORTIONAL_RADIUS;
            if x <= cutoff { x * DEFAULT_PROPORTIONAL_RADIUS } else { fixed }
        }
        _ => 0.0,
    }
}

/// `canChangeRoundness`.
fn can_change_roundness(kind: &str) -> bool {
    matches!(kind, "rectangle" | "iframe" | "embeddable" | "line" | "diamond" | "image")
}

pub(crate) fn is_linear(kind: &str) -> bool {
    matches!(kind, "line" | "arrow")
}

/// `isTransparent`.
fn is_transparent(color: &str) -> bool {
    Rgba::parse(color).is_none_or(Rgba::is_transparent)
}

/// `isPathALoop`.
pub fn is_path_a_loop(points: &[[f64; 2]]) -> bool {
    if points.len() >= 3 {
        let (first, last) = (points[0], points[points.len() - 1]);
        let d = (first[0] - last[0]).hypot(first[1] - last[1]);
        return d <= LINE_CONFIRM_THRESHOLD;
    }
    false
}

/// `adjustRoughness`.
fn adjust_roughness(el: &Element) -> f64 {
    let roughness = el.roughness;
    let max_size = el.width.max(el.height);
    let min_size = el.width.min(el.height);
    if (min_size >= 20.0 && max_size >= 50.0)
        || (min_size >= 15.0 && el.roundness.is_some() && can_change_roundness(&el.kind))
        || (is_linear(&el.kind) && max_size >= 50.0)
    {
        return roughness;
    }
    (roughness / if max_size < 10.0 { 3.0 } else { 2.0 }).min(2.5)
}

fn fill_style_of(el: &Element) -> FillStyle {
    match el.fill_style.as_str() {
        "solid" => FillStyle::Solid,
        "zigzag" => FillStyle::Zigzag,
        "cross-hatch" => FillStyle::CrossHatch,
        _ => FillStyle::Hachure,
    }
}

/// `generateRoughOptions`. Colours are returned separately: `(options, stroke, fill)`.
pub fn generate_rough_options(el: &Element, continuous_path: bool) -> (Options, Rgba, Option<Rgba>) {
    let sw = el.stroke_width;
    let solid = el.stroke_style == "solid";
    let mut o = Options::default();
    o.seed = el.seed;
    o.ellipse_hooks = crate::ellipse_hooks();
    o.stroke_line_dash = match el.stroke_style.as_str() {
        "dashed" => Some(vec![8.0, 8.0 + sw]),
        "dotted" => Some(vec![1.5, 6.0 + sw]),
        _ => None,
    };
    // For non-solid strokes, multi-stroke is disabled because it makes dashes overlay each other, and
    // the width is increased a bit to look like solid strokes.
    o.disable_multi_stroke = !solid;
    o.stroke_width = if solid { sw } else { sw + 0.5 };
    // Explicit fillWeight and hachureGap, otherwise Rough.js derives them from the (changed) strokeWidth.
    o.fill_weight = sw / 2.0;
    o.hachure_gap = sw * 4.0;
    o.roughness = adjust_roughness(el);
    o.preserve_vertices = continuous_path || el.roughness < 2.0;
    let stroke = Rgba::parse(&el.stroke_color).unwrap_or(Rgba::BLACK);
    let mut fill = None;
    match el.kind.as_str() {
        "rectangle" | "iframe" | "embeddable" | "diamond" | "ellipse" => {
            o.fill_style = fill_style_of(el);
            if !is_transparent(&el.background_color) {
                fill = Rgba::parse(&el.background_color);
            }
            if el.kind == "ellipse" {
                o.curve_fitting = 1.0;
            }
        }
        "line" | "freedraw" if is_path_a_loop(&el.points) => {
            o.fill_style = fill_style_of(el);
            if el.background_color != "transparent" {
                fill = Rgba::parse(&el.background_color);
            }
        }
        _ => {}
    }
    o.has_fill = fill.is_some();
    (o, stroke, fill)
}

/// Convert a Rough.js drawable to styled paths, following `RoughSVG.draw` / `RoughCanvas.draw`.
pub fn drawable_paths(d: &Drawable, stroke: Rgba, fill: Option<Rgba>) -> Vec<StyledPath> {
    let o = &d.options;
    let mut out = Vec::new();
    for set in &d.sets {
        let Some(path) = ops_to_path(&set.ops) else { continue };
        match set.kind {
            SetKind::Path => out.push(StyledPath {
                path,
                fill: None,
                stroke: Some(StrokeStyle {
                    color: stroke,
                    width: o.stroke_width as f32,
                    dash: o.stroke_line_dash.as_ref().map(|d| d.iter().map(|v| *v as f32).collect()),
                }),
            }),
            SetKind::FillPath => {
                let Some(fill) = fill else { continue };
                let rule = if d.fill_rule_even_odd() { FillRule::EvenOdd } else { FillRule::Winding };
                out.push(StyledPath { path, fill: Some((fill, rule)), stroke: None });
            }
            SetKind::FillSketch => {
                let Some(fill) = fill else { continue };
                out.push(StyledPath {
                    path,
                    fill: None,
                    stroke: Some(StrokeStyle { color: fill, width: o.effective_fill_weight() as f32, dash: None }),
                });
            }
        }
    }
    out
}

pub fn ops_to_path(ops: &[Op]) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for op in ops {
        match *op {
            Op::Move(x, y) => pb.move_to(x as f32, y as f32),
            Op::LineTo(x, y) => pb.line_to(x as f32, y as f32),
            Op::BCurveTo(a, b, c, d, e, f) => pb.cubic_to(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32),
        }
    }
    pb.finish()
}

fn rounded_rect_segments(w: f64, h: f64, r: f64) -> Vec<PathSeg> {
    vec![
        PathSeg::M(r, 0.0),
        PathSeg::L(w - r, 0.0),
        PathSeg::Q(w, 0.0, w, r),
        PathSeg::L(w, h - r),
        PathSeg::Q(w, h, w - r, h),
        PathSeg::L(r, h),
        PathSeg::Q(0.0, h, 0.0, h - r),
        PathSeg::L(0.0, r),
        PathSeg::Q(0.0, 0.0, r, 0.0),
    ]
}

/// `getDiamondPoints`: top, right, bottom, left as `(x, y)`.
fn diamond_points(el: &Element) -> [(f64, f64); 4] {
    let top_x = (el.width / 2.0).floor() + 1.0;
    let right_y = (el.height / 2.0).floor() + 1.0;
    [(top_x, 0.0), (el.width, right_y), (top_x, el.height), (0.0, right_y)]
}

fn rounded_diamond_segments(el: &Element) -> Vec<PathSeg> {
    let [(top_x, top_y), (right_x, right_y), (bottom_x, bottom_y), (left_x, left_y)] = diamond_points(el);
    let vr = corner_radius((top_x - left_x).abs(), el);
    let hr = corner_radius((right_y - top_y).abs(), el);
    vec![
        PathSeg::M(top_x + vr, top_y + hr),
        PathSeg::L(right_x - vr, right_y - hr),
        PathSeg::C(right_x, right_y, right_x, right_y, right_x - vr, right_y + hr),
        PathSeg::L(bottom_x + vr, bottom_y - hr),
        PathSeg::C(bottom_x, bottom_y, bottom_x, bottom_y, bottom_x - vr, bottom_y - hr),
        PathSeg::L(left_x + vr, left_y + hr),
        PathSeg::C(left_x, left_y, left_x, left_y, left_x + vr, left_y - hr),
        PathSeg::L(top_x - vr, top_y + hr),
        PathSeg::C(top_x, top_y, top_x, top_y, top_x + vr, top_y + hr),
    ]
}

/// The box-like default bounds (`getElementBounds` for rectangles, text, images): the rotated corners.
pub fn box_bounds(el: &Element) -> Bounds {
    let (w, h) = (el.width, el.height);
    let c = (el.x + w / 2.0, el.y + h / 2.0);
    let pts =
        [(el.x, el.y), (el.x, el.y + h), (el.x + w, el.y + h), (el.x + w, el.y)].map(|p| rotate_point(p, c, el.angle));
    to_bounds(bounds_of(&pts))
}

/// `getMinMaxXYFromCurvePathOps` for the first stroked set of `d`, transforming points first.
pub fn curve_ops_bounds(d: &Drawable, transform: impl Fn(f64, f64) -> (f64, f64)) -> Option<[f64; 4]> {
    let set = d.sets.iter().find(|s| s.kind == SetKind::Path).or_else(|| d.sets.first())?;
    let (mut min_x, mut min_y, mut max_x, mut max_y) =
        (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut current = (0.0, 0.0);
    for op in &set.ops {
        match *op {
            Op::Move(x, y) => current = (x, y),
            Op::BCurveTo(a, b, c, dd, e, f) => {
                let p1 = transform(a, b);
                let p2 = transform(c, dd);
                let p3 = transform(e, f);
                let p0 = transform(current.0, current.1);
                current = (e, f);
                let [x0, y0, x1, y1] = cubic_bezier_bounds(p0, p1, p2, p3);
                min_x = min_x.min(x0);
                min_y = min_y.min(y0);
                max_x = max_x.max(x1);
                max_y = max_y.max(y1);
            }
            Op::LineTo(..) => {}
        }
    }
    Some([min_x, min_y, max_x, max_y])
}

fn bezier_value(t: f64, p0: f64, p1: f64, p2: f64, p3: f64) -> f64 {
    let m = 1.0 - t;
    m.powi(3) * p0 + 3.0 * m.powi(2) * t * p1 + 3.0 * m * t * t * p2 + t.powi(3) * p3
}

/// `solveQuadratic`: the (up to two) in-range extremum values of one coordinate.
fn bezier_extrema(p0: f64, p1: f64, p2: f64, p3: f64) -> Vec<f64> {
    let i = p1 - p0;
    let j = p2 - p1;
    let k = p3 - p2;
    let a = 3.0 * i - 6.0 * j + 3.0 * k;
    let b = 6.0 * j - 6.0 * i;
    let c = 3.0 * i;
    let sqrt_part = b * b - 4.0 * a * c;
    if sqrt_part < 0.0 {
        return Vec::new();
    }
    let (t1, t2) = if a == 0.0 {
        let t = -c / b;
        (t, t)
    } else {
        ((-b + sqrt_part.sqrt()) / (2.0 * a), (-b - sqrt_part.sqrt()) / (2.0 * a))
    };
    let mut out = Vec::new();
    for t in [t1, t2] {
        if (0.0..=1.0).contains(&t) {
            out.push(bezier_value(t, p0, p1, p2, p3));
        }
    }
    out
}

fn cubic_bezier_bounds(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) -> [f64; 4] {
    let mut min_x = p0.0.min(p3.0);
    let mut max_x = p0.0.max(p3.0);
    for x in bezier_extrema(p0.0, p1.0, p2.0, p3.0) {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
    }
    let mut min_y = p0.1.min(p3.1);
    let mut max_y = p0.1.max(p3.1);
    for y in bezier_extrema(p0.1, p1.1, p2.1, p3.1) {
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    [min_x, min_y, max_x, max_y]
}

pub(crate) fn rotate_point(p: (f64, f64), c: (f64, f64), angle: f64) -> (f64, f64) {
    let (s, co) = angle.sin_cos();
    ((p.0 - c.0) * co - (p.1 - c.1) * s + c.0, (p.0 - c.0) * s + (p.1 - c.1) * co + c.1)
}

pub(crate) fn bounds_of(points: &[(f64, f64)]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in points {
        b[0] = b[0].min(p.0);
        b[1] = b[1].min(p.1);
        b[2] = b[2].max(p.0);
        b[3] = b[3].max(p.1);
    }
    b
}

pub(crate) fn to_bounds(b: [f64; 4]) -> Bounds {
    Bounds { min_x: b[0] as f32, min_y: b[1] as f32, max_x: b[2] as f32, max_y: b[3] as f32 }
}

/// `LinearElementEditor.getBoundTextElementPosition`: where a label sits on a line or arrow
/// (top-left of the label, scene coordinates). `center` is the line's rotation centre in its local
/// coordinates. Generates the line's rough curve when the label sits on a curved middle segment;
/// [`crate::LinearGeometry::label_position`] reuses one already built.
pub fn linear_label_position(el: &Element, center: (f64, f64), label: &Element) -> (f64, f64) {
    label_position(el, center, label, |end| {
        crate::linear::curve_segment_midpoint(&crate::linear::linear_geometry(el).curves, end)
    })
}

/// `getBoundTextElementPosition`. An odd number of points puts the label on the middle point, an
/// even number on the middle of the middle segment (`getSegmentMidPoint`): the chord midpoint for
/// two points or sharp lines, the point half way along the rough curve (`curve_mid`, given the
/// segment's end point in local coordinates) for rounded lines with more than two points.
pub(crate) fn label_position(
    el: &Element,
    center: (f64, f64),
    label: &Element,
    curve_mid: impl FnOnce([f64; 2]) -> Option<[f64; 2]>,
) -> (f64, f64) {
    let c = (el.x + center.0, el.y + center.1);
    let global = |p: [f64; 2]| rotate_point((el.x + p[0], el.y + p[1]), c, el.angle);
    let n = el.points.len();
    let mid = if n == 0 {
        (el.x, el.y)
    } else if n % 2 == 1 {
        global(el.points[n / 2])
    } else {
        let i = n / 2 - 1;
        // Elbow arrows are drawn from their own corner path, not a Catmull-Rom curve.
        let curved = n > 2 && el.roundness.is_some() && !(el.kind == "arrow" && el.elbowed);
        match curved.then(|| curve_mid(el.points[i + 1])).flatten() {
            Some(p) => global(p),
            None => {
                let (a, b) = (global(el.points[i]), global(el.points[i + 1]));
                ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
            }
        }
    };
    (mid.0 - label.width / 2.0, mid.1 - label.height / 2.0)
}

/// Build the geometry for one element, or `None` if it draws nothing.
pub fn build_element(el: &Element, ctx: &ShapeContext) -> Option<Built> {
    let opacity = el.opacity_fraction();
    let (w, h) = (el.width, el.height);
    let origin = (el.x, el.y);
    let generator = Generator::new();

    // The box-like default bounds (`getElementBounds` for rectangles, text, images).
    let box_bounds = || {
        let c = (el.x + w / 2.0, el.y + h / 2.0);
        let pts = [(el.x, el.y), (el.x, el.y + h), (el.x + w, el.y + h), (el.x + w, el.y)]
            .map(|p| rotate_point(p, c, el.angle));
        to_bounds(bounds_of(&pts))
    };

    match el.kind.as_str() {
        "rectangle" | "iframe" | "embeddable" => {
            let drawable = if el.roundness.is_some() {
                let r = corner_radius(w.min(h), el);
                let (o, _, _) = generate_rough_options(el, true);
                generator.path(&rounded_rect_segments(w, h, r), &o)
            } else {
                let (o, _, _) = generate_rough_options(el, false);
                generator.rectangle(0.0, 0.0, w, h, &o)
            };
            let (_, stroke, fill) = generate_rough_options(el, false);
            Some(Built {
                paths: drawable_paths(&drawable, stroke, fill),
                knockout: None,
                image: None,
                origin,
                angle: el.angle,
                center: (w / 2.0, h / 2.0),
                opacity,
                export_bounds: box_bounds(),
            })
        }
        "diamond" => {
            let (_, stroke, fill) = generate_rough_options(el, false);
            let drawable = if el.roundness.is_some() {
                let (o, _, _) = generate_rough_options(el, true);
                generator.path(&rounded_diamond_segments(el), &o)
            } else {
                let (o, _, _) = generate_rough_options(el, false);
                let pts = diamond_points(el).map(|(x, y)| [x, y]);
                generator.polygon(&pts, &o)
            };
            let c = (el.x + w / 2.0, el.y + h / 2.0);
            let pts =
                [(c.0, el.y), (c.0, el.y + h), (el.x, c.1), (el.x + w, c.1)].map(|p| rotate_point(p, c, el.angle));
            Some(Built {
                paths: drawable_paths(&drawable, stroke, fill),
                knockout: None,
                image: None,
                origin,
                angle: el.angle,
                center: (w / 2.0, h / 2.0),
                opacity,
                export_bounds: to_bounds(bounds_of(&pts)),
            })
        }
        "ellipse" => {
            let (o, stroke, fill) = generate_rough_options(el, false);
            let drawable = generator.ellipse(w / 2.0, h / 2.0, w, h, &o);
            let c = (el.x + w / 2.0, el.y + h / 2.0);
            let (hw, hh) = (w / 2.0, h / 2.0);
            let (cos, sin) = (el.angle.cos(), el.angle.sin());
            let ww = (hw * cos).hypot(hh * sin);
            let hh2 = (hh * cos).hypot(hw * sin);
            Some(Built {
                paths: drawable_paths(&drawable, stroke, fill),
                knockout: None,
                image: None,
                origin,
                angle: el.angle,
                center: (w / 2.0, h / 2.0),
                opacity,
                export_bounds: to_bounds([c.0 - ww, c.1 - hh2, c.0 + ww, c.1 + hh2]),
            })
        }
        "line" | "arrow" => crate::linear::build_linear(el, ctx),
        "text" => {
            let paths = text::text_paths(el);
            Some(Built {
                paths,
                knockout: None,
                image: None,
                origin,
                angle: el.angle,
                center: (w / 2.0, h / 2.0),
                opacity,
                export_bounds: box_bounds(),
            })
        }
        "frame" | "magicframe" => {
            // Excalidraw's export draws a rounded grey outline; children are clipped to it.
            let path = crate::raster::rounded_rect_path(w as f32, h as f32, 8.0)?;
            let stroke = StrokeStyle { color: Rgba { r: 0xbb, g: 0xbb, b: 0xbb, a: 255 }, width: 2.0, dash: None };
            Some(Built {
                paths: vec![StyledPath { path, fill: None, stroke: Some(stroke) }],
                knockout: None,
                image: None,
                origin,
                angle: el.angle,
                center: (w / 2.0, h / 2.0),
                opacity: 1.0,
                export_bounds: box_bounds(),
            })
        }
        "freedraw" => crate::freedraw::build_freedraw(el),
        "image" => crate::image::build_image(el, ctx),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::load_str;

    use super::*;

    fn scene(elements: &str) -> crate::Scene {
        load_str(&format!(r#"{{"type":"excalidraw","elements":[{elements}],"appState":{{}}}}"#)).unwrap()
    }

    fn rect_el(extra: &str) -> Element {
        let json = format!(
            r##"{{"id":"r","type":"rectangle","x":0,"y":0,"width":100,"height":50,"strokeColor":"#000","seed":1{extra}}}"##
        );
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn corner_radius_follows_excalidraw() {
        // ADAPTIVE_RADIUS (type 3): a quarter of the size up to 128, then a fixed 32.
        let adaptive = rect_el(r#","roundness":{"type":3}"#);
        assert_eq!(corner_radius(100.0, &adaptive), 25.0);
        assert_eq!(corner_radius(128.0, &adaptive), 32.0);
        assert_eq!(corner_radius(500.0, &adaptive), 32.0);
        // PROPORTIONAL_RADIUS (type 2) and LEGACY (type 1): always a quarter.
        let proportional = rect_el(r#","roundness":{"type":2}"#);
        assert_eq!(corner_radius(500.0, &proportional), 125.0);
        assert_eq!(corner_radius(40.0, &rect_el(r#","roundness":{"type":1}"#)), 10.0);
        assert_eq!(corner_radius(40.0, &rect_el("")), 0.0);
    }

    #[test]
    fn small_shapes_get_less_roughness() {
        let big: Element = serde_json::from_str(
            r#"{"id":"a","type":"rectangle","x":0,"y":0,"width":100,"height":60,"roughness":2,"seed":1}"#,
        )
        .unwrap();
        assert_eq!(adjust_roughness(&big), 2.0);
        let small: Element = serde_json::from_str(
            r#"{"id":"a","type":"rectangle","x":0,"y":0,"width":30,"height":8,"roughness":2,"seed":1}"#,
        )
        .unwrap();
        assert_eq!(adjust_roughness(&small), 1.0);
        let tiny: Element = serde_json::from_str(
            r#"{"id":"a","type":"rectangle","x":0,"y":0,"width":8,"height":8,"roughness":2,"seed":1}"#,
        )
        .unwrap();
        assert_eq!(adjust_roughness(&tiny), 2.0 / 3.0);
    }

    #[test]
    fn dashes_and_widths_follow_generate_rough_options() {
        let dashed = rect_el(r#","strokeStyle":"dashed","strokeWidth":3"#);
        let (o, ..) = generate_rough_options(&dashed, false);
        assert_eq!(o.stroke_line_dash, Some(vec![8.0, 11.0]));
        assert!(o.disable_multi_stroke);
        assert_eq!(o.stroke_width, 3.5);
        assert_eq!(o.hachure_gap, 12.0);
        assert_eq!(o.fill_weight, 1.5);
        let dotted = rect_el(r#","strokeStyle":"dotted","strokeWidth":2"#);
        assert_eq!(generate_rough_options(&dotted, false).0.stroke_line_dash, Some(vec![1.5, 8.0]));
    }

    #[test]
    fn rotated_rectangle_bounds() {
        let s = scene(
            r#"{"id":"r","type":"rectangle","x":100,"y":100,"width":100,"height":50,"angle":1.5707963267948966,"seed":1}"#,
        );
        let b = s.bounds().unwrap();
        // 90 degrees about the centre (150, 125): 50 wide, 100 tall.
        assert!((b.min_x - 125.0).abs() < 1e-3 && (b.max_x - 175.0).abs() < 1e-3, "{b:?}");
        assert!((b.min_y - 75.0).abs() < 1e-3 && (b.max_y - 175.0).abs() < 1e-3, "{b:?}");
    }

    #[test]
    fn frame_children_do_not_grow_the_export_but_the_label_does() {
        let s = scene(
            r#"{"id":"f","type":"frame","x":0,"y":100,"width":200,"height":100,"name":"A","seed":1},
               {"id":"c","type":"rectangle","x":150,"y":150,"width":500,"height":500,"frameId":"f","seed":2}"#,
        );
        let b = s.bounds().unwrap();
        assert_eq!((b.min_x, b.max_x, b.max_y), (0.0, 200.0, 200.0));
        // the 14px label sits 3px above the frame: 100 - 3 - 17.5
        assert!((b.min_y - 79.5).abs() < 1e-3, "{b:?}");
    }

    #[test]
    fn labels_on_curved_lines_sit_half_way_along_the_middle_curve() {
        // Four points: the label sits on the middle segment (100,100)-(200,100), which bulges down.
        // With roughness 0 the curve is the exact Catmull-Rom bezier; the expected point follows
        // Excalidraw 0.18.1's `getSegmentMidPoint` (20 samples, `mapIntervalToBezierT(0.5)`).
        let line = |roundness: &str| -> Element {
            serde_json::from_str(&format!(
                r#"{{"id":"l","type":"line","x":10,"y":20,"width":300,"height":100,"roughness":0,"seed":1,
                    "roundness":{roundness},"points":[[0,0],[100,100],[200,100],[300,0]]}}"#
            ))
            .unwrap()
        };
        let label: Element =
            serde_json::from_str(r#"{"id":"t","type":"text","x":0,"y":0,"width":40,"height":20,"seed":2}"#).unwrap();
        let curved = line(r#"{"type":2}"#);
        let (x, y) = linear_label_position(&curved, (150.0, 50.0), &label);
        assert!((x - (10.0 + 149.71912186574042 - 20.0)).abs() < 1e-9, "{x}");
        assert!((y - (20.0 + 112.49960553736848 - 10.0)).abs() < 1e-9, "{y}");
        let geometry = crate::linear::linear_geometry(&curved);
        assert_eq!(geometry.label_position(&curved, (150.0, 50.0), &label), (x, y));
        // Sharp lines keep the chord midpoint.
        assert_eq!(linear_label_position(&line("null"), (150.0, 50.0), &label), (10.0 + 130.0, 20.0 + 90.0));
    }

    #[test]
    fn invisibly_small_elements_are_dropped() {
        let s = scene(
            r#"{"id":"a","type":"line","x":0,"y":0,"points":[[0,0]],"seed":1},
               {"id":"b","type":"rectangle","x":5,"y":5,"width":0,"height":0,"seed":2},
               {"id":"c","type":"rectangle","x":5,"y":5,"width":10,"height":10,"seed":3}"#,
        );
        assert_eq!(s.elements.len(), 1);
        assert_eq!(s.elements[0].id, "c");
    }
}
