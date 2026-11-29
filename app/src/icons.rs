//! The toolbar icons, rasterised once with tiny-skia from Excalidraw's own SVG path data.
//!
//! The paths come from Excalidraw's `components/icons.tsx` (tabler-icons, MIT; and Excalidraw's own
//! drawings, MIT), so the toolbar looks like excalidraw.com's. A small SVG path parser turns them into
//! tiny-skia paths; no SVG library is involved.

use std::collections::HashMap;

use eframe::egui::{Color32, ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::tool::Tool;

/// An icon: stroked paths in a `view` x `view` box, optionally filled as well.
struct Icon {
    view: f32,
    stroke: f32,
    paths: &'static [&'static str],
}

const SELECTION: Icon = Icon {
    view: 22.0,
    stroke: 1.25,
    paths: &[
        "M6 6l4.153 11.793a0.365 .365 0 0 0 .331 .207a0.366 .366 0 0 0 .332 -.207l2.184 -4.793l4.787 -1.994a0.355 .355 0 0 0 .213 -.323a0.355 .355 0 0 0 -.213 -.323l-11.787 -4.36z",
        "M13.5 13.5l4.5 4.5",
    ],
};
const RECTANGLE: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    // <rect x="4" y="4" width="16" height="16" rx="2">
    paths: &["M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-12a2 2 0 0 1 2 -2z"],
};
const DIAMOND: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    paths: &[
        "M10.5 20.4l-6.9 -6.9c-.781 -.781 -.781 -2.219 0 -3l6.9 -6.9c.781 -.781 2.219 -.781 3 0l6.9 6.9c.781 .781 .781 2.219 0 3l-6.9 6.9c-.781 .781 -2.219 .781 -3 0z",
    ],
};
const ELLIPSE: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    // <circle cx="12" cy="12" r="9">
    paths: &["M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0z"],
};
const ARROW: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M5 12L19 12", "M15 16L19 12", "M15 8L19 12"] };
const LINE: Icon = Icon { view: 20.0, stroke: 1.5, paths: &["M4.167 10h11.666"] };
const FREEDRAW: Icon = Icon {
    view: 20.0,
    stroke: 1.25,
    paths: &[
        "m7.643 15.69 7.774-7.773a2.357 2.357 0 1 0-3.334-3.334L4.31 12.357a3.333 3.333 0 0 0-.977 2.357v1.953h1.953c.884 0 1.732-.352 2.357-.977Z",
        "m11.25 5.417 3.333 3.333",
    ],
};
const TEXT: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    paths: &["M4 20L7 20", "M14 20L21 20", "M6.9 15L13.8 15", "M10.2 6.3L16 20", "M5 20L11 4L13 4L20 20"],
};
const IMAGE: Icon = Icon {
    view: 20.0,
    stroke: 1.25,
    paths: &[
        "M12.5 6.667h.01",
        "M4.91 2.625h10.18a2.284 2.284 0 0 1 2.285 2.284v10.182a2.284 2.284 0 0 1-2.284 2.284H4.909a2.284 2.284 0 0 1-2.284-2.284V4.909a2.284 2.284 0 0 1 2.284-2.284Z",
        "m3.333 12.5 3.334-3.333c.773-.745 1.726-.745 2.5 0l4.166 4.166",
        "m11.667 11.667.833-.834c.774-.744 1.726-.744 2.5 0l1.667 1.667",
    ],
};
const ERASER: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    paths: &[
        "M19 20h-10.5l-4.21 -4.3a1 1 0 0 1 0 -1.41l10 -10a1 1 0 0 1 1.41 0l5 5a1 1 0 0 1 0 1.41l-9.2 9.3",
        "M18 13.3l-6.3 -6.3",
    ],
};
/// `frameToolIcon` (tabler `frame`).
const FRAME: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M4 7l16 0", "M4 17l16 0", "M7 4l0 16", "M17 4l0 16"] };
const HAND: Icon = Icon {
    view: 24.0,
    stroke: 1.25,
    paths: &[
        "M8 13v-7.5a1.5 1.5 0 0 1 3 0v6.5",
        "M11 5.5v-2a1.5 1.5 0 1 1 3 0v8.5",
        "M14 5.5a1.5 1.5 0 0 1 3 0v6.5",
        "M17 7.5a1.5 1.5 0 0 1 3 0v8.5a6 6 0 0 1 -6 6h-2h.208a6 6 0 0 1 -5.012 -2.7a69.74 69.74 0 0 1 -.196 -.3c-.312 -.479 -1.407 -2.388 -3.286 -5.728a1.5 1.5 0 0 1 .536 -2.022a1.867 1.867 0 0 1 2.28 .28l1.47 1.47",
    ],
};
const LOCKED: Icon = Icon {
    view: 20.0,
    stroke: 1.25,
    paths: &[
        "M13.542 8.542H6.458a2.5 2.5 0 0 0-2.5 2.5v3.75a2.5 2.5 0 0 0 2.5 2.5h7.084a2.5 2.5 0 0 0 2.5-2.5v-3.75a2.5 2.5 0 0 0-2.5-2.5Z",
        "M10 13.958a1.042 1.042 0 1 0 0-2.083 1.042 1.042 0 0 0 0 2.083Z",
        "M6.667 8.333V5.417C6.667 3.806 8.159 2.5 10 2.5c1.841 0 3.333 1.306 3.333 2.917v2.916",
    ],
};
const UNLOCKED: Icon = Icon {
    view: 20.0,
    stroke: 1.25,
    paths: &[
        "M13.542 8.542H6.458a2.5 2.5 0 0 0-2.5 2.5v3.75a2.5 2.5 0 0 0 2.5 2.5h7.084a2.5 2.5 0 0 0 2.5-2.5v-3.75a2.5 2.5 0 0 0-2.5-2.5Z",
        "M10 13.958a1.042 1.042 0 1 0 0-2.083 1.042 1.042 0 0 0 0 2.083Z",
        // The shackle, open: Excalidraw masks the arc's right leg; this is the visible part.
        "M6.399 9.561V5.175c0-.93.401-1.823 1.116-2.48a3.981 3.981 0 0 1 2.693-1.028c1.01 0 1.98.37 2.694 1.027.715.658 1.116 1.55 1.116 2.481",
    ],
};

const MENU: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M4 6h16", "M4 12h16", "M4 18h16"] };
const PALETTE: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    paths: &[
        "M12 3a9 9 0 1 0 9 9c0 1.5 -1 2.5 -2.5 2.5h-2.2a1.3 1.3 0 0 0 -1.3 1.3c0 1.2 1 2.2 2.2 2.2h0.3",
        "M7.5 10.5a1 1 0 1 0 0.01 0",
        "M12 7.5a1 1 0 1 0 0.01 0",
        "M16.5 10.5a1 1 0 1 0 0.01 0",
    ],
};
const DUPLICATE: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    paths: &[
        "M8 8h8a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-8a2 2 0 0 1 2 -2z",
        "M16 8v-2a2 2 0 0 0 -2 -2h-8a2 2 0 0 0 -2 2v8a2 2 0 0 0 2 2h2",
    ],
};
const TRASH: Icon = Icon {
    view: 24.0,
    stroke: 1.5,
    paths: &[
        "M4 7h16",
        "M10 11v6",
        "M14 11v6",
        "M5 7l1 12a2 2 0 0 0 2 2h8a2 2 0 0 0 2 -2l1 -12",
        "M9 7v-3a1 1 0 0 1 1 -1h4a1 1 0 0 1 1 1v3",
    ],
};
const UNDO: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M9 14l-4 -4l4 -4", "M5 10h11a4 4 0 1 1 0 8h-1"] };
const REDO: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M15 14l4 -4l-4 -4", "M19 10h-11a4 4 0 0 0 0 8h1"] };
const ZOOM_OUT: Icon = Icon { view: 24.0, stroke: 1.75, paths: &["M5 12h14"] };
const ZOOM_IN: Icon = Icon { view: 24.0, stroke: 1.75, paths: &["M12 5v14", "M5 12h14"] };
/// Tabler `arrow-bar-to-up`, the bring-to-front icon. The others are the same arrow turned around.
const LAYER_FRONT: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M12 21v-10", "M16 15l-4 -4l-4 4", "M4 6h16"] };
const LAYER_FORWARD: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M12 5v14", "M16 9l-4 -4l-4 4"] };
const LAYER_BACKWARD: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M12 19v-14", "M16 15l-4 4l-4 -4"] };
/// Edges: a sharp corner and a rounded one.
const EDGE_SHARP: Icon = Icon { view: 20.0, stroke: 1.5, paths: &["M4 16V4h12"] };
const EDGE_ROUND: Icon = Icon { view: 20.0, stroke: 1.5, paths: &["M4 16V10a6 6 0 0 1 6 -6h6"] };
const LAYER_BACK: Icon = Icon { view: 24.0, stroke: 1.5, paths: &["M12 3v10", "M16 9l-4 4l-4 -4", "M4 18h16"] };
/// The link icon on linked elements (`EXTERNAL_LINK_IMG` in `components/hyperlink/helpers.ts`:
/// feather `external-link`).
const EXTERNAL_LINK: Icon = Icon {
    view: 24.0,
    stroke: 2.0,
    paths: &["M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6", "M15 3h6v6", "M10 14L21 3"],
};
/// The icon on elements linking to an element of the same drawing (`ELEMENT_LINK_IMG`: tabler
/// `arrow-big-right-line`).
const ELEMENT_LINK: Icon = Icon {
    view: 24.0,
    stroke: 2.0,
    paths: &[
        "M12 9v-3.586a1 1 0 0 1 1.707 -.707l6.586 6.586a1 1 0 0 1 0 1.414l-6.586 6.586a1 1 0 0 1 -1.707 -.707v-3.586h-6v-6h6z",
        "M3 9v6",
    ],
};

/// What an icon shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Glyph {
    Tool(Tool),
    Locked,
    Unlocked,
    Menu,
    Palette,
    Duplicate,
    Trash,
    Undo,
    Redo,
    ZoomOut,
    ZoomIn,
    LayerFront,
    LayerForward,
    LayerBackward,
    LayerBack,
    EdgeSharp,
    EdgeRound,
    ExternalLink,
    ElementLink,
}

impl Glyph {
    fn icon(self) -> &'static Icon {
        match self {
            Glyph::Tool(Tool::Hand) => &HAND,
            Glyph::Tool(Tool::Selection) => &SELECTION,
            Glyph::Tool(Tool::Rectangle) => &RECTANGLE,
            Glyph::Tool(Tool::Diamond) => &DIAMOND,
            Glyph::Tool(Tool::Ellipse) => &ELLIPSE,
            Glyph::Tool(Tool::Arrow) => &ARROW,
            Glyph::Tool(Tool::Line) => &LINE,
            Glyph::Tool(Tool::Freedraw) => &FREEDRAW,
            Glyph::Tool(Tool::Text) => &TEXT,
            Glyph::Tool(Tool::Image) => &IMAGE,
            Glyph::Tool(Tool::Eraser) => &ERASER,
            Glyph::Tool(Tool::Frame) => &FRAME,
            Glyph::Locked => &LOCKED,
            Glyph::Unlocked => &UNLOCKED,
            Glyph::Menu => &MENU,
            Glyph::Palette => &PALETTE,
            Glyph::Duplicate => &DUPLICATE,
            Glyph::Trash => &TRASH,
            Glyph::Undo => &UNDO,
            Glyph::Redo => &REDO,
            Glyph::ZoomOut => &ZOOM_OUT,
            Glyph::ZoomIn => &ZOOM_IN,
            Glyph::LayerFront => &LAYER_FRONT,
            Glyph::LayerForward => &LAYER_FORWARD,
            Glyph::LayerBackward => &LAYER_BACKWARD,
            Glyph::LayerBack => &LAYER_BACK,
            Glyph::EdgeSharp => &EDGE_SHARP,
            Glyph::EdgeRound => &EDGE_ROUND,
            Glyph::ExternalLink => &EXTERNAL_LINK,
            Glyph::ElementLink => &ELEMENT_LINK,
        }
    }
}

/// Icon size on screen, in points (`--default-icon-size`: 1rem).
pub const ICON_SIZE: f32 = 16.0;

/// Rasterised icons, remade when the pixel density or the colour changes.
#[derive(Default)]
pub struct Icons {
    textures: HashMap<(Glyph, bool, [u8; 4], u32), TextureHandle>,
}

impl Icons {
    /// The texture for `glyph` in `color`, filled if `fill`, sharp at `ppp` pixels per point.
    pub fn get(&mut self, ctx: &Context, glyph: Glyph, fill: bool, color: Color32) -> &TextureHandle {
        let ppp = ctx.pixels_per_point();
        let key = (glyph, fill, color.to_array(), ppp.to_bits());
        self.textures.entry(key).or_insert_with(|| {
            let px = (ICON_SIZE * ppp).round().max(1.0) as u32;
            // A browser's hinting keeps thin strokes dark at 1x; tiny-skia doesn't, so on a low
            // density screen the strokes are drawn a little heavier to look the same.
            let weight = if ppp < 1.5 { 1.3 } else { 1.0 };
            let image = rasterise(glyph.icon(), px, fill, color, weight);
            ctx.load_texture(format!("icon-{glyph:?}"), image, TextureOptions::LINEAR)
        })
    }
}

/// Where to draw an icon centred on `center`: on whole pixels, so the texture isn't resampled
/// (and blurred) between them.
pub fn icon_rect(ctx: &Context, center: Pos2) -> Rect {
    let ppp = ctx.pixels_per_point();
    let min = center - Vec2::splat(ICON_SIZE / 2.0);
    let min = Pos2::new((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
    Rect::from_min_size(min, Vec2::splat(ICON_SIZE))
}

fn rasterise(icon: &Icon, px: u32, fill: bool, color: Color32, weight: f32) -> ColorImage {
    let mut pixmap = Pixmap::new(px, px).expect("icon size");
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r(), color.g(), color.b(), color.a());
    paint.anti_alias = true;
    let scale = px as f32 / icon.view;
    let transform = Transform::from_scale(scale, scale);
    let stroke = Stroke {
        width: icon.stroke * weight,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    for d in icon.paths {
        let Some(path) = parse_path(d) else { continue };
        if fill {
            pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
        }
        pixmap.stroke_path(&path, &paint, &stroke, transform, None);
    }
    // tiny-skia is premultiplied RGBA, like egui's `from_rgba_premultiplied`.
    ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data())
}

/// Parses SVG path data (all commands, absolute and relative, arcs included).
pub fn parse_path(d: &str) -> Option<tiny_skia::Path> {
    let mut tokens = Tokens { s: d.as_bytes(), i: 0 };
    let mut pb = PathBuilder::new();
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let (mut start_x, mut start_y) = (0.0_f32, 0.0_f32);
    // The previous control point, for the smooth commands.
    let (mut last_cx, mut last_cy) = (0.0_f32, 0.0_f32);
    let mut last = b' ';
    let mut cmd = b' ';
    loop {
        tokens.skip_separators();
        if tokens.done() {
            break;
        }
        if tokens.peek_is_command() {
            cmd = tokens.next_byte();
        } else if cmd == b' ' {
            return None;
        } else if cmd == b'M' {
            cmd = b'L';
        } else if cmd == b'm' {
            cmd = b'l';
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                x = ox + tokens.number()?;
                y = oy + tokens.number()?;
                (start_x, start_y) = (x, y);
                pb.move_to(x, y);
            }
            b'L' => {
                x = ox + tokens.number()?;
                y = oy + tokens.number()?;
                pb.line_to(x, y);
            }
            b'H' => {
                x = ox + tokens.number()?;
                pb.line_to(x, y);
            }
            b'V' => {
                y = oy + tokens.number()?;
                pb.line_to(x, y);
            }
            b'C' => {
                let (x1, y1) = (ox + tokens.number()?, oy + tokens.number()?);
                let (x2, y2) = (ox + tokens.number()?, oy + tokens.number()?);
                let (nx, ny) = (ox + tokens.number()?, oy + tokens.number()?);
                pb.cubic_to(x1, y1, x2, y2, nx, ny);
                (last_cx, last_cy) = (x2, y2);
                (x, y) = (nx, ny);
            }
            b'S' => {
                let (x1, y1) = if matches!(last.to_ascii_uppercase(), b'C' | b'S') {
                    (2.0 * x - last_cx, 2.0 * y - last_cy)
                } else {
                    (x, y)
                };
                let (x2, y2) = (ox + tokens.number()?, oy + tokens.number()?);
                let (nx, ny) = (ox + tokens.number()?, oy + tokens.number()?);
                pb.cubic_to(x1, y1, x2, y2, nx, ny);
                (last_cx, last_cy) = (x2, y2);
                (x, y) = (nx, ny);
            }
            b'Q' => {
                let (x1, y1) = (ox + tokens.number()?, oy + tokens.number()?);
                let (nx, ny) = (ox + tokens.number()?, oy + tokens.number()?);
                pb.quad_to(x1, y1, nx, ny);
                (last_cx, last_cy) = (x1, y1);
                (x, y) = (nx, ny);
            }
            b'T' => {
                let (x1, y1) = if matches!(last.to_ascii_uppercase(), b'Q' | b'T') {
                    (2.0 * x - last_cx, 2.0 * y - last_cy)
                } else {
                    (x, y)
                };
                let (nx, ny) = (ox + tokens.number()?, oy + tokens.number()?);
                pb.quad_to(x1, y1, nx, ny);
                (last_cx, last_cy) = (x1, y1);
                (x, y) = (nx, ny);
            }
            b'A' => {
                let (rx, ry) = (tokens.number()?, tokens.number()?);
                let rotation = tokens.number()?;
                let large = tokens.flag()?;
                let sweep = tokens.flag()?;
                let (nx, ny) = (ox + tokens.number()?, oy + tokens.number()?);
                arc_to(&mut pb, (x, y), (nx, ny), (rx, ry), rotation, large, sweep);
                (x, y) = (nx, ny);
            }
            b'Z' => {
                pb.close();
                (x, y) = (start_x, start_y);
            }
            _ => return None,
        }
        last = cmd;
    }
    pb.finish()
}

struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl Tokens<'_> {
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }

    fn skip_separators(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }

    fn peek_is_command(&self) -> bool {
        self.s.get(self.i).is_some_and(|b| b.is_ascii_alphabetic())
    }

    fn next_byte(&mut self) -> u8 {
        self.i += 1;
        self.s[self.i - 1]
    }

    /// Arc flags are single digits and may be written without separators ("a1 1 0 011 1").
    fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        let b = *self.s.get(self.i)?;
        self.i += 1;
        match b {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let start = self.i;
        let at = |i: usize| self.s.get(i).copied();
        let mut i = start;
        if matches!(at(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let mut seen_dot = false;
        while let Some(b) = at(i) {
            match b {
                b'0'..=b'9' => i += 1,
                b'.' if !seen_dot => {
                    seen_dot = true;
                    i += 1;
                }
                _ => break,
            }
        }
        if matches!(at(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(at(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if at(j).is_some_and(|b| b.is_ascii_digit()) {
                while at(j).is_some_and(|b| b.is_ascii_digit()) {
                    j += 1;
                }
                i = j;
            }
        }
        let text = std::str::from_utf8(&self.s[start..i]).ok()?;
        self.i = i;
        text.parse().ok()
    }
}

/// Appends an SVG elliptical arc as cubic Béziers (SVG 1.1 appendix F.6).
fn arc_to(
    pb: &mut PathBuilder,
    (x1, y1): (f32, f32),
    (x2, y2): (f32, f32),
    (rx, ry): (f32, f32),
    rotation_deg: f32,
    large: bool,
    sweep: bool,
) {
    if (x1, y1) == (x2, y2) {
        return;
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 {
        pb.line_to(x2, y2);
        return;
    }
    let phi = rotation_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let (x1p, y1p) = (cos_phi * dx + sin_phi * dy, -sin_phi * dx + cos_phi * dy);
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let numerator = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let denominator = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = (numerator / denominator).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let (cxp, cyp) = (coef * rx * y1p / ry, -coef * ry * x1p / rx);
    let (cx, cy) = (cos_phi * cxp - sin_phi * cyp + (x1 + x2) / 2.0, sin_phi * cxp + cos_phi * cyp + (y1 + y2) / 2.0);
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut delta = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    }
    let segments = (delta.abs() / (std::f32::consts::FRAC_PI_2 + 1e-4)).ceil().max(1.0) as usize;
    let step = delta / segments as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f32| {
        let (s, c) = t.sin_cos();
        (cx + rx * c * cos_phi - ry * s * sin_phi, cy + rx * c * sin_phi + ry * s * cos_phi)
    };
    let derivative = |t: f32| {
        let (s, c) = t.sin_cos();
        (-rx * s * cos_phi - ry * c * sin_phi, -rx * s * sin_phi + ry * c * cos_phi)
    };
    for i in 0..segments {
        let (t1, t2) = (theta1 + step * i as f32, theta1 + step * (i + 1) as f32);
        let (p1, p2) = (point(t1), point(t2));
        let (d1, d2) = (derivative(t1), derivative(t2));
        pb.cubic_to(p1.0 + k * d1.0, p1.1 + k * d1.1, p2.0 - k * d2.0, p2.1 - k * d2.1, p2.0, p2.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_become_curves_that_end_where_they_should() {
        // The ellipse icon: two half circles of radius 9 around (12, 12).
        let path = parse_path(ELLIPSE.paths[0]).expect("parses");
        let b = path.bounds();
        assert!((b.left() - 3.0).abs() < 0.05 && (b.right() - 21.0).abs() < 0.05, "{b:?}");
        assert!((b.top() - 3.0).abs() < 0.05 && (b.bottom() - 21.0).abs() < 0.05, "{b:?}");
    }

    #[test]
    fn relative_and_absolute_commands_agree() {
        let relative = parse_path("m1 2l3 4h5v6z").unwrap();
        let absolute = parse_path("M1 2L4 6H9V12Z").unwrap();
        assert_eq!(relative.bounds(), absolute.bounds());
    }

    #[test]
    fn every_icon_parses() {
        let mut glyphs: Vec<Glyph> = crate::tool::TOOLS.iter().map(|t| Glyph::Tool(*t)).collect();
        glyphs.extend([
            Glyph::Locked,
            Glyph::Unlocked,
            Glyph::Menu,
            Glyph::Palette,
            Glyph::Duplicate,
            Glyph::Trash,
            Glyph::Undo,
            Glyph::Redo,
            Glyph::ZoomOut,
            Glyph::ZoomIn,
            Glyph::LayerFront,
            Glyph::LayerForward,
            Glyph::LayerBackward,
            Glyph::LayerBack,
            Glyph::EdgeSharp,
            Glyph::EdgeRound,
            Glyph::ExternalLink,
            Glyph::ElementLink,
        ]);
        for glyph in glyphs {
            for d in glyph.icon().paths {
                assert!(parse_path(d).is_some(), "{glyph:?}: {d}");
            }
        }
    }

    #[test]
    fn an_icon_draws_pixels_and_a_filled_one_draws_more() {
        let ink = |fill| {
            let image = rasterise(&RECTANGLE, 32, fill, Color32::BLACK, 1.0);
            image.pixels.iter().filter(|p| p.a() > 0).count()
        };
        let (outline, filled) = (ink(false), ink(true));
        assert!(outline > 50, "{outline}");
        assert!(filled > outline * 2, "{filled} vs {outline}");
    }

    #[test]
    fn numbers_can_be_packed_like_minified_svg() {
        let path = parse_path("M10-5.5.5.25-1e1 2").unwrap();
        let b = path.bounds();
        assert!(b.left() <= -10.0 + 1e-3 && b.top() <= -5.5 + 1e-3);
        assert!(parse_path("M1 2 Q").is_none());
    }
}
