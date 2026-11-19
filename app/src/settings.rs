//! The Settings window (⌘,): a modal over whatever is showing. Changes apply as you make them, so
//! you see them; Cancel puts back what was there when the window opened, Done keeps them.

use std::path::Path;

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Id, Margin, Modal, Pos2, Rect,
    Response, Sense, Shadow, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::config::{Appearance, Settings};
use crate::theme::Palette;

const WIDTH: f32 = 600.0;
const ROW: f32 = 36.0;
const RADIUS: u8 = 8;

/// What the window asks of the app this frame.
#[derive(Default)]
pub struct Output {
    /// A setting changed: save, and apply it.
    pub changed: bool,
    /// Show a folder picker for the drafts folder.
    pub choose_drafts: bool,
    /// Close, keeping the changes.
    pub done: bool,
    /// Close, putting the settings back as they were when the window opened.
    pub cancel: bool,
}

/// The semibold UI font, registered by the app as a named family.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// `drafts`: the folder drafts go to now (the default when none is set).
pub fn show(ctx: &Context, palette: &Palette, settings: &mut Settings, drafts: Option<&Path>) -> Output {
    let mut out = Output::default();
    let frame = Frame::new()
        .fill(palette.content)
        .stroke(Stroke::new(1.0_f32, palette.separator))
        .corner_radius(CornerRadius::same(14))
        .shadow(Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(80) })
        .inner_margin(Margin::symmetric(28, 24));
    let modal =
        Modal::new(Id::new("settings")).frame(frame).backdrop_color(Color32::from_black_alpha(60)).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

            // Title and close button.
            let (bar, _) = ui.allocate_exact_size(vec2(WIDTH, 32.0), Sense::hover());
            ui.painter().text(bar.left_center(), Align2::LEFT_CENTER, "Settings", semibold(22.0), palette.text);
            let close = Rect::from_center_size(pos2(bar.right() - 12.0, bar.center().y), vec2(28.0, 28.0));
            if close_button(ui, close, palette).clicked() {
                out.cancel = true;
            }
            ui.add_space(14.0);

            divider(ui, palette);
            section(ui, palette, "Window", None);
            out.changed |=
                checkbox(ui, palette, &mut settings.remember_window, "Remember the window's size and position");
            ui.add_space(8.0);
            out.changed |= checkbox(ui, palette, &mut settings.reopen_tabs, "Reopen the drawings that were open");
            ui.add_space(18.0);

            divider(ui, palette);
            section(
                ui,
                palette,
                "Drafts",
                Some("New drawings start as drafts here; ⌘S names and saves them elsewhere."),
            );
            let (row, _) = ui.allocate_exact_size(vec2(WIDTH, ROW), Sense::hover());
            let button = Rect::from_min_max(pos2(row.right() - 96.0, row.top()), row.max);
            let field = Rect::from_min_max(row.min, pos2(button.left() - 12.0, row.bottom()));
            path_field(ui, field, drafts, palette);
            if secondary_button(ui, button, "Change…", palette).clicked() {
                out.choose_drafts = true;
            }
            if settings.drafts_folder.is_some() {
                ui.add_space(6.0);
                let (reset, response) = ui.allocate_exact_size(vec2(160.0, 18.0), Sense::click());
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                let color = if response.hovered() { palette.text } else { palette.accent };
                ui.painter().text(
                    reset.left_center(),
                    Align2::LEFT_CENTER,
                    "Use the default folder",
                    FontId::proportional(12.5),
                    color,
                );
                if response.clicked() {
                    settings.drafts_folder = None;
                    out.changed = true;
                }
            }
            ui.add_space(18.0);

            divider(ui, palette);
            section(ui, palette, "Drawing", None);
            out.changed |= checkbox(
                ui,
                palette,
                &mut settings.ellipse_hooks,
                "Ellipse outlines end in small hooks, like excalidraw.com",
            );
            ui.add_space(18.0);

            divider(ui, palette);
            section(ui, palette, "Appearance", None);
            out.changed |= segmented(
                ui,
                palette,
                &mut settings.appearance,
                &[(Appearance::System, "System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")],
            );
            ui.add_space(28.0);

            // Cancel and Done, right-aligned.
            let (footer, _) = ui.allocate_exact_size(vec2(WIDTH, 38.0), Sense::hover());
            let done = Rect::from_min_max(pos2(footer.right() - 88.0, footer.top()), footer.max);
            let cancel = Rect::from_min_max(
                pos2(done.left() - 12.0 - 92.0, footer.top()),
                pos2(done.left() - 12.0, footer.bottom()),
            );
            if secondary_button(ui, cancel, "Cancel", palette).clicked() {
                out.cancel = true;
            }
            if primary_button(ui, done, "Done", palette).clicked() {
                out.done = true;
            }
        });
    // Escape or a click outside: like Cancel.
    if modal.should_close() && !out.done {
        out.cancel = true;
    }
    out
}

fn divider(ui: &mut Ui, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, palette.separator));
    ui.add_space(18.0);
}

fn section(ui: &mut Ui, palette: &Palette, title: &str, hint: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 20.0), Sense::hover());
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, title, semibold(15.0), palette.text);
    if let Some(hint) = hint {
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 18.0), Sense::hover());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, hint, FontId::proportional(13.0), palette.text_weak);
    }
    ui.add_space(12.0);
}

/// A rounded square, filled with the accent and a check mark when on; the label clicks it too.
fn checkbox(ui: &mut Ui, palette: &Palette, on: &mut bool, label: &str) -> bool {
    let font = FontId::proportional(14.5);
    let text_width = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font.clone(), palette.text).size().x);
    let (rect, response) = ui.allocate_exact_size(vec2(22.0 + 10.0 + text_width, 22.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let box_rect = Rect::from_min_size(rect.min, vec2(20.0, 20.0)).translate(vec2(1.0, 1.0));
    let painter = ui.painter();
    if *on {
        painter.rect_filled(box_rect, CornerRadius::same(5), palette.accent);
        let p = |x: f32, y: f32| box_rect.min + vec2(x, y);
        let check = Stroke::new(2.0_f32, Color32::WHITE);
        painter.line_segment([p(5.0, 10.5), p(8.5, 14.0)], check);
        painter.line_segment([p(8.5, 14.0), p(15.0, 6.5)], check);
    } else {
        let border = if response.hovered() { palette.text_weak } else { palette.separator };
        painter.rect(box_rect, CornerRadius::same(5), palette.hover, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    }
    painter.text(pos2(box_rect.right() + 11.0, rect.center().y), Align2::LEFT_CENTER, label, font, palette.text);
    if response.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// A read-only field showing a folder, with a folder icon; the full path on hover.
fn path_field(ui: &mut Ui, rect: Rect, folder: Option<&Path>, palette: &Palette) {
    let response = ui.interact(rect, Id::new("drafts-path"), Sense::hover());
    if let Some(folder) = folder {
        response.on_hover_text(folder.display().to_string());
    }
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(RADIUS),
        palette.hover.gamma_multiply(0.6),
        Stroke::new(1.0_f32, palette.separator),
        StrokeKind::Inside,
    );
    // A folder: a tab on the top left of a rounded rectangle.
    let icon = Rect::from_min_size(pos2(rect.left() + 14.0, rect.center().y - 6.5), vec2(18.0, 13.0));
    let stroke = Stroke::new(1.3_f32, palette.text_weak);
    painter.rect_stroke(icon, CornerRadius::same(2), stroke, StrokeKind::Inside);
    painter.line_segment([icon.left_top() + vec2(1.0, 0.0), icon.left_top() + vec2(6.0, -2.5)], stroke);
    painter.line_segment([icon.left_top() + vec2(6.0, -2.5), icon.left_top() + vec2(8.5, 0.0)], stroke);
    let shown = folder.map_or_else(|| "No folder".to_string(), tidy);
    let text_rect = Rect::from_min_max(pos2(icon.right() + 12.0, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
    let galley = crate::picker::line(ui, shown, 14.0, palette.text, text_rect.width());
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(text_rect.left(), y), galley, palette.text);
}

/// One of a few choices, as a row of joined segments; the chosen one is tinted with the accent.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, palette: &Palette, value: &mut T, options: &[(T, &str)]) -> bool {
    const SEGMENT: f32 = 112.0;
    let (rect, _) = ui.allocate_exact_size(vec2(SEGMENT * options.len() as f32, ROW), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(RADIUS),
        palette.hover.gamma_multiply(0.6),
        Stroke::new(1.0_f32, palette.separator),
        StrokeKind::Inside,
    );
    let mut changed = false;
    for (i, (option, label)) in options.iter().enumerate() {
        let segment = Rect::from_min_size(pos2(rect.left() + i as f32 * SEGMENT, rect.top()), vec2(SEGMENT, ROW));
        let response =
            ui.interact(segment, Id::new(("segment", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let selected = *value == *option;
        let painter = ui.painter();
        if selected {
            let tint = Color32::from_rgba_unmultiplied(palette.accent.r(), palette.accent.g(), palette.accent.b(), 56);
            painter.rect(
                segment,
                CornerRadius::same(RADIUS),
                tint,
                Stroke::new(1.0_f32, palette.accent),
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            painter.rect_filled(segment.shrink(2.0), CornerRadius::same(RADIUS - 2), palette.hover);
        }
        // A divider between two segments, unless one of them is chosen.
        let next_selected = options.get(i + 1).is_some_and(|(o, _)| *value == *o);
        if i + 1 < options.len() && !selected && !next_selected {
            let x = segment.right();
            painter.line_segment(
                [Pos2::new(x, segment.top() + 9.0), Pos2::new(x, segment.bottom() - 9.0)],
                Stroke::new(1.0_f32, palette.separator),
            );
        }
        let color = if selected { palette.text } else { palette.text_weak };
        painter.text(segment.center(), Align2::CENTER_CENTER, *label, FontId::proportional(14.0), color);
        if response.clicked() && !selected {
            *value = *option;
            changed = true;
        }
    }
    changed
}

fn secondary_button(ui: &mut Ui, rect: Rect, label: &str, palette: &Palette) -> Response {
    let response =
        ui.interact(rect, Id::new(("button", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let fill = if response.hovered() { palette.separator } else { palette.hover };
    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), palette.text);
    response
}

fn primary_button(ui: &mut Ui, rect: Rect, label: &str, palette: &Palette) -> Response {
    let response =
        ui.interact(rect, Id::new(("button", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let fill = if response.hovered() { palette.accent.gamma_multiply(0.85) } else { palette.accent };
    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, semibold(14.0), Color32::WHITE);
    response
}

fn close_button(ui: &mut Ui, rect: Rect, palette: &Palette) -> Response {
    let response = ui
        .interact(rect, Id::new("settings-close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Close");
    if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), palette.hover);
    }
    let (c, d) = (rect.center(), 6.0);
    let stroke = Stroke::new(1.6_f32, palette.text_weak);
    ui.painter().line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
    ui.painter().line_segment([c + vec2(d, -d), c + vec2(-d, d)], stroke);
    response
}

fn tidy(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    crate::picker::tidy(home.as_deref(), path)
}
