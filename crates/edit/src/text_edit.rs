//! Text creation and editing, including text bound inside shapes and arrows.
//!
//! Ported from `textElement.ts` (`redrawTextBoundingBox`, `handleBindTextResize`,
//! `getBoundTextMaxWidth`, `getBoundTextElementPosition`, `computeContainerDimensionForBoundText`),
//! `textMeasurements.ts` (`measureText`), `textWrapping.ts` (`wrapText`) and the commit logic of
//! `textWysiwyg.tsx`. Text is measured with the renderer's font metrics, so layout matches what
//! the renderer draws.
//!
//! The app shows a text editor overlay at [`TextEditorLayout`], forwards each change to
//! [`Document::update_text_edit`] (which re-wraps and grows the container) and ends the session
//! with [`Document::finish_text_edit`]. While a session is open the edited element is hidden
//! from the scene (the overlay draws it).

use crate::{
    BoundElement, Document, Element, Point,
    elements::{NewText, new_text},
    hit::is_text_container,
};
use std::sync::Arc;

use excalidraw_render::text::{metrics, text_width};

/// `BOUND_TEXT_PADDING`.
const BOUND_TEXT_PADDING: f64 = 5.0;
/// `ARROW_LABEL_WIDTH_FRACTION` and `ARROW_LABEL_FONT_SIZE_TO_MIN_WIDTH_RATIO`.
const ARROW_LABEL_WIDTH_FRACTION: f64 = 0.7;
const ARROW_LABEL_FONT_SIZE_TO_MIN_WIDTH_RATIO: f64 = 11.0;
/// `DEFAULT_FONT_SIZE`. New text uses the document's creation style; this is the fallback
/// width estimate when a container has no text yet.
const DEFAULT_FONT_SIZE: f64 = 20.0;

/// Where a text session happens.
#[derive(Debug, Clone, PartialEq)]
pub enum TextTarget {
    /// New standalone text with its top-left at this scene position (text tool click,
    /// double-click on empty canvas).
    New { at: Point },
    /// Text inside a shape or arrow: edits its bound text, or creates it (double-click, Enter).
    InContainer(String),
    /// An existing standalone text element (double-click on text).
    Existing(String),
}

/// An open text session.
#[derive(Debug, Clone)]
pub struct TextEdit {
    pub(crate) id: String,
    pub(crate) container: Option<String>,
    pub(crate) is_new: bool,
    /// Height the container had when the session started (it shrinks back towards it).
    pub(crate) container_height: f64,
}

impl TextEdit {
    /// The text element being edited.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn container(&self) -> Option<&str> {
        self.container.as_deref()
    }
}

/// Where and how the app draws its text editor overlay (all scene units; the app scales by zoom).
#[derive(Debug, Clone, PartialEq)]
pub struct TextEditorLayout {
    /// Top-left of the text box before rotation, and its size.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    /// Width the text wraps at inside a container; `None` for auto-sizing standalone text.
    pub max_width: Option<f64>,
    pub font_family: i64,
    pub font_size: f64,
    pub line_height: f64,
    pub text_align: String,
    pub vertical_align: String,
    pub color: String,
    /// 0 to 100.
    pub opacity: f64,
}

/// `normalizeText`: unify line endings, tabs become eight spaces.
pub(crate) fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "        ")
}

/// Size of `text` in the given font, `(width, height)` like Excalidraw's `measureText`: the
/// widest line (an empty line counts as one space), and `lines * font_size * line_height`.
/// `line_height` is the unitless multiplier (`getLineHeight`; 1.25 for Excalifont).
pub fn measure_text(text: &str, font_family: i64, font_size: f64, line_height: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let width = lines
        .iter()
        .map(|l| text_width(if l.is_empty() { " " } else { l }, font_family, font_size))
        .fold(0.0, f64::max);
    (width, font_size * line_height * lines.len() as f64)
}

/// Tokens a line may be broken between (`parseTokens`, simplified: whitespace, after hyphens,
/// around CJK characters).
fn tokens(line: &str) -> Vec<String> {
    let is_cjk = |c: char| matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF | 0xAC00..=0xD7AF | 0xFF00..=0xFFEF);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for c in line.chars() {
        if c.is_whitespace() || is_cjk(c) {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            out.push(c.to_string());
        } else {
            cur.push(c);
            if c == '-' {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Excalidraw's `wrapText`: break `text` into lines no wider than `max_width`, at word
/// boundaries, breaking long words by character.
pub fn wrap_text(text: &str, font_family: i64, font_size: f64, max_width: f64) -> String {
    wrap_text_with(text, max_width, &|s: &str| text_width(s, font_family, font_size))
}

/// [`wrap_text`] with an arbitrary width model (tests compare it with Excalidraw's own `wrapText`).
pub(crate) fn wrap_text_with(text: &str, max_width: f64, width: &dyn Fn(&str) -> f64) -> String {
    if !max_width.is_finite() || max_width < 0.0 {
        return text.to_string();
    }
    let mut lines: Vec<String> = Vec::new();
    for original in text.split('\n') {
        if width(original) <= max_width {
            lines.push(original.to_string());
            continue;
        }
        lines.extend(wrap_line(original, max_width, width));
    }
    lines.join("\n")
}

fn wrap_line(line: &str, max_width: f64, width: &dyn Fn(&str) -> f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let toks = tokens(line);
    let mut i = 0;
    let mut current = String::new();
    let mut current_width = 0.0;
    while i < toks.len() {
        let token = &toks[i];
        let test = format!("{current}{token}");
        let single = token.chars().count() == 1;
        let test_width = if single { current_width + width(token) } else { width(&test) };
        if token.chars().all(char::is_whitespace) || test_width <= max_width {
            current = test;
            current_width = test_width;
            i += 1;
            continue;
        }
        if current.is_empty() {
            // The word alone is wider than the line: break it by character.
            let mut pieces = wrap_word(token, max_width, width);
            let trailing = pieces.pop().unwrap_or_default();
            lines.extend(pieces);
            current_width = width(&trailing);
            current = trailing;
            i += 1;
        } else {
            lines.push(current.trim_end().to_string());
            current.clear();
            current_width = 0.0;
        }
    }
    if !current.is_empty() {
        lines.push(trim_line(&current, max_width, width));
    }
    lines
}

fn wrap_word(word: &str, max_width: f64, width: &dyn Fn(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0.0;
    for c in word.chars() {
        let cw = width(&c.to_string());
        if current_width + cw <= max_width {
            current.push(c);
            current_width += cw;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        current = c.to_string();
        current_width = cw;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// `trimLine`: drop only the trailing whitespace that does not fit.
fn trim_line(line: &str, max_width: f64, width: &dyn Fn(&str) -> f64) -> String {
    if width(line) <= max_width {
        return line.to_string();
    }
    let trimmed = line.trim_end();
    let spaces = &line[trimmed.len()..];
    let mut out = trimmed.to_string();
    let mut w = width(&out);
    for c in spaces.chars() {
        let cw = width(&c.to_string());
        if w + cw > max_width {
            break;
        }
        out.push(c);
        w += cw;
    }
    out
}

/// `computeContainerDimensionForBoundText`.
pub(crate) fn container_dimension_for_text(dimension: f64, container_kind: &str) -> f64 {
    let dimension = dimension.ceil();
    let padding = BOUND_TEXT_PADDING * 2.0;
    match container_kind {
        "ellipse" => (((dimension + padding) / 2.0_f64.sqrt()) * 2.0).round(),
        "arrow" => dimension + padding * 8.0,
        "diamond" => 2.0 * (dimension + padding),
        _ => dimension + padding,
    }
}

/// `getBoundTextMaxWidth`.
pub(crate) fn bound_text_max_width(container: &Element, text: Option<&Element>) -> f64 {
    let width = container.width;
    match container.kind.as_str() {
        "arrow" => {
            let min = text.map_or(DEFAULT_FONT_SIZE, |t| t.font_size) * ARROW_LABEL_FONT_SIZE_TO_MIN_WIDTH_RATIO;
            (ARROW_LABEL_WIDTH_FRACTION * width).max(min)
        }
        "ellipse" => (width / 2.0 * 2.0_f64.sqrt()).round() - BOUND_TEXT_PADDING * 2.0,
        "diamond" => (width / 2.0).round() - BOUND_TEXT_PADDING * 2.0,
        _ => width - BOUND_TEXT_PADDING * 2.0,
    }
}

/// `getBoundTextMaxHeight`.
pub(crate) fn bound_text_max_height(container: &Element, text: &Element) -> f64 {
    let height = container.height;
    match container.kind.as_str() {
        "arrow" => {
            if height - BOUND_TEXT_PADDING * 8.0 * 2.0 <= 0.0 {
                text.height
            } else {
                height
            }
        }
        "ellipse" => (height / 2.0 * 2.0_f64.sqrt()).round() - BOUND_TEXT_PADDING * 2.0,
        "diamond" => (height / 2.0).round() - BOUND_TEXT_PADDING * 2.0,
        _ => height - BOUND_TEXT_PADDING * 2.0,
    }
}

/// `getContainerCoords`: top-left of the text area inside a container.
fn container_coords(container: &Element) -> (f64, f64) {
    let (mut ox, mut oy) = (BOUND_TEXT_PADDING, BOUND_TEXT_PADDING);
    if container.kind == "ellipse" {
        ox += container.width / 2.0 * (1.0 - 2.0_f64.sqrt() / 2.0);
        oy += container.height / 2.0 * (1.0 - 2.0_f64.sqrt() / 2.0);
    }
    if container.kind == "diamond" {
        ox += container.width / 4.0;
        oy += container.height / 4.0;
    }
    (container.x + ox, container.y + oy)
}

/// `computeBoundTextPosition` for shapes (arrow labels are positioned by the arrow).
fn bound_text_position(container: &Element, text: &Element) -> (f64, f64) {
    let (cx, cy) = container_coords(container);
    let max_h = bound_text_max_height(container, text);
    let max_w = bound_text_max_width(container, Some(text));
    let y = match text.vertical_align.as_str() {
        "top" => cy,
        "bottom" => cy + (max_h - text.height),
        _ => cy + (max_h / 2.0 - text.height / 2.0),
    };
    let x = match text.text_align.as_str() {
        "left" => cx,
        "right" => cx + (max_w - text.width),
        _ => cx + (max_w / 2.0 - text.width / 2.0),
    };
    (x, y)
}

/// The line height multiplier of a text element.
fn line_height_of(el: &Element) -> f64 {
    el.line_height.unwrap_or_else(|| metrics(el.font_family).line_height)
}

/// `getAdjustedDimensions`: size and position of a text element after its text changed to
/// `next_text` (already wrapped), keeping the anchored side of the box fixed.
fn adjusted_dimensions(el: &Element, next_text: &str) -> (f64, f64, f64, f64) {
    let lh = line_height_of(el);
    let (mut next_w, next_h) = measure_text(next_text, el.font_family, el.font_size, lh);
    if !el.auto_resize {
        next_w = el.width;
    }
    let (x, y);
    if el.text_align == "center" && el.vertical_align == "middle" && el.container_id.is_none() && el.auto_resize {
        let (pw, ph) = measure_text(&el.text, el.font_family, el.font_size, lh);
        let (dw, dh) = (next_w - pw, next_h - ph);
        let ox = match el.text_align.as_str() {
            "center" => dw / 2.0,
            "right" => dw,
            _ => 0.0,
        };
        let oy = if el.vertical_align == "middle" { dh / 2.0 } else { 0.0 };
        x = el.x - ox;
        y = el.y - oy;
    } else {
        // Coordinates of the box before and after, then `adjustXYWithRotation` for the sides that
        // stay anchored (south, and east/west depending on the alignment).
        let (x1, y1, x2, y2) = (el.x, el.y, el.x + el.width, el.y + el.height);
        let (nx1, ny1, nx2, ny2) = (el.x, el.y, el.x + next_w, el.y + next_h);
        let (dx1, dy1, dx2, dy2) = ((x1 - nx1) / 2.0, (y1 - ny1) / 2.0, (x2 - nx2) / 2.0, (y2 - ny2) / 2.0);
        let (e, w) = (
            el.text_align == "center" || el.text_align == "left",
            el.text_align == "center" || el.text_align == "right",
        );
        let (cos, sin) = (el.angle.cos(), el.angle.sin());
        let (mut ax, mut ay) = (el.x, el.y);
        if e && w {
            ax += dx1 + dx2;
        } else if e {
            ax += dx1 * (1.0 + cos);
            ay += dx1 * sin;
            ax += dx2 * (1.0 - cos);
            ay += dx2 * -sin;
        } else if w {
            ax += dx1 * (1.0 - cos);
            ay += dx1 * -sin;
            ax += dx2 * (1.0 + cos);
            ay += dx2 * sin;
        }
        // south only
        ax += dy1 * -sin;
        ay += dy1 * (1.0 + cos);
        ax += dy2 * sin;
        ay += dy2 * (1.0 - cos);
        x = ax;
        y = ay;
    }
    (if x.is_finite() { x } else { el.x }, if y.is_finite() { y } else { el.y }, next_w, next_h)
}

impl Document {
    fn container_of(&self, text: &Element) -> Option<Element> {
        text.container_id.as_deref().and_then(|c| self.element(c)).cloned()
    }

    /// Hide an element from the renderer (a text element while its editor is open).
    fn set_hidden(&mut self, id: &str, hidden: bool) {
        let scene = std::sync::Arc::make_mut(&mut self.scene);
        scene.invalidate();
        if hidden {
            Arc::make_mut(&mut scene.hidden).insert(id.to_string());
        } else {
            Arc::make_mut(&mut scene.hidden).remove(id);
        }
        self.display_epoch += 1;
    }

    /// `redrawTextBoundingBox` (the parts the editor needs): re-wrap the bound text of a container
    /// from its original text, grow the container if the text does not fit, and recentre the text.
    pub(crate) fn redraw_bound_text(&mut self, container_id: &str) {
        let Some(container) = self.element(container_id).cloned() else { return };
        let Some(text) = self.bound_text(container_id).cloned() else { return };
        let original = text.original_text.clone().unwrap_or_else(|| text.text.clone());
        let max_w = bound_text_max_width(&container, Some(&text));
        let wrapped = wrap_text(&original, text.font_family, text.font_size, max_w);
        let (w, h) = measure_text(&wrapped, text.font_family, text.font_size, line_height_of(&text));
        self.fit_container_to_text(container_id, &text.id, &wrapped, w, h);
    }

    /// Place a text of size `(w, h)` in its container, growing the container as `handleBindTextResize`
    /// does, and write the text element.
    fn fit_container_to_text(&mut self, container_id: &str, text_id: &str, wrapped: &str, w: f64, h: f64) {
        let Some(mut container) = self.element(container_id).cloned() else { return };
        let Some(text) = self.element(text_id).cloned() else { return };
        let mut probe = text.clone();
        probe.width = w;
        probe.height = h;
        if container.kind != "arrow" && h > bound_text_max_height(&container, &probe) {
            let next = container_dimension_for_text(h, &container.kind);
            self.update(container_id, |e| e.height = next);
            container.height = next;
        }
        if w > bound_text_max_width(&container, Some(&probe)) {
            let next = container_dimension_for_text(w, &container.kind);
            self.update(container_id, |e| e.width = next);
            container.width = next;
        }
        let (x, y) = if container.kind == "arrow" {
            self.arrow_label_position(&container, &probe)
        } else {
            bound_text_position(&container, &probe)
        };
        let angle = if container.kind == "arrow" { text.angle } else { container.angle };
        let wrapped = wrapped.to_string();
        self.update(text_id, |e| {
            e.text = wrapped;
            e.width = w;
            e.height = h;
            e.x = x;
            e.y = y;
            e.angle = angle;
        });
    }

    /// After an arrow changed shape, keep its label centred on it.
    pub(crate) fn redraw_arrow_label(&mut self, arrow_id: &str) {
        if self.bound_text(arrow_id).is_some() {
            self.redraw_bound_text(arrow_id);
        }
    }

    /// `handleBindTextResize`: after a container was resized, re-wrap its text to the new width
    /// and make the container tall enough. `from_top` shifts `y` when the container grows upward
    /// (resizing from the north side).
    pub(crate) fn handle_bind_text_resize(
        &mut self,
        container_id: &str,
        handle: Option<crate::HandleKind>,
        keep_aspect: bool,
    ) {
        use crate::HandleKind::*;
        let Some(container) = self.element(container_id).cloned() else { return };
        let Some(text) = self.bound_text(container_id).cloned() else { return };
        if text.text.is_empty() {
            return;
        }
        let max_w = bound_text_max_width(&container, Some(&text));
        let max_h = bound_text_max_height(&container, &text);
        let (mut wrapped, mut h, mut w) = (text.text.clone(), text.height, text.width);
        if keep_aspect || !matches!(handle, Some(N | S)) {
            let original = text.original_text.clone().unwrap_or_else(|| text.text.clone());
            wrapped = wrap_text(&original, text.font_family, text.font_size, max_w);
            (w, h) = measure_text(&wrapped, text.font_family, text.font_size, line_height_of(&text));
        }
        if h > max_h {
            let next = container_dimension_for_text(h, &container.kind);
            let diff = next - container.height;
            let from_top = container.kind != "arrow" && matches!(handle, Some(NE | NW | N));
            self.update(container_id, |e| {
                e.height = next;
                if from_top {
                    e.y -= diff;
                }
            });
        }
        let container = self.element(container_id).cloned().unwrap_or(container);
        let mut probe = text.clone();
        probe.width = w;
        probe.height = h;
        let pos = if container.kind == "arrow" { None } else { Some(bound_text_position(&container, &probe)) };
        self.update(&text.id, |e| {
            e.text = wrapped;
            e.width = w;
            e.height = h;
            if let Some((x, y)) = pos {
                e.x = x;
                e.y = y;
            }
        });
    }

    /// Open a text session. `None` if the target does not exist or cannot hold text.
    pub fn begin_text_edit(&mut self, target: TextTarget) -> Option<TextEdit> {
        match target {
            TextTarget::Existing(id) => {
                let el = self.element(&id).filter(|e| e.kind == "text" && !e.is_deleted)?;
                let container = el.container_id.clone();
                let original_height = container.as_deref().and_then(|c| self.element(c)).map_or(0.0, |c| c.height);
                self.set_hidden(&id, true);
                Some(TextEdit { id, container, is_new: false, container_height: original_height })
            }
            TextTarget::InContainer(container_id) => {
                let container = self.element(&container_id).filter(|c| !c.is_deleted && is_text_container(c))?.clone();
                if let Some(text) = self.bound_text(&container_id) {
                    let id = text.id.clone();
                    self.set_hidden(&id, true);
                    return Some(TextEdit {
                        id,
                        container: Some(container_id),
                        is_new: false,
                        container_height: container.height,
                    });
                }
                let (family, size) = (self.creation.font_family, self.creation.font_size);
                let lh = metrics(family).line_height;
                let mut container = container;
                if container.kind != "arrow" {
                    // Make sure the container can hold at least one character.
                    let min_w = approx_min_line_width(family, size);
                    let min_h = size * lh + BOUND_TEXT_PADDING * 2.0;
                    let (nw, nh) = (container.width.max(min_w), container.height.max(min_h));
                    self.update(&container_id, |e| {
                        e.width = nw;
                        e.height = nh;
                    });
                    container.width = nw;
                    container.height = nh;
                }
                let (cx, cy) = if container.kind == "arrow" {
                    // The middle of the arrow: where a label of size zero would sit.
                    let nothing = Element { width: 0.0, height: 0.0, ..container.clone() };
                    self.arrow_label_position(&container, &nothing)
                } else {
                    (container.x + container.width / 2.0, container.y + container.height / 2.0)
                };
                let (w, h) = measure_text("", family, size, lh);
                let id = self.new_id();
                let mut raw = new_text(NewText {
                    id: id.clone(),
                    x: cx - w / 2.0,
                    y: cy - h / 2.0,
                    width: w,
                    height: h,
                    text: String::new(),
                    font_size: size,
                    font_family: family,
                    text_align: "center",
                    vertical_align: "middle",
                    container_id: Some(container_id.clone()),
                    line_height: lh,
                    angle: if container.kind == "arrow" { 0.0 } else { container.angle },
                    group_ids: container.group_ids.clone(),
                });
                let container_index = *self.index.get(&container_id)?;
                crate::style::stamp_new_element(&mut raw, &self.creation.clone(), "text");
                self.insert_at(container_index + 1, raw).ok()?;
                let entry = BoundElement { id: id.clone(), kind: "text".into() };
                self.update(&container_id, |e| e.bound_elements.get_or_insert_with(Vec::new).push(entry));
                self.set_hidden(&id, true);
                Some(TextEdit { id, container: Some(container_id), is_new: true, container_height: container.height })
            }
            TextTarget::New { at } => {
                let (family, size) = (self.creation.font_family, self.creation.font_size);
                let lh = metrics(family).line_height;
                let (w, h) = measure_text("", family, size, lh);
                let id = self.new_id();
                let mut raw = new_text(NewText {
                    id: id.clone(),
                    x: at.x,
                    y: at.y,
                    width: w,
                    height: h,
                    text: String::new(),
                    font_size: size,
                    font_family: family,
                    text_align: "left",
                    vertical_align: "top",
                    container_id: None,
                    line_height: lh,
                    angle: 0.0,
                    group_ids: Vec::new(),
                });
                crate::style::stamp_new_element(&mut raw, &self.creation.clone(), "text");
                self.insert(raw).ok()?;
                self.set_hidden(&id, true);
                self.selection.clear();
                Some(TextEdit { id, container: None, is_new: true, container_height: 0.0 })
            }
        }
    }

    /// The current text of the session as the user should see it in the editor (the unwrapped
    /// `originalText`).
    pub fn text_edit_content(&self, edit: &TextEdit) -> String {
        self.element(&edit.id).map(|e| e.original_text.clone().unwrap_or_else(|| e.text.clone())).unwrap_or_default()
    }

    /// Apply the editor's content: store it as `originalText`, wrap it to the container, size the
    /// element (standalone text auto-sizes width and height) and grow / recentre the container.
    pub fn update_text_edit(&mut self, edit: &TextEdit, text: &str) {
        let Some(el) = self.element(&edit.id).cloned() else { return };
        let original = normalize_text(text);
        let container = self.container_of(&el);
        // `refreshTextDimensions`
        let wrapped = match &container {
            Some(c) => wrap_text(&original, el.font_family, el.font_size, bound_text_max_width(c, Some(&el))),
            None if !el.auto_resize => wrap_text(&original, el.font_family, el.font_size, el.width),
            None => original.clone(),
        };
        match container {
            Some(c) => {
                let (w, h) = measure_text(&wrapped, el.font_family, el.font_size, line_height_of(&el));
                self.update(&edit.id, |e| e.original_text = Some(original));
                // Auto-shrink the container back towards its original height when text is removed.
                if c.kind != "arrow" {
                    let mut probe = el.clone();
                    probe.height = h;
                    let max_h = bound_text_max_height(&c, &probe);
                    if c.height > edit.container_height && h < max_h {
                        let target = container_dimension_for_text(h, &c.kind).max(edit.container_height);
                        self.update(&c.id, |e| e.height = target);
                    }
                }
                self.fit_container_to_text(&c.id, &edit.id, &wrapped, w, h);
                self.update_bound_elements(&c.id, None, &[]);
            }
            None => {
                let (x, y, w, h) = adjusted_dimensions(&el, &wrapped);
                self.update(&edit.id, |e| {
                    e.original_text = Some(original);
                    e.text = wrapped;
                    e.x = x;
                    e.y = y;
                    e.width = w;
                    e.height = h;
                });
            }
        }
    }

    /// Layout of the editor overlay for the current content.
    pub fn text_editor_layout(&self, edit: &TextEdit) -> Option<TextEditorLayout> {
        let el = self.element(&edit.id)?;
        let container = self.container_of(el);
        let (x, y) = match &container {
            Some(c) if c.kind == "arrow" => self.arrow_label_position(c, el),
            _ => (el.x, el.y),
        };
        let angle = match &container {
            Some(c) if c.kind != "arrow" => c.angle,
            _ => el.angle,
        };
        let max_width = match &container {
            Some(c) => Some(bound_text_max_width(c, Some(el))),
            None if !el.auto_resize => Some(el.width),
            None => None,
        };
        Some(TextEditorLayout {
            x,
            y,
            width: el.width,
            height: el.height,
            angle,
            max_width,
            font_family: el.font_family,
            font_size: el.font_size,
            line_height: line_height_of(el),
            text_align: el.text_align.clone(),
            vertical_align: el.vertical_align.clone(),
            color: el.stroke_color.clone(),
            opacity: el.opacity,
        })
    }

    /// End the session with the final content and commit one undo entry (which includes the
    /// creation for new text). Empty text deletes the element: a new element leaves no trace, an
    /// existing one is marked deleted and unbound from its container. Returns the id that should
    /// be selected afterwards (the container for bound text), `None` if the text is gone.
    pub fn finish_text_edit(&mut self, edit: TextEdit, text: &str) -> Option<String> {
        // Opened and closed without typing: leave the element exactly as it was (no re-measure,
        // no version bump, no undo entry, no save).
        let untouched = !edit.is_new
            && !self.has_pending()
            && !text.trim().is_empty()
            && self
                .element(&edit.id)
                .is_some_and(|e| e.original_text.as_deref().unwrap_or(&e.text) == normalize_text(text));
        if untouched {
            self.set_hidden(&edit.id, false);
            let selected = edit.container.clone().unwrap_or_else(|| edit.id.clone());
            self.selection = vec![selected.clone()];
            return Some(selected);
        }
        self.update_text_edit(&edit, text);
        self.set_hidden(&edit.id, false);
        let empty = text.trim().is_empty();
        let result = if empty {
            if let Some(c) = &edit.container {
                let id = edit.id.clone();
                self.update(c, |e| {
                    if let Some(b) = e.bound_elements.as_mut() {
                        b.retain(|b| b.id != id);
                    }
                });
            }
            if edit.is_new {
                self.remove_entirely(&edit.id);
            } else {
                self.update(&edit.id, |e| e.is_deleted = true);
            }
            self.prune_selection();
            None
        } else {
            let selected = edit.container.clone().unwrap_or_else(|| edit.id.clone());
            self.selection = vec![selected.clone()];
            Some(selected)
        };
        self.commit();
        result
    }
}

/// `getApproxMinLineWidth`: the widest of `A-Z0-9` plus padding.
fn approx_min_line_width(family: i64, size: f64) -> f64 {
    let widest = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
        .chars()
        .map(|c| text_width(&c.to_string(), family, size))
        .fold(0.0, f64::max);
    widest + BOUND_TEXT_PADDING * 2.0
}
