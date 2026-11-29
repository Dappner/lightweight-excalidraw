//! Text as glyph outlines: fonts, shaping and Excalidraw's text placement.
//!
//! Placement follows `staticSvgScene.ts` / `renderElement.ts`: lines are split on `\n` (no
//! re-wrapping), line `i` sits on the baseline `i * lineHeightPx + verticalOffset` where the
//! vertical offset comes from `FONT_METADATA`, and alignment moves the pen to the left,
//! the centre or the right of the element's box.

use std::sync::OnceLock;

use rustybuzz::{Face, UnicodeBuffer, ttf_parser};
use tiny_skia::{FillRule, PathBuilder};

use crate::{color::Rgba, display::StyledPath, model::Element};

// Excalidraw `FONT_FAMILY` ids.
pub const VIRGIL: i64 = 1;
pub const HELVETICA: i64 = 2;
pub const CASCADIA: i64 = 3;
pub const EXCALIFONT: i64 = 5;
pub const NUNITO: i64 = 6;
pub const LILITA_ONE: i64 = 7;
pub const COMIC_SHANNS: i64 = 8;
pub const LIBERATION_SANS: i64 = 9;

/// Not an Excalidraw `fontFamily`: excalidraw.com's UI font (`--ui-font`), Assistant, which its
/// frame name labels and the frame rename field use. Exports draw frame names in Helvetica.
pub const ASSISTANT: i64 = 1003;

static EXCALIFONT_TTF: &[u8] = include_bytes!("../../../assets/fonts/Excalifont-Regular.ttf");
static VIRGIL_TTF: &[u8] = include_bytes!("../../../assets/fonts/Virgil-Regular.ttf");
static NUNITO_TTF: &[u8] = include_bytes!("../../../assets/fonts/Nunito-Regular.ttf");
static LILITA_TTF: &[u8] = include_bytes!("../../../assets/fonts/LilitaOne-Regular.ttf");
static COMIC_TTF: &[u8] = include_bytes!("../../../assets/fonts/ComicShanns-Regular.ttf");
static CASCADIA_TTF: &[u8] = include_bytes!("../../../assets/fonts/CascadiaCode-Regular.ttf");
static LIBERATION_TTF: &[u8] = include_bytes!("../../../assets/fonts/LiberationSans-Regular.ttf");
static SYMBOLS_TTF: &[u8] = include_bytes!("../../../assets/fonts/NotoSansSymbols2-Subset.ttf");
static MATH_TTF: &[u8] = include_bytes!("../../../assets/fonts/NotoSansMath-Subset.ttf");
static ASSISTANT_TTF: &[u8] = include_bytes!("../../../assets/fonts/Assistant-Regular.ttf");

/// Internal ids of the symbol fallback fonts (not Excalidraw font families).
const SYMBOLS: i64 = 1001;
const MATH: i64 = 1002;

/// `FONT_METADATA[family].metrics`.
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub units_per_em: f64,
    pub ascender: f64,
    pub descender: f64,
    pub line_height: f64,
}

pub fn metrics(family: i64) -> Metrics {
    let (units_per_em, ascender, descender, line_height) = match family {
        NUNITO => (1000.0, 1011.0, -353.0, 1.25),
        LILITA_ONE => (1000.0, 923.0, -220.0, 1.15),
        COMIC_SHANNS => (1000.0, 750.0, -250.0, 1.25),
        VIRGIL => (1000.0, 886.0, -374.0, 1.25),
        HELVETICA => (2048.0, 1577.0, -471.0, 1.15),
        CASCADIA => (2048.0, 1900.0, -480.0, 1.2),
        LIBERATION_SANS => (2048.0, 1854.0, -434.0, 1.15),
        // Excalifont, and the fallback for unknown ids.
        _ => (1000.0, 886.0, -374.0, 1.25),
    };
    Metrics { units_per_em, ascender, descender, line_height }
}

/// `getVerticalOffset`: baseline offset of the first line inside its line box.
pub fn vertical_offset(family: i64, font_size: f64, line_height_px: f64) -> f64 {
    let m = metrics(family);
    let font_size_em = font_size / m.units_per_em;
    let line_gap = (line_height_px - font_size_em * m.ascender + font_size_em * m.descender) / 2.0;
    font_size_em * m.ascender + line_gap
}

/// The TTF bytes the renderer draws `family` with (an Excalidraw `fontFamily` id), so a GUI can
/// register the same font for its text editor. Unknown ids give Excalifont, Helvetica gives
/// Liberation Sans, like the renderer; [`ASSISTANT`] gives Assistant.
pub fn font_bytes(family: i64) -> &'static [u8] {
    match family {
        ASSISTANT => ASSISTANT_TTF,
        VIRGIL => VIRGIL_TTF,
        NUNITO => NUNITO_TTF,
        LILITA_ONE => LILITA_TTF,
        COMIC_SHANNS => COMIC_TTF,
        CASCADIA => CASCADIA_TTF,
        HELVETICA | LIBERATION_SANS => LIBERATION_TTF,
        _ => EXCALIFONT_TTF,
    }
}

struct Fonts {
    faces: Vec<(i64, Face<'static>)>,
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let load = |id: i64, data: &'static [u8]| (id, Face::from_slice(data, 0).expect("bundled font parses"));
        Fonts {
            faces: vec![
                load(EXCALIFONT, EXCALIFONT_TTF),
                load(VIRGIL, VIRGIL_TTF),
                load(NUNITO, NUNITO_TTF),
                load(LILITA_ONE, LILITA_TTF),
                load(COMIC_SHANNS, COMIC_TTF),
                load(CASCADIA, CASCADIA_TTF),
                load(LIBERATION_SANS, LIBERATION_TTF),
                load(SYMBOLS, SYMBOLS_TTF),
                load(MATH, MATH_TTF),
                load(ASSISTANT, ASSISTANT_TTF),
            ],
        }
    })
}

fn face(id: i64) -> &'static Face<'static> {
    let f = fonts();
    // Helvetica is a system font in browsers; Liberation Sans is its metric-compatible stand-in.
    let id = if id == HELVETICA { LIBERATION_SANS } else { id };
    f.faces
        .iter()
        .find(|(i, _)| *i == id)
        .or_else(|| f.faces.iter().find(|(i, _)| *i == EXCALIFONT))
        .map(|(_, f)| f)
        .unwrap()
}

/// The faces tried in order for each character: the element's font, a generic sans-serif, then
/// monochrome symbol fonts (the browser would pick a system font for those).
fn font_stack(family: i64) -> [&'static Face<'static>; 4] {
    [face(family), face(LIBERATION_SANS), face(SYMBOLS), face(MATH)]
}

fn has_glyph(face: &Face<'_>, c: char) -> bool {
    face.glyph_index(c).is_some()
}

struct Outline<'a>(&'a mut PathBuilder, f32, f32, f32);

impl ttf_parser::OutlineBuilder for Outline<'_> {
    // self.1 = scale, self.2 = pen x (px), self.3 = baseline y (px)
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(self.2 + x * self.1, self.3 - y * self.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(self.2 + x * self.1, self.3 - y * self.1);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(self.2 + x1 * self.1, self.3 - y1 * self.1, self.2 + x * self.1, self.3 - y * self.1);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(
            self.2 + x1 * self.1,
            self.3 - y1 * self.1,
            self.2 + x2 * self.1,
            self.3 - y2 * self.1,
            self.2 + x * self.1,
            self.3 - y * self.1,
        );
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// A shaped run of one line: glyphs with the pen positions relative to the line start.
struct ShapedGlyph {
    face: &'static Face<'static>,
    glyph: u16,
    x: f32,
    y: f32,
}

struct ShapedLine {
    glyphs: Vec<ShapedGlyph>,
    advance: f32,
}

fn is_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32,
            0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
    })
}

fn shape_line(line: &str, family: i64, font_size: f32) -> ShapedLine {
    let stack = font_stack(family);
    // Split into runs that use the same face.
    let mut runs: Vec<(usize, String)> = Vec::new();
    for c in line.chars() {
        let idx = stack.iter().position(|f| has_glyph(f, c)).unwrap_or(usize::MAX);
        if idx == usize::MAX {
            // No font has it (emoji, CJK). Leave a gap about as wide as a digit.
            runs.push((usize::MAX, c.to_string()));
            continue;
        }
        match runs.last_mut() {
            Some((i, s)) if *i == idx => s.push(c),
            _ => runs.push((idx, c.to_string())),
        }
    }

    let mut glyphs = Vec::new();
    let mut pen = 0.0f32;
    for (idx, text) in runs {
        if idx == usize::MAX {
            pen += font_size * 0.6;
            continue;
        }
        let face = stack[idx];
        let scale = font_size / face.units_per_em() as f32;
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(&text);
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(face, &[], buffer);
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            glyphs.push(ShapedGlyph {
                face,
                glyph: info.glyph_id as u16,
                x: pen + pos.x_offset as f32 * scale,
                y: pos.y_offset as f32 * scale,
            });
            pen += pos.x_advance as f32 * scale;
        }
    }
    ShapedLine { glyphs, advance: pen }
}

/// Advance width of `text` in pixels (the widest line), for measuring and tests.
pub fn text_width(text: &str, family: i64, font_size: f64) -> f64 {
    text.replace("\r\n", "\n")
        .split('\n')
        .map(|l| f64::from(shape_line(l, family, font_size as f32).advance))
        .fold(0.0, f64::max)
}

/// Outlines of a text element in element-local coordinates, as one filled path.
pub fn text_paths(el: &Element) -> Vec<StyledPath> {
    let color = Rgba::parse(&el.stroke_color).unwrap_or(Rgba::BLACK);
    let text = el.text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
    let line_height = el.line_height.unwrap_or_else(|| metrics(el.font_family).line_height);
    let line_height_px = el.font_size * line_height;
    let v_offset = vertical_offset(el.font_family, el.font_size, line_height_px);
    let rtl = is_rtl(&text);

    let mut pb = PathBuilder::new();
    for (i, line) in text.split('\n').enumerate() {
        let shaped = shape_line(line, el.font_family, el.font_size as f32);
        let anchor_x = match el.text_align.as_str() {
            "center" => el.width / 2.0 - f64::from(shaped.advance) / 2.0,
            "right" => el.width - f64::from(shaped.advance),
            _ if rtl => -f64::from(shaped.advance),
            _ => 0.0,
        } as f32;
        let baseline = (i as f64 * line_height_px + v_offset) as f32;
        for g in &shaped.glyphs {
            let scale = el.font_size as f32 / g.face.units_per_em() as f32;
            let mut out = Outline(&mut pb, scale, anchor_x + g.x, baseline - g.y);
            g.face.outline_glyph(ttf_parser::GlyphId(g.glyph), &mut out);
        }
    }
    match pb.finish() {
        Some(path) => vec![StyledPath { path, fill: Some((color, FillRule::Winding)), stroke: None }],
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_offset_matches_excalidraw() {
        // Excalifont, 28px, lineHeight 1.25 => lineHeightPx 35.
        // fontSizeEm = 0.028; lineGap = (35 - 0.028*886 + 0.028*-374)/2; offset = 0.028*886 + lineGap
        let v = vertical_offset(EXCALIFONT, 28.0, 35.0);
        let em = 28.0 / 1000.0;
        let gap = (35.0 - em * 886.0 + em * -374.0) / 2.0;
        assert!((v - (em * 886.0 + gap)).abs() < 1e-9);
        assert!((v - 24.668).abs() < 0.001, "{v}");
    }

    /// The frame name font is Assistant Regular (`--ui-font`, no `font-weight` on the label or
    /// the rename field), and it measures differently from Helvetica's stand-in.
    #[test]
    fn the_ui_font_is_assistant_regular() {
        let face = ttf_parser::Face::parse(font_bytes(ASSISTANT), 0).unwrap();
        let family = face
            .names()
            .into_iter()
            .find(|n| n.name_id == ttf_parser::name_id::FAMILY && n.is_unicode())
            .and_then(|n| n.to_string());
        assert_eq!(family.as_deref(), Some("Assistant"));
        assert_eq!(face.weight(), ttf_parser::Weight::Normal);
        assert!(!face.is_italic());
        let (assistant, helvetica) = (text_width("Frame", ASSISTANT, 14.0), text_width("Frame", HELVETICA, 14.0));
        assert!(assistant > 0.0 && (assistant - helvetica).abs() > 0.5, "{assistant} vs {helvetica}");
    }
}
