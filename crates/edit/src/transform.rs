//! Move, resize and rotate: the geometry of `dragElements.ts` and `resizeElements.ts`.
//!
//! Everything is computed from the elements as they were when the gesture began (`originals`),
//! like Excalidraw's `pointerDownState.originalElements`, so an update only depends on the pointer.

use std::collections::HashMap;

use crate::{
    Document, Element, HandleKind, Modifiers, Point,
    bounds::{common_bounds_array, is_linear},
    gesture::{MoveGesture, PointDragGesture, ResizeGesture, RotateGesture},
    linear::SHIFT_LOCKING_ANGLE,
    math::rotate as rot,
    text_edit::{bound_text_max_width, measure_text, wrap_text},
};

const MIN_FONT_SIZE: f64 = 1.0;
const TWO_PI: f64 = std::f64::consts::TAU;

/// `normalizeRadians` (wraps once, like Excalidraw).
fn normalize_radians(a: f64) -> f64 {
    if a < 0.0 {
        a + TWO_PI
    } else if a >= TWO_PI {
        a - TWO_PI
    } else {
        a
    }
}

fn is_text(el: &Element) -> bool {
    el.kind == "text"
}

fn is_frame(el: &Element) -> bool {
    matches!(el.kind.as_str(), "frame" | "magicframe")
}

impl Document {
    /// The ids of the live bound text of `id`, if any.
    fn bound_text_id(&self, id: &str) -> Option<String> {
        self.bound_text(id).map(|t| t.id.clone())
    }

    fn snapshot_elements(&self, ids: &[String]) -> HashMap<String, Element> {
        ids.iter().filter_map(|id| self.element(id).map(|e| (id.clone(), e.clone()))).collect()
    }

    /// Selected live element ids (z-order), unlocked.
    fn transformable_selection(&self) -> Vec<String> {
        self.selected_elements().into_iter().filter(|e| !e.locked).map(|e| e.id.clone()).collect()
    }
}

// ------------------------------------------------------------------------------------ move

pub(crate) fn begin_move(doc: &Document, pointer: Point, zoom: f64) -> Option<MoveGesture> {
    let ids = doc.transformable_selection();
    if ids.is_empty() {
        return None;
    }
    let mut moving: Vec<String> = Vec::new();
    let push = |id: String, moving: &mut Vec<String>| {
        if !moving.contains(&id) {
            moving.push(id);
        }
    };
    for id in &ids {
        push(id.clone(), &mut moving);
    }
    // Children of selected frames move with them.
    let frames: Vec<&str> = ids.iter().filter(|id| doc.element(id).is_some_and(is_frame)).map(String::as_str).collect();
    if !frames.is_empty() {
        for e in doc.elements().iter().filter(|e| !e.is_deleted) {
            if e.frame_id.as_deref().is_some_and(|f| frames.contains(&f)) {
                push(e.id.clone(), &mut moving);
            }
        }
    }
    // Text bound to a moved shape moves with it (arrow labels follow the arrow by themselves).
    for id in moving.clone() {
        if doc.element(&id).is_some_and(|e| e.kind != "arrow")
            && let Some(t) = doc.bound_text_id(&id)
        {
            push(t, &mut moving);
        }
    }
    let originals = doc.snapshot_elements(&moving);
    // `dragSelectedElements`: the common bounds of what is updated, bound text aside.
    let updated: Vec<&Element> = moving
        .iter()
        .filter_map(|id| originals.get(id))
        .filter(|e| !(is_text(e) && e.container_id.as_deref().is_some_and(|c| moving.iter().any(|m| m == c))))
        .collect();
    let bounds_origin = common_bounds_array(doc, &updated).map(|b| Point::new(b[0], b[1]));
    Some(MoveGesture { start: pointer, ids, moving, originals, zoom, bounds_origin })
}

pub(crate) fn move_selection(doc: &mut Document, g: &MoveGesture, pointer: Point, mods: Modifiers) {
    let (mut dx, mut dy) = (pointer.x - g.start.x, pointer.y - g.start.y);
    if mods.shift {
        if dx.abs() > dy.abs() {
            dy = 0.0;
        } else {
            dx = 0.0;
        }
    }
    move_by(doc, g, dx, dy, doc.snap_grid(mods));
}

/// Move everything `g` moves by `(dx, dy)` from where it started. With a grid, the offset is
/// adjusted so the top-left of the common bounds lands on the grid (`calculateOffset`).
pub(crate) fn move_by(doc: &mut Document, g: &MoveGesture, mut dx: f64, mut dy: f64, grid: Option<f64>) {
    if let (Some(o), Some(_)) = (g.bounds_origin, grid) {
        let snapped = crate::grid::grid_point(Point::new(o.x + dx, o.y + dy), grid);
        (dx, dy) = (snapped.x - o.x, snapped.y - o.y);
    }
    for id in &g.moving {
        let Some(orig) = g.originals.get(id) else { continue };
        let (x, y) = (orig.x + dx, orig.y + dy);
        doc.update(id, |e| {
            e.x = x;
            e.y = y;
        });
    }
    // Arrows bound to the moved shapes follow (arrows that move themselves only update their bindings).
    for id in &g.moving {
        if doc.element(id).is_some_and(|e| e.kind != "arrow" && e.kind != "text") {
            doc.update_bound_elements(id, None, &g.moving);
        }
    }
}

pub(crate) fn finish_move(doc: &mut Document, g: MoveGesture, pointer: Option<Point>) -> bool {
    let moved = g.moving.iter().any(|id| match (doc.element(id), g.originals.get(id)) {
        (Some(now), Some(orig)) => now.x != orig.x || now.y != orig.y,
        _ => false,
    });
    if moved {
        for id in &g.ids {
            if doc.element(id).is_some_and(is_linear) {
                doc.rebind_after_arrow_moved(id, g.zoom, true);
            }
        }
        if let Some(p) = pointer {
            doc.update_frame_membership_after_drag(p);
        }
    }
    doc.commit();
    moved
}

// ---------------------------------------------------------------------------------- rotate

pub(crate) fn begin_rotate(doc: &Document, _pointer: Point) -> Option<RotateGesture> {
    let ids = doc.transformable_selection();
    // `maybeHandleResize`: "Frames cannot be rotated", nor anything selected with one (the
    // rotation handle of a multi-selection is still hit, it just does nothing).
    if ids.is_empty() || doc.selected_elements().iter().any(|e| is_frame(e)) {
        return None;
    }
    let selected: Vec<&Element> = ids.iter().filter_map(|id| doc.element(id)).collect();
    let [x1, y1, x2, y2] = common_bounds_array(doc, &selected)?;
    let mut all = ids.clone();
    for id in &ids {
        if let Some(t) = doc.bound_text_id(id) {
            all.push(t);
        }
    }
    Some(RotateGesture {
        center: Point::new((x1 + x2) / 2.0, (y1 + y2) / 2.0),
        ids,
        originals: doc.snapshot_elements(&all),
    })
}

pub(crate) fn rotate(doc: &mut Document, g: &RotateGesture, pointer: Point, mods: Modifiers) {
    let pointer = crate::grid::grid_point(pointer, doc.snap_grid(mods));
    if let [id] = g.ids.as_slice() {
        rotate_single(doc, id, pointer, mods.shift);
        doc.update_bound_elements(id, None, &[]);
        return;
    }
    let mut center_angle = 5.0 * std::f64::consts::PI / 2.0 + (pointer.y - g.center.y).atan2(pointer.x - g.center.x);
    if mods.shift {
        center_angle += SHIFT_LOCKING_ANGLE / 2.0;
        center_angle -= center_angle % SHIFT_LOCKING_ANGLE;
    }
    for id in &g.ids {
        let Some(el) = doc.element(id).cloned() else { continue };
        let [x1, y1, x2, y2, _, _] = doc.abs_coords(&el);
        let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        let orig_angle = g.originals.get(id).map_or(el.angle, |o| o.angle);
        let rotated = rotate_pt(Point::new(cx, cy), g.center, center_angle + orig_angle - el.angle);
        let angle = normalize_radians(center_angle + orig_angle);
        let (dx, dy) = (rotated.x - cx, rotated.y - cy);
        doc.update(id, |e| {
            e.x += dx;
            e.y += dy;
            e.angle = angle;
        });
        if let Some(t) = doc.bound_text_id(id)
            && el.kind != "arrow"
        {
            doc.update(&t, |e| {
                e.x += dx;
                e.y += dy;
                e.angle = angle;
            });
        }
        doc.update_bound_elements(id, None, &g.ids);
    }
}

fn rotate_pt(p: Point, c: Point, a: f64) -> Point {
    rot(p, c, a)
}

fn rotate_single(doc: &mut Document, id: &str, pointer: Point, discrete: bool) {
    let Some(el) = doc.element(id).cloned() else { return };
    let [x1, y1, x2, y2, _, _] = doc.abs_coords(&el);
    let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let angle = if is_frame(&el) {
        0.0
    } else {
        let mut a = 5.0 * std::f64::consts::PI / 2.0 + (pointer.y - cy).atan2(pointer.x - cx);
        if discrete {
            a += SHIFT_LOCKING_ANGLE / 2.0;
            a -= a % SHIFT_LOCKING_ANGLE;
        }
        normalize_radians(a)
    };
    doc.update(id, |e| e.angle = angle);
    if let Some(t) = doc.bound_text_id(id)
        && el.kind != "arrow"
    {
        doc.update(&t, |e| e.angle = angle);
    }
}

pub(crate) fn finish_rotate(doc: &mut Document, g: RotateGesture, zoom: f64) -> bool {
    let rotated = g.ids.iter().any(|id| match (doc.element(id), g.originals.get(id)) {
        (Some(now), Some(orig)) => now.angle != orig.angle,
        _ => false,
    });
    if rotated {
        rebind_selected_arrows(doc, &g.ids, zoom);
    }
    doc.commit();
    rotated
}

fn rebind_selected_arrows(doc: &mut Document, ids: &[String], zoom: f64) {
    for id in ids {
        if doc.element(id).is_some_and(is_linear) {
            doc.rebind_after_arrow_moved(id, zoom, true);
        }
    }
}

// ----------------------------------------------------------------------------------- resize

/// `getResizeOffsetXY`.
fn resize_offset(doc: &Document, handle: HandleKind, selected: &[&Element], p: Point) -> Point {
    use HandleKind::*;
    let (x1, y1, x2, y2) = if let [one] = selected {
        let c = doc.abs_coords(one);
        (c[0], c[1], c[2], c[3])
    } else {
        let b = common_bounds_array(doc, selected).unwrap_or([0.0; 4]);
        (b[0], b[1], b[2], b[3])
    };
    let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let angle = if let [one] = selected { one.angle } else { 0.0 };
    let q = rot(p, Point::new(cx, cy), -angle);
    let v = match handle {
        N => Point::new(q.x - (x1 + x2) / 2.0, q.y - y1),
        S => Point::new(q.x - (x1 + x2) / 2.0, q.y - y2),
        W => Point::new(q.x - x1, q.y - (y1 + y2) / 2.0),
        E => Point::new(q.x - x2, q.y - (y1 + y2) / 2.0),
        NW => Point::new(q.x - x1, q.y - y1),
        NE => Point::new(q.x - x2, q.y - y1),
        SW => Point::new(q.x - x1, q.y - y2),
        SE => Point::new(q.x - x2, q.y - y2),
        Rotation => return Point::default(),
    };
    rot(v, Point::default(), angle)
}

pub(crate) fn begin_resize(doc: &Document, handle: HandleKind, pointer: Point) -> Option<ResizeGesture> {
    if handle == HandleKind::Rotation {
        return None;
    }
    let ids = doc.transformable_selection();
    if ids.is_empty() {
        return None;
    }
    let selected: Vec<&Element> = ids.iter().filter_map(|id| doc.element(id)).collect();
    let offset = resize_offset(doc, handle, &selected, pointer);
    let mut all = ids.clone();
    for id in &ids {
        if let Some(t) = doc.bound_text_id(id) {
            all.push(t);
        }
    }
    let originals = doc.snapshot_elements(&all);
    let original_bounds = originals.iter().map(|(id, e)| (id.clone(), doc.element_bounds(e))).collect();
    Some(ResizeGesture { handle, offset, ids, originals, original_bounds })
}

/// `getResizedElementAbsoluteCoords`: the absolute box the element would have at `(w, h)`.
fn resized_abs_coords(doc: &Document, el: &Element, w: f64, h: f64) -> [f64; 4] {
    if !(is_linear(el) || el.kind == "freedraw") {
        return [el.x, el.y, el.x + w, el.y + h];
    }
    let points = rescale_points(0, w, &rescale_points(1, h, &el.points, true), true);
    if el.kind == "freedraw" {
        let (a, b, c, d) = crate::bounds::points_bounds(&points);
        return [a + el.x, b + el.y, c + el.x, d + el.y];
    }
    let mut probe = el.clone();
    probe.points = points.clone();
    let b = excalidraw_render::linear_geometry(&probe).bounds.unwrap_or_else(|| {
        let (a, b, c, d) = crate::bounds::points_bounds(&points);
        [a, b, c, d]
    });
    let _ = doc;
    [b[0] + el.x, b[1] + el.y, b[2] + el.x, b[3] + el.y]
}

/// `rescalePoints`.
fn rescale_points(dimension: usize, new_size: f64, points: &[[f64; 2]], normalize: bool) -> Vec<[f64; 2]> {
    let coords: Vec<f64> = points.iter().map(|p| p[dimension]).collect();
    let max = coords.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min = coords.iter().copied().fold(f64::INFINITY, f64::min);
    let size = max - min;
    let scale = if size == 0.0 { 1.0 } else { new_size / size };
    let mut next_min = f64::INFINITY;
    let scaled: Vec<[f64; 2]> = points
        .iter()
        .map(|p| {
            let mut q = *p;
            q[dimension] = p[dimension] * scale;
            next_min = next_min.min(q[dimension]);
            q
        })
        .collect();
    if !normalize || scaled.len() == 2 {
        return scaled;
    }
    let translation = min - next_min;
    scaled
        .into_iter()
        .map(|mut p| {
            p[dimension] += translation;
            p
        })
        .collect()
}

/// `rescalePointsInElement`.
fn rescaled_points_of(el: &Element, w: f64, h: f64, normalize: bool) -> Option<Vec<[f64; 2]>> {
    (is_linear(el) || el.kind == "freedraw")
        .then(|| rescale_points(0, w, &rescale_points(1, h, &el.points, normalize), normalize))
}

/// `getResizeAnchor` + `getResizedOrigin`.
#[allow(clippy::too_many_arguments)]
fn resized_origin(
    prev: Point,
    prev_w: f64,
    prev_h: f64,
    w: f64,
    h: f64,
    angle: f64,
    handle: HandleKind,
    keep_aspect: bool,
    from_center: bool,
) -> Point {
    use HandleKind::*;
    #[derive(PartialEq)]
    enum Anchor {
        TopLeft,
        TopRight,
        BottomLeft,
        BottomRight,
        West,
        North,
        East,
        South,
        Center,
    }
    let anchor = if from_center {
        Anchor::Center
    } else if keep_aspect {
        match handle {
            N => Anchor::South,
            E => Anchor::West,
            S => Anchor::North,
            W => Anchor::East,
            NE => Anchor::BottomLeft,
            NW => Anchor::BottomRight,
            SE => Anchor::TopLeft,
            _ => Anchor::TopRight,
        }
    } else if matches!(handle, E | SE | S) {
        Anchor::TopLeft
    } else if matches!(handle, N | NW | W) {
        Anchor::BottomRight
    } else if handle == NE {
        Anchor::BottomLeft
    } else {
        Anchor::TopRight
    };
    let (x, y) = (prev.x, prev.y);
    let (cos, sin) = (angle.cos(), angle.sin());
    match anchor {
        Anchor::TopLeft => Point::new(
            x + (prev_w - w) / 2.0 + ((w - prev_w) / 2.0) * cos + ((prev_h - h) / 2.0) * sin,
            y + (prev_h - h) / 2.0 + ((w - prev_w) / 2.0) * sin + ((h - prev_h) / 2.0) * cos,
        ),
        Anchor::TopRight => Point::new(
            x + ((prev_w - w) / 2.0) * (cos + 1.0) + ((prev_h - h) / 2.0) * sin,
            y + (prev_h - h) / 2.0 + ((prev_w - w) / 2.0) * sin + ((h - prev_h) / 2.0) * cos,
        ),
        Anchor::BottomLeft => Point::new(
            x + ((prev_w - w) / 2.0) * (1.0 - cos) + ((h - prev_h) / 2.0) * sin,
            y + ((prev_h - h) / 2.0) * (cos + 1.0) + ((w - prev_w) / 2.0) * sin,
        ),
        Anchor::BottomRight => Point::new(
            x + ((prev_w - w) / 2.0) * (cos + 1.0) + ((h - prev_h) / 2.0) * sin,
            y + ((prev_h - h) / 2.0) * (cos + 1.0) + ((prev_w - w) / 2.0) * sin,
        ),
        Anchor::Center => Point::new(x - (w - prev_w) / 2.0, y - (h - prev_h) / 2.0),
        Anchor::East => {
            Point::new(x + ((prev_w - w) / 2.0) * (cos + 1.0), y + ((prev_w - w) / 2.0) * sin + (prev_h - h) / 2.0)
        }
        Anchor::West => {
            Point::new(x + ((prev_w - w) / 2.0) * (1.0 - cos), y + ((w - prev_w) / 2.0) * sin + (prev_h - h) / 2.0)
        }
        Anchor::North => {
            Point::new(x + (prev_w - w) / 2.0 + ((prev_h - h) / 2.0) * sin, y + ((h - prev_h) / 2.0) * (cos - 1.0))
        }
        Anchor::South => {
            Point::new(x + (prev_w - w) / 2.0 + ((h - prev_h) / 2.0) * sin, y + ((prev_h - h) / 2.0) * (cos + 1.0))
        }
    }
}

fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

pub(crate) fn resize(doc: &mut Document, g: &ResizeGesture, pointer: Point, mods: Modifiers) {
    // `getGridPoint(pointer - resize.offset)` in `maybeHandleResize`.
    let at = Point::new(pointer.x - g.offset.x, pointer.y - g.offset.y);
    let Point { x: px, y: py } = crate::grid::grid_point(at, doc.snap_grid(mods));
    if let [id] = g.ids.as_slice() {
        let (Some(latest), Some(orig)) = (doc.element(id).cloned(), g.originals.get(id).cloned()) else { return };
        if is_text(&orig) {
            resize_single_text(doc, &latest, &orig, g.handle, mods.alt, px, py);
            doc.update_bound_elements(id, None, &[]);
            return;
        }
        let (nw, nh) = next_single_size(doc, &latest, &orig, g.handle, px, py, mods.shift, mods.alt);
        resize_single(doc, g, &latest, &orig, nw, nh, g.handle, mods.shift, mods.alt);
    } else {
        resize_multiple(doc, g, px, py, mods.shift, mods.alt);
    }
}

/// `getNextSingleWidthAndHeightFromPointer`.
#[allow(clippy::too_many_arguments)]
fn next_single_size(
    doc: &Document,
    latest: &Element,
    orig: &Element,
    handle: HandleKind,
    px: f64,
    py: f64,
    keep_aspect: bool,
    from_center: bool,
) -> (f64, f64) {
    use HandleKind::*;
    let [x1, y1, x2, y2] = resized_abs_coords(doc, orig, orig.width, orig.height);
    let center = Point::new((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let rp = rot(Point::new(px, py), center, -orig.angle);
    let [ex1, ey1, ex2, ey2] = resized_abs_coords(doc, latest, latest.width, latest.height);
    let (cur_w, cur_h) = (ex2 - ex1, ey2 - ey1);
    let (start_w, start_h) = (x2 - x1, y2 - y1);
    let mut sx = start_w / cur_w;
    let mut sy = start_h / cur_h;
    let has = |c: char| format!("{handle:?}").to_lowercase().contains(c);
    if has('e') {
        sx = (rp.x - x1) / cur_w;
    }
    if has('s') {
        sy = (rp.y - y1) / cur_h;
    }
    if has('w') {
        sx = (x2 - rp.x) / cur_w;
    }
    if has('n') {
        sy = (y2 - rp.y) / cur_h;
    }
    let mut nw = latest.width * sx;
    let mut nh = latest.height * sy;
    if from_center {
        nw = 2.0 * nw - orig.width;
        nh = 2.0 * nh - orig.height;
    }
    if keep_aspect {
        let wr = nw.abs() / orig.width;
        let hr = nh.abs() / orig.height;
        if matches!(handle, N | S | E | W) {
            nh *= wr;
            nw *= hr;
        } else {
            let ratio = wr.max(hr);
            nw = orig.width * ratio * js_sign(nw);
            nh = orig.height * ratio * js_sign(nh);
        }
    }
    (nw, nh)
}

/// `measureFontSizeFromWidth`: the font size for a text that should become `next_width` wide.
fn font_size_from_width(doc: &Document, text: &Element, next_width: f64) -> Option<f64> {
    let mut width = text.width;
    if let Some(c) = text.container_id.as_deref().and_then(|c| doc.element(c)) {
        width = bound_text_max_width(c, Some(text));
    }
    let next = text.font_size * (next_width / width);
    (next >= MIN_FONT_SIZE).then_some(next)
}

/// `resizeSingleElement`.
#[allow(clippy::too_many_arguments)]
fn resize_single(
    doc: &mut Document,
    g: &ResizeGesture,
    latest: &Element,
    orig: &Element,
    mut next_w: f64,
    mut next_h: f64,
    handle: HandleKind,
    keep_aspect: bool,
    from_center: bool,
) {
    let bound_text = doc.bound_text(&latest.id).cloned();
    let mut bound_font: Option<f64> = None;
    if let Some(text) = &bound_text {
        if let Some(orig_text) = g.originals.get(&text.id) {
            bound_font = Some(orig_text.font_size);
        }
        if keep_aspect {
            let mut updated = latest.clone();
            updated.width = next_w;
            updated.height = next_h;
            let max_w = bound_text_max_width(&updated, Some(text));
            match font_size_from_width(doc, text, max_w) {
                Some(size) => bound_font = Some(size),
                None => return,
            }
        } else {
            let lh = text.line_height.unwrap_or(1.25);
            let min_w = approx_min_line_width(text);
            let min_h = text.font_size * lh + 10.0;
            next_w = next_w.max(min_w);
            next_h = next_h.max(min_h);
        }
    }
    let mut rescaled = rescaled_points_of(orig, next_w, next_h, true);
    let mut prev_origin = Point::new(orig.x, orig.y);
    let orig_bounds = g.original_bounds.get(&orig.id).copied().unwrap_or_else(|| doc.element_bounds(orig));
    if is_linear(orig) {
        prev_origin = Point::new(orig_bounds[0], orig_bounds[1]);
    }
    let mut origin = resized_origin(
        prev_origin,
        orig.width,
        orig.height,
        next_w,
        next_h,
        orig.angle,
        handle,
        keep_aspect,
        from_center,
    );
    if is_linear(orig)
        && let Some(points) = rescaled.as_mut()
    {
        origin.x += orig.x - prev_origin.x;
        origin.y += orig.y - prev_origin.y;
        let (sx, sy) = (points[0][0], points[0][1]);
        origin.x += sx;
        origin.y += sy;
        for p in points.iter_mut() {
            p[0] -= sx;
            p[1] -= sy;
        }
    }
    if next_w < 0.0 {
        origin.x += next_w;
    }
    if next_h < 0.0 {
        origin.y += next_h;
    }
    let image_scale = orig.scale.map(|s| {
        [
            (if js_sign(next_w) != 0.0 { js_sign(next_w) } else { s[0] }) * s[0],
            (if js_sign(next_h) != 0.0 { js_sign(next_h) } else { s[1] }) * s[1],
        ]
    });
    if latest.kind == "arrow"
        && let Some(text) = &bound_text
        && keep_aspect
    {
        let size = (next_w / latest.width) * text.font_size;
        if size < MIN_FONT_SIZE {
            return;
        }
        bound_font = Some(size);
    }
    if next_w != 0.0 && next_h != 0.0 && origin.x.is_finite() && origin.y.is_finite() {
        doc.update(&latest.id, |e| {
            e.x = origin.x;
            e.y = origin.y;
            e.width = next_w.abs();
            e.height = next_h.abs();
            if let Some(points) = rescaled {
                e.points = points;
            }
            if let Some(s) = image_scale {
                e.scale = Some(s);
            }
        });
        doc.update_bound_elements(&latest.id, Some((next_w, next_h)), &[]);
        if let (Some(text), Some(size)) = (&bound_text, bound_font) {
            doc.update(&text.id, |e| e.font_size = size);
        }
        doc.handle_bind_text_resize(&latest.id, Some(handle), keep_aspect);
    }
}

/// `getApproxMinLineWidth` for the font of a text element.
fn approx_min_line_width(text: &Element) -> f64 {
    let widest = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
        .chars()
        .map(|c| excalidraw_render::text::text_width(&c.to_string(), text.font_family, text.font_size))
        .fold(0.0, f64::max);
    widest + 10.0
}

/// `resizeSingleTextElement`: corners scale the font, the sides wrap the text.
#[allow(clippy::too_many_arguments)]
fn resize_single_text(
    doc: &mut Document,
    element: &Element,
    orig: &Element,
    handle: HandleKind,
    from_center: bool,
    px: f64,
    py: f64,
) {
    use HandleKind::*;
    let [x1, y1, x2, y2, cx, cy] = doc.abs_coords(element);
    let rp = rot(Point::new(px, py), Point::new(cx, cy), -element.angle);
    let (mut scale_x, mut scale_y) = (0.0, 0.0);
    if !matches!(handle, E | W) {
        let name = format!("{handle:?}").to_lowercase();
        if name.contains('e') {
            scale_x = (rp.x - x1) / (x2 - x1);
        }
        if name.contains('w') {
            scale_x = (x2 - rp.x) / (x2 - x1);
        }
        if name.contains('n') {
            scale_y = (y2 - rp.y) / (y2 - y1);
        }
        if name.contains('s') {
            scale_y = (rp.y - y1) / (y2 - y1);
        }
    }
    let scale = f64::max(scale_x, scale_y);
    if scale > 0.0 {
        let (nw, nh) = (element.width * scale, element.height * scale);
        let Some(size) = font_size_from_width(doc, element, nw) else { return };
        let (start_tl, start_br, start_c) = ((x1, y1), (x2, y2), (cx, cy));
        let mut tl = Point::new(x1, y1);
        if matches!(handle, N | W | NW) {
            tl = Point::new(start_br.0 - nw.abs(), start_br.1 - nh.abs());
        }
        if handle == NE {
            tl = Point::new(start_tl.0, start_br.1 - nh.abs());
        }
        if handle == SW {
            tl = Point::new(start_br.0 - nw.abs(), start_tl.1);
        }
        if matches!(handle, S | N) {
            tl.x = start_c.0 - nw / 2.0;
        }
        if matches!(handle, E | W) {
            tl.y = start_c.1 - nh / 2.0;
        }
        if from_center {
            tl.x = start_c.0 - nw.abs() / 2.0;
            tl.y = start_c.1 - nh.abs() / 2.0;
        }
        let angle = element.angle;
        let c = Point::new(cx, cy);
        let rotated_tl = rot(tl, c, angle);
        let new_center = Point::new(tl.x + nw.abs() / 2.0, tl.y + nh.abs() / 2.0);
        let rotated_center = rot(new_center, c, angle);
        let tl = rot(rotated_tl, rotated_center, -angle);
        doc.update(&element.id, |e| {
            e.font_size = size;
            e.width = nw;
            e.height = nh;
            e.x = tl.x;
            e.y = tl.y;
        });
    }
    if matches!(handle, E | W) {
        let [sx1, sy1, sx2, sy2] = [orig.x, orig.y, orig.x + orig.width, orig.y + orig.height];
        let start_c = Point::new((sx1 + sx2) / 2.0, (sy1 + sy2) / 2.0);
        let rp = rot(Point::new(px, py), start_c, -orig.angle);
        let current_w = element.width;
        let start_w = sx2 - sx1;
        let lh = element.line_height.unwrap_or(1.25);
        let min_w = measure_text("", element.font_family, element.font_size, lh).0 + 10.0;
        let mut scale_x = start_w / current_w;
        if handle == E {
            scale_x = (rp.x - sx1) / current_w;
        }
        if handle == W {
            scale_x = (sx2 - rp.x) / current_w;
        }
        let new_w = if element.width * scale_x < min_w { min_w } else { element.width * scale_x };
        let original = element.original_text.clone().unwrap_or_else(|| element.text.clone());
        let text = wrap_text(&original, element.font_family, element.font_size, new_w.abs());
        let (_, new_h) = measure_text(&text, element.font_family, element.font_size, lh);
        let (bw, bh) = (new_w, new_h);
        let mut tl = Point::new(sx1, sy1);
        if matches!(handle, N | W | NW) {
            tl = Point::new(sx2 - bw.abs(), sy1);
        }
        let angle = orig.angle;
        let rotated_tl = rot(tl, start_c, angle);
        let new_center = Point::new(tl.x + bw.abs() / 2.0, tl.y + bh.abs() / 2.0);
        let rotated_center = rot(new_center, start_c, angle);
        let tl = rot(rotated_tl, rotated_center, -angle);
        doc.update(&element.id, |e| {
            e.width = new_w.abs();
            e.height = new_h.abs();
            e.x = tl.x;
            e.y = tl.y;
            e.text = text;
            e.auto_resize = false;
        });
    }
}

/// `getNextMultipleWidthAndHeightFromPointer` + `resizeMultipleElements`.
fn resize_multiple(doc: &mut Document, g: &ResizeGesture, px: f64, py: f64, keep_aspect_mod: bool, from_center: bool) {
    use HandleKind::*;
    let handle = g.handle;
    // Common bounding box of the originals (bound text of arrows included via the arrow).
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for id in &g.ids {
        if let Some(ob) = g.original_bounds.get(id) {
            b[0] = b[0].min(ob[0]);
            b[1] = b[1].min(ob[1]);
            b[2] = b[2].max(ob[2]);
            b[3] = b[3].max(ob[3]);
        }
    }
    let (min_x, min_y, max_x, max_y) = (b[0], b[1], b[2], b[3]);
    let (width, height) = (max_x - min_x, max_y - min_y);
    let (mid_x, mid_y) = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let (anchor_x, anchor_y) = if from_center {
        (mid_x, mid_y)
    } else {
        match handle {
            NE => (min_x, max_y),
            SE => (min_x, min_y),
            SW => (max_x, min_y),
            NW => (max_x, max_y),
            E => (min_x, min_y + height / 2.0),
            W => (max_x, min_y + height / 2.0),
            N => (min_x + width / 2.0, max_y),
            S => (min_x + width / 2.0, min_y),
            Rotation => return,
        }
    };
    let center_scale = if from_center { 2.0 } else { 1.0 };
    let nan0 = |v: f64| if v.is_nan() { 0.0 } else { v };
    let scale = f64::max(nan0((px - anchor_x).abs() / width), nan0((py - anchor_y).abs() / height)) * center_scale;
    let name = format!("{handle:?}").to_lowercase();
    let has = |c: char| name.contains(c);
    let mut next_w = if has('e') || has('w') { (px - anchor_x).abs() * center_scale } else { width };
    let mut next_h = if has('n') || has('s') { (py - anchor_y).abs() * center_scale } else { height };
    if keep_aspect_mod {
        next_w = width * scale * js_sign(px - anchor_x);
        next_h = height * scale * js_sign(py - anchor_y);
    }
    let (flip_x, flip_y) = match handle {
        NE => (px < anchor_x, py > anchor_y),
        SE => (px < anchor_x, py < anchor_y),
        SW => (px > anchor_x, py < anchor_y),
        NW => (px > anchor_x, py > anchor_y),
        E => (px < anchor_x, false),
        W => (px > anchor_x, false),
        N => (false, py > anchor_y),
        S => (false, py < anchor_y),
        Rotation => return,
    };
    if next_h == 0.0 || next_w == 0.0 {
        return;
    }
    if keep_aspect_mod && (next_w / next_h - width / height).abs() > 0.001 {
        next_w = next_h * (width / height);
    }
    let mut scale_x = if has('e') || has('w') { next_w.abs() / width } else { 1.0 };
    let mut scale_y = if has('n') || has('s') { next_h.abs() / height } else { 1.0 };
    let overall = if name.len() == 1 {
        if has('e') || has('w') { scale_x } else { scale_y }
    } else {
        f64::max(nan0(next_w.abs() / width), nan0(next_h.abs() / height))
    };
    let targets: Vec<(Element, Element)> =
        g.ids.iter().filter_map(|id| Some((g.originals.get(id)?.clone(), doc.element(id)?.clone()))).collect();
    let keep_aspect = keep_aspect_mod
        || targets.iter().any(|(_, latest)| latest.angle != 0.0 || is_text(latest) || !latest.group_ids.is_empty());
    if keep_aspect {
        scale_x = overall;
        scale_y = overall;
    }
    let (fx, fy) = (if flip_x { -1.0 } else { 1.0 }, if flip_y { -1.0 } else { 1.0 });
    struct Update {
        id: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        angle: f64,
        points: Option<Vec<[f64; 2]>>,
        font_size: Option<f64>,
        image_scale: Option<[f64; 2]>,
        bound_font: Option<f64>,
    }
    let mut updates: Vec<Update> = Vec::new();
    for (orig, latest) in &targets {
        // Bound text is updated along with its container.
        if is_text(orig) && orig.container_id.is_some() {
            continue;
        }
        let (w, h) = (orig.width * scale_x, orig.height * scale_y);
        let angle = normalize_radians(orig.angle * fx * fy);
        let linear_or_free = is_linear(orig) || orig.kind == "freedraw";
        let (ox, oy) = (orig.x - anchor_x, orig.y - anchor_y);
        let shift_x = if flip_x && !linear_or_free { w } else { 0.0 };
        let shift_y = if flip_y && !linear_or_free { h } else { 0.0 };
        let x = anchor_x + fx * (ox * scale_x + shift_x);
        let y = anchor_y + fy * (oy * scale_y + shift_y);
        let points = rescaled_points_of(orig, w * fx, h * fy, false);
        let mut u = Update {
            id: latest.id.clone(),
            x,
            y,
            width: w,
            height: h,
            angle,
            points,
            font_size: None,
            image_scale: orig.scale.map(|s| [s[0] * fx, s[1] * fy]),
            bound_font: None,
        };
        if is_text(orig) {
            let Some(size) = font_size_from_width(doc, orig, w) else { return };
            u.font_size = Some(size);
        }
        if let Some(bt_id) = doc.bound_text_id(&orig.id)
            && let Some(bt) = g.originals.get(&bt_id)
        {
            if keep_aspect {
                let size = bt.font_size * overall;
                if size < MIN_FONT_SIZE {
                    return;
                }
                u.bound_font = Some(size);
            } else {
                u.bound_font = Some(bt.font_size);
            }
        }
        updates.push(u);
    }
    let all_ids: Vec<String> = updates.iter().map(|u| u.id.clone()).collect();
    for u in updates {
        doc.update(&u.id, |e| {
            e.x = u.x;
            e.y = u.y;
            e.width = u.width;
            e.height = u.height;
            e.angle = u.angle;
            if let Some(p) = &u.points {
                e.points = p.clone();
            }
            if let Some(s) = u.font_size {
                e.font_size = s;
            }
            if let Some(s) = u.image_scale {
                e.scale = Some(s);
            }
        });
        doc.update_bound_elements(&u.id, Some((u.width, u.height)), &all_ids);
        if let (Some(bt), Some(size)) = (doc.bound_text_id(&u.id), u.bound_font) {
            let linear = doc.element(&u.id).is_some_and(is_linear);
            doc.update(&bt, |e| {
                e.font_size = size;
                if !linear {
                    e.angle = u.angle;
                }
            });
            doc.handle_bind_text_resize(&u.id, Some(handle), true);
        }
    }
}

pub(crate) fn finish_resize(doc: &mut Document, g: ResizeGesture, zoom: f64) -> bool {
    let resized = g.ids.iter().any(|id| match (doc.element(id), g.originals.get(id)) {
        (Some(now), Some(orig)) => {
            now.width != orig.width || now.height != orig.height || now.x != orig.x || now.y != orig.y
        }
        _ => false,
    });
    if resized {
        rebind_selected_arrows(doc, &g.ids, zoom);
        // A resized frame takes in or lets go of elements (`getElementsInResizingFrame`).
        for id in &g.ids {
            if doc.element(id).is_some_and(is_frame) {
                let children = doc.elements_in_resizing_frame(id);
                doc.replace_all_elements_in_frame(&children, id);
            }
        }
    }
    doc.commit();
    resized
}

// ---------------------------------------------------------------------------- point drag

pub(crate) fn begin_point_drag(
    doc: &Document,
    element: &str,
    index: usize,
    pointer: Point,
) -> Option<PointDragGesture> {
    let el = doc.element(element).filter(|e| is_linear(e) && !e.is_deleted)?;
    if index >= el.points.len() {
        return None;
    }
    let p = doc.linear_point_global(el, index as isize);
    Some(PointDragGesture { element: element.to_string(), index, offset: Point::new(pointer.x - p.x, pointer.y - p.y) })
}

pub(crate) fn drag_point(
    doc: &mut Document,
    g: &PointDragGesture,
    pointer: Point,
    zoom: f64,
    mods: Modifiers,
) -> Option<String> {
    let el = doc.element(&g.element).cloned()?;
    // `handlePointDragging`: `_getShiftLockedDelta` and `createPointAt` snap to the grid.
    let grid = doc.snap_grid(mods);
    let new_point = if mods.shift && el.points.len() > 1 {
        let reference = el.points[if g.index == 0 { 1 } else { g.index - 1 }];
        doc.shift_locked_point(&el, reference, crate::grid::grid_point(pointer, grid))
    } else {
        let at = Point::new(pointer.x - g.offset.x, pointer.y - g.offset.y);
        doc.create_point_at(&el, crate::grid::grid_point(at, grid))
    };
    doc.move_points(&g.element, &[(g.index, new_point)], (None, None));
    doc.redraw_arrow_label(&g.element);
    let el = doc.element(&g.element).cloned()?;
    let is_end = g.index == 0 || g.index == el.points.len() - 1;
    if el.kind == "arrow" && is_end && !mods.ctrl {
        let p = doc.linear_point_global(&el, g.index as isize);
        return doc.hovered_element_for_binding(p, zoom);
    }
    None
}

pub(crate) fn finish_point_drag(doc: &mut Document, g: PointDragGesture, zoom: f64, mods: Modifiers) -> bool {
    let Some(el) = doc.element(&g.element).cloned() else { return false };
    let last = el.points.len().saturating_sub(1);
    doc.rebind_after_endpoint_drag(&g.element, g.index == 0, g.index == last, zoom, !mods.ctrl);
    doc.redraw_arrow_label(&g.element);
    doc.commit()
}
