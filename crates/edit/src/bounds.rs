//! Element bounds. Ported from `bounds.ts` (`getElementAbsoluteCoords`, `getElementBounds`,
//! `getCommonBounds`) and `linearElementEditor.ts` (`getElementAbsoluteCoords`,
//! `getBoundTextElementPosition`).
//!
//! The extent of lines and arrows comes from the hand-drawn curve the renderer draws (like
//! Excalidraw, which uses the cached rough shape), so it is computed by the renderer's Rough.js
//! port and cached here per element `version`.

use std::{collections::HashMap, sync::Arc};

use excalidraw_render::LinearGeometry;

use crate::{Document, Element, Point, Rect, math::rotate};

/// Cache of linear geometry: `id` to `(version, versionNonce, geometry)`.
#[derive(Debug, Default)]
pub(crate) struct GeometryCache(std::sync::Mutex<HashMap<String, CachedGeometry>>);

type CachedGeometry = (u64, u64, Arc<LinearGeometry>);

pub(crate) fn is_linear(el: &Element) -> bool {
    matches!(el.kind.as_str(), "line" | "arrow")
}

/// `[x1, y1, x2, y2, cx, cy]`.
pub(crate) type AbsCoords = [f64; 6];

impl Document {
    /// The hand-drawn geometry of a line or arrow, cached by version.
    pub(crate) fn linear_geometry(&self, el: &Element) -> Arc<LinearGeometry> {
        let key = (el.version.to_bits(), el.version_nonce.to_bits());
        let mut cache = self.geometry.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((v, n, g)) = cache.get(&el.id)
            && (*v, *n) == key
        {
            return g.clone();
        }
        let g = Arc::new(excalidraw_render::linear_geometry(el));
        cache.insert(el.id.clone(), (key.0, key.1, g.clone()));
        g
    }

    /// `getElementAbsoluteCoords`: the unrotated box `[x1, y1, x2, y2, cx, cy]` in scene space.
    /// For text bound to an arrow this is where the label is drawn.
    pub(crate) fn abs_coords(&self, el: &Element) -> AbsCoords {
        if el.kind == "freedraw" {
            let (min_x, min_y, max_x, max_y) = points_bounds(&el.points);
            let (x1, y1, x2, y2) = (min_x + el.x, min_y + el.y, max_x + el.x, max_y + el.y);
            return [x1, y1, x2, y2, (x1 + x2) / 2.0, (y1 + y2) / 2.0];
        }
        if is_linear(el) {
            let (x1, y1, x2, y2) = match self.linear_geometry(el).bounds {
                Some([a, b, c, d]) => (a + el.x, b + el.y, c + el.x, d + el.y),
                None => {
                    let (a, b, c, d) = points_bounds(&el.points);
                    (a + el.x, b + el.y, c + el.x, d + el.y)
                }
            };
            return [x1, y1, x2, y2, (x1 + x2) / 2.0, (y1 + y2) / 2.0];
        }
        if el.kind == "text"
            && let Some(container) = el.container_id.as_deref().and_then(|c| self.element(c))
            && container.kind == "arrow"
        {
            let (x, y) = self.arrow_label_position(container, el);
            return [x, y, x + el.width, y + el.height, x + el.width / 2.0, y + el.height / 2.0];
        }
        [el.x, el.y, el.x + el.width, el.y + el.height, el.x + el.width / 2.0, el.y + el.height / 2.0]
    }

    /// `getBoundTextElementPosition` for labels on arrows and lines: top-left of the label.
    pub(crate) fn arrow_label_position(&self, container: &Element, label: &Element) -> (f64, f64) {
        let [_, _, _, _, cx, cy] = self.abs_coords(container);
        self.linear_geometry(container).label_position(container, (cx - container.x, cy - container.y), label)
    }

    /// `getElementBounds`: the axis-aligned bounding box of the rotated element.
    pub(crate) fn element_bounds(&self, el: &Element) -> [f64; 4] {
        let [x1, y1, x2, y2, cx, cy] = self.abs_coords(el);
        let c = Point::new(cx, cy);
        let rot = |x: f64, y: f64| rotate(Point::new(x, y), c, el.angle);
        let from_points = |pts: &[Point]| {
            let (mut a, mut b, mut cc, mut d) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for p in pts {
                a = a.min(p.x);
                b = b.min(p.y);
                cc = cc.max(p.x);
                d = d.max(p.y);
            }
            [a, b, cc, d]
        };
        if el.kind == "freedraw" {
            let pts: Vec<Point> = el
                .points
                .iter()
                .map(|p| rotate(Point::new(p[0], p[1]), Point::new(cx - el.x, cy - el.y), el.angle))
                .collect();
            let [a, b, cc, d] = from_points(&pts);
            return [a + el.x, b + el.y, cc + el.x, d + el.y];
        }
        if is_linear(el) {
            if el.points.len() < 2 {
                let p = el.points.first().copied().unwrap_or([0.0, 0.0]);
                let r = rot(el.x + p[0], el.y + p[1]);
                return [r.x, r.y, r.x, r.y];
            }
            // Bounds of the rotated rough curve: sample the beziers' extrema.
            let g = self.linear_geometry(el);
            let mut pts = Vec::new();
            for curve in &g.curves {
                let c4 = curve.map(|p| Point::new(p[0] + el.x, p[1] + el.y));
                for t in bezier_extrema_ts(&c4) {
                    let p = crate::math::bezier_point(&c4, t);
                    pts.push(rot(p.x, p.y));
                }
                pts.push(rot(c4[0].x, c4[0].y));
                pts.push(rot(c4[3].x, c4[3].y));
            }
            if pts.is_empty() {
                return [x1, y1, x2, y2];
            }
            return from_points(&pts);
        }
        match el.kind.as_str() {
            "diamond" => from_points(&[rot(cx, y1), rot(cx, y2), rot(x1, cy), rot(x2, cy)]),
            "ellipse" => {
                let (w, h) = ((x2 - x1) / 2.0, (y2 - y1) / 2.0);
                let (cos, sin) = (el.angle.cos(), el.angle.sin());
                let ww = (w * cos).hypot(h * sin);
                let hh = (h * cos).hypot(w * sin);
                [cx - ww, cy - hh, cx + ww, cy + hh]
            }
            _ => from_points(&[rot(x1, y1), rot(x1, y2), rot(x2, y2), rot(x2, y1)]),
        }
    }
}

/// Parameters where a cubic's x or y derivative vanishes (the bounding box extrema).
fn bezier_extrema_ts(c: &[Point; 4]) -> Vec<f64> {
    let mut out = Vec::new();
    for axis in 0..2 {
        let v = |p: &Point| if axis == 0 { p.x } else { p.y };
        let (p0, p1, p2, p3) = (v(&c[0]), v(&c[1]), v(&c[2]), v(&c[3]));
        let (i, j, k) = (p1 - p0, p2 - p1, p3 - p2);
        let a = 3.0 * i - 6.0 * j + 3.0 * k;
        let b = 6.0 * j - 6.0 * i;
        let cc = 3.0 * i;
        let disc = b * b - 4.0 * a * cc;
        if a.abs() < 1e-12 {
            if b.abs() > 1e-12 {
                out.push(-cc / b);
            }
        } else if disc >= 0.0 {
            let s = disc.sqrt();
            out.push((-b + s) / (2.0 * a));
            out.push((-b - s) / (2.0 * a));
        }
    }
    out.into_iter().filter(|t| *t > 0.0 && *t < 1.0).collect()
}

/// `getBoundsFromPoints`.
pub(crate) fn points_bounds(points: &[[f64; 2]]) -> (f64, f64, f64, f64) {
    let (mut a, mut b, mut c, mut d) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        a = a.min(p[0]);
        b = b.min(p[1]);
        c = c.max(p[0]);
        d = d.max(p[1]);
    }
    if points.is_empty() { (0.0, 0.0, 0.0, 0.0) } else { (a, b, c, d) }
}

/// `getCommonBounds` as a rectangle.
pub(crate) fn common_bounds(doc: &Document, els: &[&Element]) -> Option<Rect> {
    let b = common_bounds_array(doc, els)?;
    Some(Rect::new(b[0], b[1], b[2] - b[0], b[3] - b[1]))
}

/// `getCommonBounds` as `[x1, y1, x2, y2]`.
pub(crate) fn common_bounds_array(doc: &Document, els: &[&Element]) -> Option<[f64; 4]> {
    if els.is_empty() {
        return None;
    }
    let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for el in els {
        let [a, b, c, d] = doc.element_bounds(el);
        out[0] = out[0].min(a);
        out[1] = out[1].min(b);
        out[2] = out[2].max(c);
        out[3] = out[3].max(d);
    }
    Some(out)
}
