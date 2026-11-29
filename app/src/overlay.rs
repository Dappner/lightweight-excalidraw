//! Everything drawn over the scene while editing: the selection outline and transform handles, the
//! dashed outlines of selected groups, the box selection, the binding and frame highlights, the
//! frames' name labels and the eraser. Drawn with egui every frame, at constant
//! on-screen size, so the pointer never lags behind the (worker thread) render.
//!
//! Colours and sizes follow Excalidraw's `renderInteractiveScene.ts` and `renderElement.ts`
//! (`renderSelectionElement`), MIT licensed. In the dark theme excalidraw.com shows its canvases
//! through `THEME_FILTER` (the interactive canvas with the overlay too), so every colour here goes
//! through [`ink`]; the selection colour is the dark theme's `--color-selection`.

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Shape, Stroke, StrokeKind, Vec2, epaint::PathShape, pos2};
use excalidraw_edit::{Document, Element, HandleKind, OrientedRect, Point, SelectionOverlay};

use crate::editor::Editor;
use crate::icons::{Glyph, Icons};
use crate::tool::Tool;
use crate::view::View;

/// `--color-selection`, light theme.
const SELECTION: Color32 = Color32::from_rgb(0x69, 0x65, 0xdb);
/// `--color-selection` in the dark theme ("will be inverted to a lighter color" by the filter).
const SELECTION_DARK_THEME: Color32 = Color32::from_rgb(0x35, 0x30, 0xc4);
/// The selection colour on a dark drawing background in the light theme: the dark theme's
/// selection colour as it comes out of the canvas filter, so it shows on the dark background.
const SELECTION_ON_DARK: Color32 = Color32::from_rgb(0xa8, 0xa5, 0xff);
/// Linear point handles: stroke `#5e5ad8`, fill white at 90%.
const POINT_STROKE: Color32 = Color32::from_rgb(0x5e, 0x5a, 0xd8);
const POINT_FILL: Color32 = Color32::from_rgba_premultiplied(230, 230, 230, 230);
/// `POINT_HANDLE_SIZE / 2`, in screen points.
const POINT_RADIUS: f32 = 5.0;
/// `BINDING_HIGHLIGHT_THICKNESS` and `_OFFSET`.
const BINDING_THICKNESS: f32 = 10.0;
const BINDING_OFFSET: f32 = 4.0;
/// Selected groups: `oc.black`, dashed 8 on and 4 off (`renderSelectionBorder` with `dashed`).
const GROUP_OUTLINE: Color32 = Color32::BLACK;
/// The same through the dark theme's canvas inversion.
const GROUP_OUTLINE_ON_DARK: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xdd);
const GROUP_DASH: f32 = 8.0;
const GROUP_GAP: f32 = 4.0;
/// `renderFrameHighlight` and `renderElementsBoxHighlight`: `rgb(0,118,255)`; the frame's line is
/// `FRAME_STYLE.strokeWidth` wide with `FRAME_STYLE.radius` corners (screen points).
const FRAME_HIGHLIGHT: Color32 = Color32::from_rgb(0, 118, 255);
const FRAME_HIGHLIGHT_WIDTH: f32 = 2.0;
const FRAME_HIGHLIGHT_RADIUS: f64 = 8.0;
/// `DEFAULT_TRANSFORM_HANDLE_SPACING * 2`: padding of the box around an element to highlight.
const BOX_HIGHLIGHT_PADDING: f64 = 4.0;
/// The link icon's stroke (`#1971c2`, in `EXTERNAL_LINK_IMG` and `ELEMENT_LINK_IMG`).
const LINK_ICON: Color32 = Color32::from_rgb(0x19, 0x71, 0xc2);
/// `FRAME_STYLE.nameColorLightTheme` and `nameColorDarkTheme`: the frame name labels, which are
/// HTML over the canvas on excalidraw.com and so never go through the dark theme's filter.
const FRAME_NAME_LIGHT: Color32 = Color32::from_rgb(0x99, 0x99, 0x99);
const FRAME_NAME_DARK: Color32 = Color32::from_rgb(0x7a, 0x7a, 0x7a);
/// Eraser cursor circle radius, as in `setEraserCursor`.
const ERASER_RADIUS: f32 = 5.0;

/// Scene to screen mapping for one canvas.
#[derive(Clone, Copy)]
pub struct Mapper {
    pub view: View,
    /// The canvas' top-left corner on screen.
    pub origin: Vec2,
}

impl Mapper {
    pub fn pt(&self, p: Point) -> Pos2 {
        self.view.scene_to_canvas(pos2(p.x as f32, p.y as f32)) + self.origin
    }

    fn zoom(&self) -> f32 {
        self.view.zoom
    }
}

/// A colour drawn on Excalidraw's canvases as the theme shows it: unchanged in the light theme,
/// through `THEME_FILTER` in the dark one (`#ffffff` becomes `#121212`). Alpha is kept.
pub fn ink(c: Color32, dark: bool) -> Color32 {
    if !dark {
        return c;
    }
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let f = excalidraw_render::theme::theme_filter(excalidraw_render::color::Rgba { r, g, b, a });
    Color32::from_rgba_unmultiplied(f.r, f.g, f.b, f.a)
}

/// The overlay's colours for one frame.
struct Inks {
    selection: Color32,
    group: Color32,
    handle_fill: Color32,
    point_fill: Color32,
    point_stroke: Color32,
    frame: Color32,
    binding: Color32,
    box_fill: Color32,
}

impl Inks {
    fn new(background: Color32, dark: bool) -> Self {
        let on_dark_background = !dark && luminance(background) < 0.4;
        let (selection, group) = if dark {
            (ink(SELECTION_DARK_THEME, true), ink(GROUP_OUTLINE, true))
        } else if on_dark_background {
            (SELECTION_ON_DARK, GROUP_OUTLINE_ON_DARK)
        } else {
            (SELECTION, GROUP_OUTLINE)
        };
        Self {
            selection,
            group,
            handle_fill: ink(Color32::WHITE, dark),
            point_fill: ink(POINT_FILL, dark),
            point_stroke: ink(POINT_STROKE, dark),
            frame: ink(FRAME_HIGHLIGHT, dark),
            binding: ink(Color32::from_black_alpha(13), dark),
            box_fill: ink(Color32::from_rgba_unmultiplied(0, 0, 200, 10), dark),
        }
    }
}

/// Draws the overlay for `doc` and `editor` into `painter`. `background` is the scene's background
/// as shown (used to pick the selection colour); `dark` is the canvas theme.
pub fn paint(painter: &Painter, m: &Mapper, doc: &Document, editor: &Editor, background: Color32, dark: bool) {
    let inks = Inks::new(background, dark);
    let zoom = f64::from(m.zoom());

    if let Some(id) = editor.binding_highlight()
        && let Some(element) = doc.element(id)
    {
        binding_highlight(painter, m, element, inks.binding);
    }

    if let Some(frame) = editor.frame_highlight().and_then(|id| doc.element(id)) {
        frame_highlight(painter, m, frame, inks.frame);
    }
    if let Some(frame) = editor.frame_being_drawn() {
        elements_box_highlight(painter, m, doc, &doc.elements_in_resizing_frame(frame), inks.frame);
    }

    if !editor.is_editing_text() && editor.tool == Tool::Selection {
        selection_overlay(painter, m, &doc.selection_overlay(zoom), doc.selection().len(), &inks);
    }

    if let Some(rect) = editor.box_select() {
        let a = m.pt(Point::new(rect.x, rect.y));
        let b = m.pt(Point::new(rect.x + rect.width, rect.y + rect.height));
        let screen = eframe::egui::Rect::from_two_pos(a, b);
        painter.rect_filled(screen, 0.0, inks.box_fill);
        painter.rect_stroke(screen, 0.0, Stroke::new(1.0_f32, inks.selection), StrokeKind::Middle);
    }
}

fn selection_overlay(painter: &Painter, m: &Mapper, overlay: &SelectionOverlay, selected: usize, inks: &Inks) {
    let (color, group_color) = (inks.selection, inks.group);
    let stroke = Stroke::new(1.0_f32, color);
    // A lone straight line or arrow shows only its point handles, no box (`shouldShowBoundingBox`).
    let boxed = !(overlay.handles.handles.is_empty() && !overlay.linear_handles.is_empty());
    for outline in overlay.outlines.iter().filter(|_| boxed) {
        painter.add(closed(corners(m, outline), stroke));
    }
    for outline in &overlay.group_outlines {
        let mut points = corners(m, outline).to_vec();
        points.push(points[0]);
        painter.extend(Shape::dashed_line(&points, Stroke::new(1.0_f32, group_color), GROUP_DASH, GROUP_GAP));
    }
    if selected > 1
        && let Some(group) = &overlay.group_box
    {
        // The group box is dashed: `setLineDash([2 / zoom])`, two points on, two off.
        let mut points = corners(m, group).to_vec();
        points.push(points[0]);
        painter.extend(Shape::dashed_line(&points, stroke, 2.0, 2.0));
    }
    for handle in &overlay.handles.handles {
        let center = m.pt(Point::new(handle.x + handle.width / 2.0, handle.y + handle.height / 2.0));
        let size = handle.width as f32 * m.zoom();
        if handle.kind == HandleKind::Rotation {
            painter.circle(center, size / 2.0, inks.handle_fill, stroke);
        } else {
            let rect = eframe::egui::Rect::from_center_size(center, Vec2::splat(size));
            painter.rect(rect, CornerRadius::same(2), inks.handle_fill, stroke, StrokeKind::Middle);
        }
    }
    for handle in overlay.linear_handles.iter().filter(|h| !h.is_midpoint) {
        painter.circle(m.pt(handle.point), POINT_RADIUS, inks.point_fill, Stroke::new(1.0_f32, inks.point_stroke));
    }
}

/// The link icons of the linked elements that are not selected (`renderLinkIcon`): a white
/// square [`excalidraw_edit::link::DEFAULT_LINK_SIZE`] points wide with the external-link icon (or
/// the element-link arrow), turned with the element. Excalidraw draws them on its static canvas
/// right after each element; here they are drawn over the scene with the rest of the overlay, so
/// an element on top doesn't cover another's icon. Never part of an export. On the static canvas
/// they go through the dark theme's filter like the scene.
pub fn link_icons(
    painter: &Painter,
    ctx: &eframe::egui::Context,
    icons: &mut Icons,
    m: &Mapper,
    doc: &Document,
    dark: bool,
) {
    use eframe::egui::{Mesh, Rect, emath::Rot2};
    for (_, icon) in doc.link_icons(f64::from(m.zoom())) {
        let center = m.pt(icon.rect.center());
        let size = icon.rect.width as f32 * m.zoom();
        let rect = Rect::from_center_size(center, Vec2::splat(size));
        let turn = Rot2::from_angle(icon.angle as f32);
        let mut back = Mesh::default();
        back.add_colored_rect(rect, ink(Color32::WHITE, dark));
        back.rotate(turn, center);
        painter.add(back);
        let glyph = if icon.element_link { Glyph::ElementLink } else { Glyph::ExternalLink };
        let mut front = Mesh::with_texture(icons.get(ctx, glyph, false, ink(LINK_ICON, dark)).id());
        front.add_rect_with_uv(rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        front.rotate(turn, center);
        painter.add(front);
    }
}

/// The frames' name labels (`renderFrameNames`): 14px Assistant (the `--ui-font` they inherit)
/// at any zoom just above each frame's top-left corner (see [`Document::frame_name`]), in
/// `nameColorLightTheme` or `nameColorDarkTheme`. The frame being renamed (`renaming`) shows its
/// field instead.
pub fn frame_names(
    painter: &Painter,
    ctx: &eframe::egui::Context,
    m: &Mapper,
    doc: &Document,
    renaming: Option<&str>,
    dark: bool,
) {
    let names = doc.frame_names(f64::from(m.zoom()));
    if names.is_empty() {
        return;
    }
    let family = crate::text_editor::ensure_font(ctx, excalidraw_render::text::ASSISTANT);
    let font = eframe::egui::FontId::new(excalidraw_edit::FRAME_NAME_FONT_SIZE as f32, family);
    let color = if dark { FRAME_NAME_DARK } else { FRAME_NAME_LIGHT };
    for name in names.iter().filter(|n| Some(n.frame.as_str()) != renaming) {
        let a = m.pt(Point::new(name.rect.x, name.rect.y));
        let b = m.pt(Point::new(name.rect.x + name.rect.width, name.rect.y + name.rect.height));
        let rect = eframe::egui::Rect::from_two_pos(a, b);
        if !painter.clip_rect().intersects(rect) {
            continue;
        }
        // The line box is 1.25 high; the text sits in its middle (CSS half-leading).
        painter.text(rect.left_center(), eframe::egui::Align2::LEFT_CENTER, &name.text, font.clone(), color);
    }
}

/// The frame the dragged selection would join (`renderFrameHighlight`): its box with rounded
/// corners, drawn at constant on-screen width.
fn frame_highlight(painter: &Painter, m: &Mapper, frame: &Element, color: Color32) {
    let zoom = f64::from(m.zoom());
    let rect = OrientedRect { x: frame.x, y: frame.y, width: frame.width, height: frame.height, angle: frame.angle };
    let c = rect.center();
    let radius = (FRAME_HIGHLIGHT_RADIUS / zoom).min(rect.width.abs() / 2.0).min(rect.height.abs() / 2.0);
    let (s, co) = frame.angle.sin_cos();
    let points: Vec<Pos2> = rounded_rect_points(rect.width.abs() / 2.0, rect.height.abs() / 2.0, radius)
        .map(|(dx, dy)| m.pt(Point::new(c.x + dx * co - dy * s, c.y + dx * s + dy * co)))
        .collect();
    painter.add(closed(points, Stroke::new(FRAME_HIGHLIGHT_WIDTH, color)));
}

/// The elements a frame being drawn would take in (`renderElementsBoxHighlight`): one box per
/// selected-whole group and per loose element.
fn elements_box_highlight(painter: &Painter, m: &Mapper, doc: &Document, ids: &[String], color: Color32) {
    let zoom = f64::from(m.zoom());
    let pad = BOX_HIGHLIGHT_PADDING / zoom;
    let stroke = Stroke::new(1.0_f32, color);
    for [x1, y1, x2, y2] in doc.highlight_boxes(ids) {
        let rect = OrientedRect {
            x: x1 - pad,
            y: y1 - pad,
            width: x2 - x1 + 2.0 * pad,
            height: y2 - y1 + 2.0 * pad,
            angle: 0.0,
        };
        painter.add(closed(corners(m, &rect), stroke));
    }
}

/// The outline Excalidraw paints around the shape an arrow end would bind to
/// (`renderBindingHighlightForBindableElement`).
fn binding_highlight(painter: &Painter, m: &Mapper, element: &Element, color: Color32) {
    let zoom = m.zoom();
    let scale = zoom.min(1.0);
    // The line is `BINDING_HIGHLIGHT_THICKNESS / min(zoom, 1)` scene units wide.
    let thickness = BINDING_THICKNESS / scale * zoom;
    let padding = (thickness / 2.0 + BINDING_OFFSET * zoom) / zoom;
    let (x, y, w, h) = (element.x, element.y, element.width, element.height);
    let pad = f64::from(padding);
    let rect =
        OrientedRect { x: x - pad, y: y - pad, width: w + 2.0 * pad, height: h + 2.0 * pad, angle: element.angle };
    let c = rect.center();
    let rotate = |dx: f64, dy: f64| {
        let (s, co) = element.angle.sin_cos();
        Point::new(c.x + dx * co - dy * s, c.y + dx * s + dy * co)
    };
    let points: Vec<Pos2> = match element.kind.as_str() {
        "ellipse" => (0..64)
            .map(|i| {
                let t = f64::from(i) / 64.0 * std::f64::consts::TAU;
                m.pt(rotate(rect.width / 2.0 * t.cos(), rect.height / 2.0 * t.sin()))
            })
            .collect(),
        "diamond" => {
            // Excalidraw grows the diamond along its sides, not just its box.
            let side = w.hypot(h);
            let (wp, hp) = (pad * side / h.max(1e-6), pad * side / w.max(1e-6));
            let (hw, hh) = (w / 2.0 + wp, h / 2.0 + hp);
            if element.roundness.is_some() {
                // Rounded the way the diamond itself is (`getDiamondPoints` with `getCornerRadius`).
                let vr = excalidraw_render::corner_radius(w / 2.0, element).min(hw / 2.0);
                let hr = excalidraw_render::corner_radius(h / 2.0, element).min(hh / 2.0);
                rounded_diamond_points(hw, hh, vr, hr).map(|(dx, dy)| m.pt(rotate(dx, dy))).collect()
            } else {
                [(0.0, -hh), (hw, 0.0), (0.0, hh), (-hw, 0.0)].iter().map(|&(dx, dy)| m.pt(rotate(dx, dy))).collect()
            }
        }
        // A rounded rectangle keeps its rounded corners (`strokeRectWithRotation` with the element's
        // `getCornerRadius`), drawn as quarter circles.
        _ if element.roundness.is_some() => {
            let radius =
                excalidraw_render::corner_radius(w.min(h), element).min(rect.width / 2.0).min(rect.height / 2.0);
            rounded_rect_points(rect.width / 2.0, rect.height / 2.0, radius)
                .map(|(dx, dy)| m.pt(rotate(dx, dy)))
                .collect()
        }
        _ => corners(m, &rect).to_vec(),
    };
    painter.add(closed(points, Stroke::new(thickness, color)));
}

/// The outline of a rectangle with half-size `hw` x `hh` and corners rounded by `radius`, centred on
/// the origin, clockwise from the top-left corner's arc.
fn rounded_rect_points(hw: f64, hh: f64, radius: f64) -> impl Iterator<Item = (f64, f64)> {
    const STEPS: usize = 8;
    // Corner centres and the angle each quarter arc starts at.
    let corners = [
        (-hw + radius, -hh + radius, std::f64::consts::PI),
        (hw - radius, -hh + radius, -std::f64::consts::FRAC_PI_2),
        (hw - radius, hh - radius, 0.0),
        (-hw + radius, hh - radius, std::f64::consts::FRAC_PI_2),
    ];
    corners.into_iter().flat_map(move |(cx, cy, start)| {
        (0..=STEPS).map(move |i| {
            let a = start + std::f64::consts::FRAC_PI_2 * i as f64 / STEPS as f64;
            (cx + radius * a.cos(), cy + radius * a.sin())
        })
    })
}

/// The outline of a diamond with half-size `hw` x `hh` whose points are cut back by `vr`
/// horizontally and `hr` vertically and rounded with a curve through the point, as Excalidraw's
/// rounded diamonds are; centred on the origin, clockwise from the top.
fn rounded_diamond_points(hw: f64, hh: f64, vr: f64, hr: f64) -> impl Iterator<Item = (f64, f64)> {
    const STEPS: usize = 8;
    // Each point, and where the curve around it starts and ends.
    let corners = [
        ((0.0, -hh), (-vr, -hh + hr), (vr, -hh + hr)),
        ((hw, 0.0), (hw - vr, -hr), (hw - vr, hr)),
        ((0.0, hh), (vr, hh - hr), (-vr, hh - hr)),
        ((-hw, 0.0), (-hw + vr, hr), (-hw + vr, -hr)),
    ];
    corners.into_iter().flat_map(|(v, a, b): ((f64, f64), (f64, f64), (f64, f64))| {
        // A cubic with both control points on the point itself.
        (0..=STEPS).map(move |i| {
            let t = i as f64 / STEPS as f64;
            let (u, w1, w2, w3) = ((1.0 - t).powi(3), 3.0 * (1.0 - t).powi(2) * t, 3.0 * (1.0 - t) * t * t, t.powi(3));
            (u * a.0 + (w1 + w2) * v.0 + w3 * b.0, u * a.1 + (w1 + w2) * v.1 + w3 * b.1)
        })
    })
}

/// The eraser's cursor (`setEraserCursor`): a small circle, white inside with a black rim; the
/// other way round in the dark theme. A CSS cursor on excalidraw.com, so not filtered.
pub fn eraser_cursor(painter: &Painter, at: Pos2, dark: bool) {
    let (fill, rim) = if dark { (Color32::BLACK, Color32::WHITE) } else { (Color32::WHITE, Color32::BLACK) };
    painter.circle(at, ERASER_RADIUS, fill, Stroke::new(1.0_f32, rim));
}

fn corners(m: &Mapper, r: &OrientedRect) -> [Pos2; 4] {
    r.corners().map(|p| m.pt(p))
}

fn closed(points: impl Into<Vec<Pos2>>, stroke: Stroke) -> Shape {
    Shape::Path(PathShape::closed_line(points.into(), stroke))
}

fn luminance(c: Color32) -> f32 {
    (0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b())) / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dark_theme_filters_overlay_colours_like_excalidraws_canvas() {
        assert_eq!(ink(Color32::WHITE, true), Color32::from_rgb(0x12, 0x12, 0x12));
        assert_eq!(ink(SELECTION, false), SELECTION);
        // `--color-selection: #3530c4` comes out a light violet. By hand: inverted at 93% to
        // (0.7513, 0.7681, 0.2690); rotated 180 degrees: R = -0.574 * 0.7513 + 1.43 * 0.7681 +
        // 0.144 * 0.2690 = 0.7059 -> 180, G = 0.426 * 0.7513 + 0.43 * 0.7681 + 0.144 * 0.2690 =
        // 0.6891 -> 176, B = 0.426 * 0.7513 + 1.43 * 0.7681 - 0.856 * 0.2690 = 1.1882 -> 255.
        let selection = Inks::new(Color32::from_rgb(0x12, 0x12, 0x12), true).selection;
        assert_eq!(selection, Color32::from_rgb(180, 176, 255));
        // Translucent colours keep their alpha.
        assert_eq!(ink(Color32::from_black_alpha(13), true).a(), 13);
    }

    #[test]
    fn a_rounded_highlight_follows_the_corners() {
        let points: Vec<(f64, f64)> = rounded_rect_points(100.0, 50.0, 20.0).collect();
        // Inside the box, touching each side, and cutting each corner by the radius.
        assert!(points.iter().all(|&(x, y)| x.abs() <= 100.0 + 1e-9 && y.abs() <= 50.0 + 1e-9));
        assert!(points.iter().any(|&(x, _)| (x - 100.0).abs() < 1e-9));
        assert!(points.iter().any(|&(_, y)| (y + 50.0).abs() < 1e-9));
        let corner_gap = points.iter().map(|&(x, y)| (x - 100.0).hypot(y - 50.0)).fold(f64::MAX, f64::min);
        assert!((corner_gap - 20.0 * (std::f64::consts::SQRT_2 - 1.0)).abs() < 1e-6, "{corner_gap}");
        // No radius: the plain rectangle's corners.
        assert!(rounded_rect_points(10.0, 5.0, 0.0).any(|p| p == (10.0, 5.0)));
    }

    #[test]
    fn a_rounded_diamond_highlight_cuts_its_points() {
        let points: Vec<(f64, f64)> = rounded_diamond_points(100.0, 60.0, 20.0, 12.0).collect();
        // With offsets in proportion to the sides: never past the sharp diamond, and none of its
        // four points is reached.
        assert!(points.iter().all(|&(x, y)| x.abs() / 100.0 + y.abs() / 60.0 <= 1.0 + 1e-9));
        for tip in [(0.0, -60.0), (100.0, 0.0), (0.0, 60.0), (-100.0, 0.0)] {
            let gap = points.iter().map(|&(x, y)| (x - tip.0).hypot(y - tip.1)).fold(f64::MAX, f64::min);
            assert!(gap > 1.0, "{tip:?} is rounded off ({gap})");
        }
        // The straight sides start where the curves end.
        assert!(points.contains(&(20.0, -48.0)) && points.contains(&(80.0, -12.0)));
    }
}
