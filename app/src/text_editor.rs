//! The text editor overlay: an egui text box drawn exactly where the element renders, in the
//! element's own font, size and colour, scaled with the zoom and growing as you type (what
//! Excalidraw's `textWysiwyg.tsx` does with a `<textarea>`).
//!
//! The document does the layout (wrapping, container growth); the overlay shows its
//! [`TextEditorLayout`] and reports the content back through [`crate::editor::Editor::sync_text`].

use std::sync::Arc;

use eframe::egui::{
    self, Align, Area, Color32, Context, FontData, FontFamily, FontId, Id, Key, Margin, Order, Rect, TextEdit,
    epaint::text::{FontInsert, InsertFontFamily},
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
    text_edit::TextEditState,
};
use excalidraw_edit::{Document, TextEditorLayout};
use excalidraw_render::color::Rgba;

use crate::editor::TextSession;
use crate::overlay::Mapper;

/// The egui font family an Excalidraw `fontFamily` id is registered under.
fn family_name(family: i64) -> String {
    format!("excalidraw-{family}")
}

/// Registers the TTF the renderer draws `family` with, once, so the editor shows the same glyphs.
/// egui picks a new font up on the next frame; until then the default font stands in.
pub(crate) fn ensure_font(ctx: &Context, family: i64) -> FontFamily {
    let name = family_name(family);
    let fam = FontFamily::Name(Arc::from(name.as_str()));
    let requested = ctx.data_mut(|d| {
        let loaded: &mut std::collections::HashSet<i64> = d.get_temp_mut_or_default(Id::new("loaded-fonts"));
        !loaded.insert(family)
    });
    if !requested {
        let font = FontData::from_static(excalidraw_render::text::font_bytes(family));
        ctx.add_font(FontInsert::new(
            &name,
            font,
            vec![InsertFontFamily { family: fam.clone(), priority: epaint_priority_highest() }],
        ));
        ctx.request_repaint();
    }
    if ctx.fonts(|f| f.families().contains(&fam)) { fam } else { FontFamily::Proportional }
}

fn epaint_priority_highest() -> egui::epaint::text::FontPriority {
    egui::epaint::text::FontPriority::Highest
}

/// `Document` colour string to egui, opaque. Falls back to Excalidraw's default stroke.
fn color(css: &str, opacity: f64) -> Color32 {
    let rgba = Rgba::parse(css).unwrap_or(Rgba::parse("#1e1e1e").expect("default stroke parses"));
    let c = rgba.to_skia();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(
        byte(c.red()),
        byte(c.green()),
        byte(c.blue()),
        byte(c.alpha() * (opacity as f32 / 100.0)),
    )
}

fn align(text_align: &str) -> Align {
    match text_align {
        "center" => Align::Center,
        "right" => Align::RIGHT,
        _ => Align::LEFT,
    }
}

/// What the overlay did this frame.
pub struct Output {
    /// The editor's screen rectangle.
    pub rect: Rect,
    /// Cmd/Ctrl+Enter or Escape was pressed: end the session.
    pub finish: bool,
}

/// Shows the text editor for `session`. Returns `None` if the document no longer has a layout for it.
/// `dark`: the canvas theme. Excalidraw's `<textarea>` has `filter: var(--theme-filter)`, so the
/// text, caret and selection look as they will on the dark canvas.
pub fn show(ctx: &Context, m: &Mapper, doc: &Document, session: &mut TextSession, dark: bool) -> Option<Output> {
    let layout = doc.text_editor_layout(&session.edit)?;
    let id = Id::new("text-editor");

    // Keys that end the session are taken before the text box sees them.
    let finish = ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::COMMAND, Key::Enter) || i.consume_key(egui::Modifiers::NONE, Key::Escape)
    });

    let family = ensure_font(ctx, layout.font_family);
    let zoom = m.view.zoom;
    let rect = editor_rect(m, &layout);
    let font = FontId::new((layout.font_size as f32 * zoom).max(1.0), family);
    let line_height = (layout.font_size * layout.line_height) as f32 * zoom;
    let text_color = crate::overlay::ink(color(&layout.color, layout.opacity), dark);
    let halign = align(&layout.text_align);

    let mut text_rect = rect;
    let response =
        Area::new(id.with("area")).order(Order::Foreground).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            // The caret takes the text's colour, as in the browser's textarea.
            ui.visuals_mut().text_cursor.stroke.color = text_color;
            ui.visuals_mut().selection.bg_fill = text_color.gamma_multiply(0.2);
            let wrap = layout.max_width.map(|w| w as f32 * zoom);
            let layouter_font = font.clone();
            let mut layouter = move |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
                let mut job = LayoutJob::single_section(
                    text.as_str().to_owned(),
                    TextFormat {
                        font_id: layouter_font.clone(),
                        color: text_color,
                        line_height: Some(line_height),
                        ..Default::default()
                    },
                );
                job.wrap.max_width = wrap.unwrap_or(f32::INFINITY).min(wrap_width.max(1.0)).max(1.0);
                if wrap.is_none() {
                    job.wrap.max_width = f32::INFINITY;
                }
                // epaint centres (or right-aligns) rows around x = 0 and `TextEdit` doesn't undo that,
                // so move the rows into the wrap width by hand.
                // Auto-sized standalone text is as wide as its widest line: alignment only matters in a container.
                job.halign = if wrap.is_some() { halign } else { Align::LEFT };
                let mut galley = ui.fonts_mut(|f| f.layout_job(job));
                if halign != Align::LEFT && wrap.is_some() {
                    shift_rows_into_width(&mut galley, wrap_width.max(1.0), halign);
                }
                galley
            };
            let width = rect.width().max(font.size);
            let edit = TextEdit::multiline(&mut session.text)
                .id(id)
                .font(font.clone())
                .text_color(text_color)
                .frame(false)
                .margin(Margin::ZERO)
                .desired_width(width)
                .desired_rows(1)
                .lock_focus(true)
                .layouter(&mut layouter);
            let output = edit.show(ui);
            text_rect = output.response.rect;
            output
        });

    let output = response.inner;
    // Take the keyboard once the pointer is up: egui drops focus requested during a press.
    if session.fresh && !ctx.input(|i| i.pointer.any_down()) {
        session.fresh = false;
        output.response.request_focus();
        // Existing text opens fully selected, as in Excalidraw.
        let len = session.text.chars().count();
        if len > 0 {
            let mut state = TextEditState::load(ctx, id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(len))));
            state.store(ctx, id);
        }
    }
    Some(Output { rect: text_rect.union(rect), finish })
}

/// epaint centres (or right-aligns) the rows of a laid out text around x = 0, which `TextEdit` doesn't
/// expect: it paints the galley from its left edge and finds the caret from the glyph positions inside
/// each row. This moves the glyphs themselves so the rows sit in `[0, width]`, caret and selection included.
fn shift_rows_into_width(galley: &mut Arc<egui::Galley>, width: f32, halign: Align) {
    let g = Arc::make_mut(galley);
    for placed in &mut g.rows {
        // Centred rows start at -w/2, right-aligned ones at -w.
        let dx = placed.pos.x + if halign == Align::Center { width / 2.0 } else { width };
        placed.pos.x = 0.0;
        let row = Arc::make_mut(&mut placed.row);
        for glyph in &mut row.glyphs {
            glyph.pos.x += dx;
        }
        for vertex in &mut row.visuals.mesh.vertices {
            vertex.pos.x += dx;
        }
        row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(egui::vec2(dx, 0.0));
        row.size.x += dx;
    }
    g.mesh_bounds = Rect::from_min_max(egui::pos2(0.0, g.mesh_bounds.min.y), egui::pos2(width, g.mesh_bounds.max.y));
    g.rect = Rect::from_min_max(egui::pos2(0.0, g.rect.min.y), egui::pos2(width, g.rect.max.y));
}

/// Where the text box goes on screen: the document's layout box, scaled and moved by the view. Text in
/// a container wraps at the container's text width, so the box is that wide (placed by the text's
/// alignment, centred by default) rather than as wide as the text so far.
fn editor_rect(m: &Mapper, l: &TextEditorLayout) -> Rect {
    let (x, width) = match l.max_width {
        Some(wrap) if wrap > l.width => {
            let x = match l.text_align.as_str() {
                "left" => l.x,
                "right" => l.x + l.width - wrap,
                _ => l.x + l.width / 2.0 - wrap / 2.0,
            };
            (x, wrap)
        }
        _ => (l.x, l.width),
    };
    let min = m.pt(excalidraw_edit::Point::new(x, l.y));
    Rect::from_min_size(min, egui::vec2(width as f32, l.height as f32) * m.view.zoom)
}
