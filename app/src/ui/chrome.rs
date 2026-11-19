//! Components for the app's own surfaces (start screen, tabs, palette, settings, dialogs). They
//! take their colours from [`crate::theme::palette`] for the current appearance.
//!
//! Widgets that flow in a layout implement [`egui::Widget`] (`ui.add(Button::primary("Done"))`,
//! or `ui.put(rect, …)` to place them); the few that are always placed at a computed spot take a
//! `Rect`.

use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Margin, Painter, Rect, Response, Sense, Shadow, Stroke,
    StrokeKind, TextEdit, Ui, Widget, pos2, vec2,
};

use super::{CONTROL_HEIGHT, RADIUS, RADIUS_DIALOG, RADIUS_SMALL, TEXT_BODY, TEXT_HEADING, TEXT_SMALL, body, semibold};
use crate::theme::{Palette, palette};

fn palette_of(ui: &Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

/// The frame of dialogs and popovers: the settings window, the ⌘K palette, the rename dialog.
pub fn dialog_frame(palette: &Palette, margin: Margin) -> Frame {
    Frame::new()
        .fill(palette.content)
        .stroke(Stroke::new(1.0_f32, palette.separator))
        .corner_radius(CornerRadius::same(RADIUS_DIALOG))
        .shadow(Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(70) })
        .inner_margin(margin)
}

/// What dialogs dim the window with.
pub const BACKDROP: Color32 = Color32::from_black_alpha(50);

/// The frame of a notice at the bottom of the window.
pub fn banner_frame(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.content)
        .stroke(Stroke::new(1.0_f32, palette.separator))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::symmetric(12, 8))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Primary,
    Secondary,
}

/// A text button: primary (filled with the accent) for the main action, secondary (grey) for the
/// others.
pub struct Button<'a> {
    label: &'a str,
    kind: Kind,
    min_width: f32,
}

impl<'a> Button<'a> {
    pub fn primary(label: &'a str) -> Self {
        Self { label, kind: Kind::Primary, min_width: 0.0 }
    }

    pub fn secondary(label: &'a str) -> Self {
        Self { label, kind: Kind::Secondary, min_width: 0.0 }
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let palette = palette_of(ui);
        let font = if self.kind == Kind::Primary { semibold(TEXT_BODY) } else { body(TEXT_BODY) };
        let text = if self.kind == Kind::Primary { Color32::WHITE } else { palette.text };
        let galley = ui.painter().layout_no_wrap(self.label.to_string(), font, text);
        let width = (galley.size().x + 32.0).max(self.min_width);
        let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let fill = match (self.kind, response.hovered()) {
            (Kind::Primary, false) => palette.accent,
            (Kind::Primary, true) => palette.accent.gamma_multiply(0.85),
            (Kind::Secondary, false) => palette.hover,
            (Kind::Secondary, true) => palette.separator,
        };
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), fill);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, text);
        response
    }
}

/// A small square button at `rect` showing an icon drawn by `paint` (in the given colour), with a
/// soft square behind it while hovered or `active`.
pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    active: bool,
    paint: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let palette = palette_of(ui);
    let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() || active {
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS_SMALL), palette.hover);
    }
    paint(ui.painter(), rect, palette.text_weak);
    response
}

/// An × button at `rect`, for closing dialogs and tabs.
pub fn close_button(ui: &mut Ui, rect: Rect, id: Id) -> Response {
    let d = (rect.width() * 0.2).min(6.0);
    icon_button(ui, rect, id, false, |painter, rect, color| {
        let c = rect.center();
        let stroke = Stroke::new(1.5_f32, color);
        painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
        painter.line_segment([c + vec2(d, -d), c + vec2(-d, d)], stroke);
    })
}

/// A rounded square, filled with the accent and a check mark when on; the label toggles it too.
pub struct Checkbox<'a> {
    on: &'a mut bool,
    label: &'a str,
}

impl<'a> Checkbox<'a> {
    pub fn new(on: &'a mut bool, label: &'a str) -> Self {
        Self { on, label }
    }
}

impl Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let palette = palette_of(ui);
        let galley = ui.painter().layout_no_wrap(self.label.to_string(), body(TEXT_BODY + 0.5), palette.text);
        let (rect, mut response) = ui.allocate_exact_size(vec2(30.0 + galley.size().x, 22.0), Sense::click());
        response = response.on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            *self.on = !*self.on;
            response.mark_changed();
        }
        let tick = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(20.0, 20.0));
        let painter = ui.painter();
        if *self.on {
            painter.rect_filled(tick, CornerRadius::same(5), palette.accent);
            let p = |x: f32, y: f32| tick.min + vec2(x, y);
            let stroke = Stroke::new(2.0_f32, Color32::WHITE);
            painter.line_segment([p(5.0, 10.5), p(8.5, 14.0)], stroke);
            painter.line_segment([p(8.5, 14.0), p(15.0, 6.5)], stroke);
        } else {
            let border = if response.hovered() { palette.text_weak } else { palette.separator };
            painter.rect(tick, CornerRadius::same(5), palette.hover, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }
        let y = rect.center().y - galley.size().y / 2.0;
        painter.galley(pos2(tick.right() + 10.0, y), galley, palette.text);
        response
    }
}

/// One of a few choices as a row of joined segments; the chosen one is tinted with the accent.
pub struct Segmented<'a, T> {
    value: &'a mut T,
    options: &'a [(T, &'a str)],
    segment_width: f32,
}

impl<'a, T: PartialEq + Copy> Segmented<'a, T> {
    pub fn new(value: &'a mut T, options: &'a [(T, &'a str)]) -> Self {
        Self { value, options, segment_width: 112.0 }
    }
}

impl<T: PartialEq + Copy> Widget for Segmented<'_, T> {
    fn ui(self, ui: &mut Ui) -> Response {
        let palette = palette_of(ui);
        let n = self.options.len();
        let w = self.segment_width;
        let (rect, mut response) = ui.allocate_exact_size(vec2(w * n as f32, CONTROL_HEIGHT), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS),
            field_fill(&palette),
            Stroke::new(1.0_f32, palette.separator),
            StrokeKind::Inside,
        );
        for (i, (option, label)) in self.options.iter().enumerate() {
            let segment = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, CONTROL_HEIGHT));
            let hit =
                ui.interact(segment, response.id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let selected = *self.value == *option;
            let painter = ui.painter();
            if selected {
                let a = palette.accent;
                let tint = Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 56);
                painter.rect(segment, CornerRadius::same(RADIUS), tint, Stroke::new(1.0_f32, a), StrokeKind::Inside);
            } else if hit.hovered() {
                painter.rect_filled(segment.shrink(2.0), CornerRadius::same(RADIUS - 2), palette.hover);
            }
            let next_selected = self.options.get(i + 1).is_some_and(|(o, _)| *self.value == *o);
            if i + 1 < n && !selected && !next_selected {
                let x = segment.right();
                painter.vline(x, segment.top() + 9.0..=segment.bottom() - 9.0, Stroke::new(1.0_f32, palette.separator));
            }
            let color = if selected { palette.text } else { palette.text_weak };
            painter.text(segment.center(), Align2::CENTER_CENTER, *label, body(TEXT_BODY), color);
            if hit.clicked() && !selected {
                *self.value = *option;
                response.mark_changed();
            }
        }
        response
    }
}

/// The fill of fields and segmented controls: a little apart from the surface they're on.
fn field_fill(palette: &Palette) -> Color32 {
    palette.hover.gamma_multiply(0.6)
}

/// How a [`search_field`] is drawn.
#[derive(Clone, Copy, PartialEq)]
pub enum SearchStyle {
    /// A filled, rounded field (the start screen).
    Filled,
    /// No box, a hairline under it (the top of the ⌘K palette).
    Bare,
}

/// A search field at `rect`: magnifier, borderless text, and optionally a key hint on the right
/// while it doesn't have the keyboard. Returns the text field's response.
pub fn search_field(
    ui: &mut Ui,
    rect: Rect,
    query: &mut String,
    id: Id,
    hint: &str,
    style: SearchStyle,
    key_hint: Option<&str>,
) -> Response {
    let palette = palette_of(ui);
    let focused = ui.memory(|m| m.has_focus(id));
    if style == SearchStyle::Filled {
        // Clicking anywhere in the field types into it.
        let background = ui.interact(rect, id.with("background"), Sense::click()).on_hover_cursor(CursorIcon::Text);
        if background.clicked() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let fill = if focused { palette.hover } else { palette.hover.gamma_multiply(0.75) };
        let stroke = if focused { palette.separator } else { Color32::TRANSPARENT };
        ui.painter().rect(rect, CornerRadius::same(RADIUS), fill, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
    }
    let icon = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    super::paint_magnifier(ui, icon, palette.text_weak);
    let key = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(18.0, 18.0));
    let right = if key_hint.is_some() { key.left() - 8.0 } else { rect.right() - 12.0 };
    // One text row, centred (a taller rect would put the text at its top).
    let font = body(TEXT_BODY + if style == SearchStyle::Bare { 1.0 } else { 0.0 });
    let row = ui.fonts_mut(|f| f.row_height(&font));
    let field_rect = Rect::from_min_max(
        pos2(icon.right() + 10.0, rect.center().y - row / 2.0),
        pos2(right, rect.center().y + row / 2.0),
    );
    let field = ui.put(
        field_rect,
        TextEdit::singleline(query)
            .id(id)
            .frame(false)
            .hint_text(hint)
            .font(font)
            .text_color(palette.text)
            .margin(Margin::ZERO)
            .desired_width(field_rect.width()),
    );
    if let Some(key_hint) = key_hint
        && !field.has_focus()
    {
        let painter = ui.painter();
        let stroke = Stroke::new(1.0_f32, palette.separator);
        painter.rect_stroke(key, CornerRadius::same(4), stroke, StrokeKind::Inside);
        painter.text(key.center(), Align2::CENTER_CENTER, key_hint, body(11.0), palette.text_weak);
    }
    if style == SearchStyle::Bare {
        let x = rect.x_range();
        ui.painter().hline(x, rect.bottom(), Stroke::new(1.0_f32, palette.separator));
    }
    field
}

/// A read-only field at `rect` showing a folder (`~` for home) with a folder icon; the full path
/// on hover.
pub fn path_field(ui: &mut Ui, rect: Rect, id: Id, folder: Option<&Path>) {
    let palette = palette_of(ui);
    let response = ui.interact(rect, id, Sense::hover());
    if let Some(folder) = folder {
        response.on_hover_text(folder.display().to_string());
    }
    let painter = ui.painter();
    let stroke = Stroke::new(1.0_f32, palette.separator);
    painter.rect(rect, CornerRadius::same(RADIUS), field_fill(&palette), stroke, StrokeKind::Inside);
    // A folder: a tab on the top left of a rounded rectangle.
    let icon = Rect::from_min_size(pos2(rect.left() + 14.0, rect.center().y - 6.0), vec2(18.0, 13.0));
    let ink = Stroke::new(1.3_f32, palette.text_weak);
    painter.rect_stroke(icon, CornerRadius::same(2), ink, StrokeKind::Inside);
    painter.line_segment([icon.left_top() + vec2(1.0, 0.0), icon.left_top() + vec2(6.0, -2.5)], ink);
    painter.line_segment([icon.left_top() + vec2(6.0, -2.5), icon.left_top() + vec2(8.5, 0.0)], ink);
    let shown = folder.map_or_else(|| "No folder".to_string(), super::tidy_home);
    let left = icon.right() + 12.0;
    let galley = super::line(ui, shown, TEXT_BODY, palette.text, rect.right() - 12.0 - left);
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(left, y), galley, palette.text);
}

/// A section's title (semibold), with an optional line of explanation under it.
pub fn section_header(ui: &mut Ui, width: f32, title: &str, hint: Option<&str>) {
    let palette = palette_of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, title, semibold(TEXT_HEADING), palette.text);
    if let Some(hint) = hint {
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
        let font = body(TEXT_SMALL + 0.5);
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, hint, font, palette.text_weak);
    }
}

/// A hairline across `width`.
pub fn divider(ui: &mut Ui, width: f32) {
    let palette = palette_of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, palette.separator));
}

/// A text link: accent, brighter on hover.
pub fn link(ui: &mut Ui, label: &str) -> Response {
    let palette = palette_of(ui);
    let galley = ui.painter().layout_no_wrap(label.to_string(), body(TEXT_SMALL), palette.accent);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let color = if response.hovered() { palette.text } else { palette.accent };
    ui.painter().galley(rect.min, galley, color);
    response
}

/// Lets egui's own widgets (popup menus, plain buttons) match: rounded like ours, no harsh
/// outlines. Call once on the context.
pub fn style_egui(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        let radius = CornerRadius::same(RADIUS_SMALL);
        let visuals = &mut style.visuals;
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = radius;
        }
        // Menus are popovers: their rows are concentric with their corners.
        let padding = super::POPOVER_PADDING;
        for widget in [&mut visuals.widgets.hovered, &mut visuals.widgets.active, &mut visuals.widgets.open] {
            widget.corner_radius = CornerRadius::same(super::RADIUS_ROW);
        }
        visuals.menu_corner_radius = CornerRadius::same(RADIUS_DIALOG);
        // Tooltips and menus: the soft shadow the islands have, not egui's heavy default.
        visuals.popup_shadow = Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(28) };
        visuals.window_corner_radius = CornerRadius::same(RADIUS_DIALOG);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.menu_margin = Margin::same(padding as i8);
    });
}
