//! Components for the islands floating on the canvas (toolbar, properties panel, bottom bar and
//! their popups), drawn like excalidraw.com's, in its light or dark theme: the canvas follows the
//! app's Appearance setting, and the islands follow the canvas ([`Colors::new`]).
//!
//! Sizes and colours come from Excalidraw's `css/theme.scss`, `ToolIcon.scss` and `Island.scss`
//! (MIT).

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke,
    StrokeKind, Ui, Vec2, vec2,
};

use super::{INLINE_PADDING, RADIUS, RADIUS_INLINE, body};
use crate::icons::{Glyph, Icons, icon_rect};

/// Excalidraw's island colours in the light and dark themes (`css/theme.scss`).
#[derive(Clone, Copy)]
pub struct Colors {
    /// The dark theme: colours of the drawing shown here (swatches) go through its filter.
    pub dark: bool,
    pub island: Color32,
    pub on_surface: Color32,
    /// `--color-surface-high`: hover background and dividers.
    pub surface_high: Color32,
    /// `--color-surface-primary-container`: the selected option's background.
    pub selected_bg: Color32,
    /// `--color-on-primary-container`: the selected option's icon and text.
    pub selected_fg: Color32,
    pub keybinding: Color32,
    pub hint: Color32,
    /// Section labels in panels and menus, and shortcuts in menus.
    pub label: Color32,
    /// `--input-bg-color`: text fields and sliders inside an island.
    pub input: Color32,
    /// `--color-primary`.
    pub primary: Color32,
}

impl Colors {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                island: Color32::from_rgb(0x23, 0x23, 0x29),
                on_surface: Color32::from_rgb(0xe3, 0xe3, 0xe8),
                surface_high: Color32::from_rgb(0x2e, 0x2d, 0x39),
                selected_bg: Color32::from_rgb(0x40, 0x3e, 0x6a),
                selected_fg: Color32::from_rgb(0xe0, 0xdf, 0xff),
                keybinding: Color32::from_rgb(0x7a, 0x7a, 0x7a),
                hint: Color32::from_rgb(0x7a, 0x7a, 0x7a),
                // `--color-gray-40`, the muted text of the dark theme.
                label: Color32::from_rgb(0xb8, 0xb8, 0xb8),
                input: Color32::from_rgb(0x12, 0x12, 0x12),
                primary: Color32::from_rgb(0xa8, 0xa5, 0xff),
            }
        } else {
            Self {
                dark,
                island: Color32::WHITE,
                on_surface: Color32::from_rgb(0x1b, 0x1b, 0x1f),
                surface_high: Color32::from_rgb(0xf1, 0xf0, 0xff),
                selected_bg: Color32::from_rgb(0xe0, 0xdf, 0xff),
                selected_fg: Color32::from_rgb(0x03, 0x00, 0x64),
                keybinding: Color32::from_rgb(0xb8, 0xb8, 0xb8),
                hint: Color32::from_rgb(0xb8, 0xb8, 0xb8),
                label: LABEL_COLOR,
                input: Color32::WHITE,
                primary: PRIMARY,
            }
        }
    }

    /// A colour of the drawing as it shows on the canvas (swatches: Excalidraw's
    /// `.color-picker__button` has `filter: var(--theme-filter)`).
    pub fn canvas(&self, c: Color32) -> Color32 {
        crate::overlay::ink(c, self.dark)
    }
}

/// Excalidraw's island shadow: a hairline ring and a soft drop shadow.
pub const SHADOW: Shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: Color32::from_black_alpha(16) };
pub const RING: Stroke = Stroke { width: 1.0, color: Color32::from_black_alpha(22) };
/// Section labels in panels and menus.
pub const LABEL: f32 = 12.5;
/// [`Colors::label`] in the light theme.
const LABEL_COLOR: Color32 = Color32::from_rgb(0x5b, 0x5b, 0x66);

/// An island's frame, with `padding` inside.
pub fn frame(colors: &Colors, padding: i8) -> Frame {
    Frame::new()
        .fill(colors.island)
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::same(padding))
        .shadow(SHADOW)
        .stroke(RING)
}

/// A panel section's label.
pub fn section_label(ui: &mut Ui, colors: &Colors, text: &str) {
    if !text.is_empty() {
        ui.label(RichText::new(text).size(LABEL).color(colors.label));
    }
}

/// Room for an option button `width` wide and `height` tall, filled as selected or not; draw its
/// content into the returned rect.
pub fn option_rect(ui: &mut Ui, colors: &Colors, selected: bool, size: Vec2) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if selected { colors.selected_bg } else { colors.surface_high };
    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), fill);
    (rect, response)
}

/// An option button with a text label.
pub fn text_button(ui: &mut Ui, colors: &Colors, label: &str, size: Vec2, selected: bool, tip: &str) -> bool {
    let (rect, response) = option_rect(ui, colors, selected, size);
    let response = response.on_hover_text(tip);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, body(13.0), color);
    response.clicked()
}

/// A square button showing an icon: highlighted while hovered and when `selected`; dimmed when
/// not `enabled`. Toolbar tools also fill the icon when selected and show their number key.
pub struct IconButton<'a> {
    glyph: Glyph,
    size: f32,
    selected: bool,
    enabled: bool,
    filled: bool,
    number: Option<char>,
    tip: &'a str,
}

impl<'a> IconButton<'a> {
    pub fn new(glyph: Glyph, size: f32, tip: &'a str) -> Self {
        Self { glyph, size, selected: false, enabled: true, filled: false, number: None, tip }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Fill the icon when selected (fillable tools, as on excalidraw.com).
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// The keyboard number shown in the corner.
    pub fn number(mut self, number: Option<char>) -> Self {
        self.number = number;
        self
    }

    /// Returns whether it was clicked (never while disabled).
    pub fn show(self, ui: &mut Ui, ctx: &Context, icons: &mut Icons, colors: &Colors) -> bool {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(self.size), Sense::click());
        let response = response.on_hover_text(self.tip);
        let radius = CornerRadius::same(RADIUS);
        if self.selected {
            ui.painter().rect_filled(rect, radius, colors.selected_bg);
        } else if response.hovered() && self.enabled {
            ui.painter().rect_filled(rect, radius, colors.surface_high);
        }
        let mut color = if self.selected { colors.selected_fg } else { colors.on_surface };
        if !self.enabled {
            color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70);
        }
        let texture = icons.get(ctx, self.glyph, self.selected && self.filled, color);
        let icon = icon_rect(ctx, rect.center());
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(texture.id(), icon, uv, Color32::WHITE);
        if let Some(n) = self.number {
            let ink = if self.selected { colors.selected_fg } else { colors.keybinding };
            ui.painter().text(rect.right_bottom() - vec2(4.0, 3.0), Align2::RIGHT_BOTTOM, n, body(10.0), ink);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(rect, radius, Stroke::new(2.0_f32, colors.selected_fg), StrokeKind::Inside);
        }
        response.clicked() && self.enabled
    }
}

/// Width of the rows of island menus.
pub const MENU_WIDTH: f32 = 220.0;
/// Where the label of a checked row starts, past its check mark.
const CHECK_INSET: f32 = 26.0;
/// `$oc-red-7` and `$oc-red-6`: a dangerous menu item's label, and its background while hovered
/// (`.context-menu-item.dangerous`).
const DANGER: Color32 = Color32::from_rgb(0xf0, 0x3e, 0x3e);
const DANGER_HOVER: Color32 = Color32::from_rgb(0xfa, 0x52, 0x52);

/// A row in an island menu: a label, and a shortcut on the right.
pub fn menu_row(ui: &mut Ui, colors: &Colors, label: &str, shortcut: &str) -> bool {
    menu_item(ui, colors, label, shortcut, false).clicked()
}

/// A row in an island menu; `danger` draws it red, like Excalidraw's Delete. Returns its response.
pub fn menu_item(ui: &mut Ui, colors: &Colors, label: &str, shortcut: &str, danger: bool) -> Response {
    menu_item_checked(ui, colors, label, shortcut, danger, false)
}

/// [`menu_item`] with a check mark before the label when `checked` (`.context-menu-item.checkmark`:
/// a ✓ in the row's left padding).
pub fn menu_item_checked(
    ui: &mut Ui,
    colors: &Colors,
    label: &str,
    shortcut: &str,
    danger: bool,
    checked: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(MENU_WIDTH, 32.0), Sense::click());
    let hovered = response.hovered();
    if hovered {
        let fill = if danger { DANGER_HOVER } else { colors.surface_high };
        ui.painter().rect_filled(rect, CornerRadius::same(super::RADIUS_SMALL), fill);
    }
    let ink = match (danger, hovered) {
        (true, true) => Color32::WHITE,
        (true, false) => DANGER,
        _ => colors.on_surface,
    };
    let painter = ui.painter();
    let label_x = if checked { CHECK_INSET } else { 8.0 };
    painter.text(rect.left_center() + vec2(label_x, 0.0), Align2::LEFT_CENTER, label, body(13.5), ink);
    if checked {
        // Drawn rather than typed: the UI font may not have U+2713.
        let c = rect.left_center() + vec2(8.0, 0.0);
        let tick = [c + vec2(0.0, 0.5), c + vec2(3.5, 4.0), c + vec2(10.0, -4.5)];
        painter.add(eframe::egui::Shape::line(tick.to_vec(), Stroke::new(1.6_f32, ink)));
    }
    if !shortcut.is_empty() {
        let key_ink = if danger && hovered { Color32::WHITE } else { colors.label };
        painter.text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, shortcut, body(12.0), key_ink);
    }
    response
}

/// A hairline between groups of menu rows.
pub fn menu_separator(ui: &mut Ui, colors: &Colors) {
    let (rect, _) = ui.allocate_exact_size(vec2(MENU_WIDTH, 9.0), Sense::hover());
    ui.painter().hline(rect.x_range().shrink(4.0), rect.center().y, Stroke::new(1.0_f32, colors.surface_high));
}

/// A small label floating over the canvas (Excalidraw's `.excalidraw-tooltip`): `text` centred
/// above `anchor`, at most `max_width` wide.
pub fn tooltip(ctx: &Context, id: eframe::egui::Id, anchor: Rect, text: &str) {
    eframe::egui::Area::new(id)
        .order(eframe::egui::Order::Tooltip)
        .fixed_pos(anchor.center_top() - vec2(0.0, 6.0))
        .pivot(Align2::CENTER_BOTTOM)
        .constrain(true)
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgb(0x1e, 0x1e, 0x1e))
                .corner_radius(CornerRadius::same(super::RADIUS_SMALL))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_max_width(320.0);
                    ui.label(RichText::new(text).size(12.5).color(Color32::WHITE));
                });
        });
}

/// `--color-primary`, light theme: the ring of a field being typed into on the canvas.
pub const PRIMARY: Color32 = Color32::from_rgb(0x69, 0x65, 0xdb);

/// A one-line field typed into on the canvas, over the text it edits (Excalidraw's frame name
/// `<input>`: the canvas colour behind it, an inset 1px primary ring, rounded corners). `at` is
/// where the text starts; the field reaches [`INLINE_PADDING`] around it. In the dark theme
/// (`dark`) the field is filtered like the canvas (`filter: THEME_FILTER`), with the dark theme's
/// primary colour for the ring. Returns the text box's response.
pub fn inline_text_field(
    ui: &mut Ui,
    id: eframe::egui::Id,
    text: &mut String,
    font: eframe::egui::FontId,
    ink: Color32,
    background: Color32,
    dark: bool,
) -> Response {
    let pad = INLINE_PADDING;
    let filtered = |c: Color32| crate::overlay::ink(c, dark);
    let (ink, ring) = (filtered(ink), filtered(Colors::new(dark).primary));
    let frame = Frame::new()
        .fill(filtered(background))
        .corner_radius(CornerRadius::same(RADIUS_INLINE))
        .inner_margin(Margin::same(pad as i8))
        .stroke(Stroke::new(1.0_f32, ring));
    frame
        .show(ui, |ui| {
            ui.visuals_mut().text_cursor.stroke.color = ink;
            ui.visuals_mut().selection.bg_fill = filtered(Color32::from_rgb(0xc5, 0xc1, 0xff));
            let width = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), font.clone(), ink).size().x) + font.size;
            ui.add(
                eframe::egui::TextEdit::singleline(text)
                    .id(id)
                    .font(font)
                    .text_color(ink)
                    .frame(false)
                    .margin(Margin::ZERO)
                    .desired_width(width),
            )
        })
        .inner
}

/// Controls for egui widgets inside an island (text fields, sliders) in the island's theme.
pub fn island_controls(ui: &mut Ui, colors: &Colors) {
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = colors.input;
    // Light: a stronger violet than `selected_bg` so the selected text shows; dark:
    // `--color-primary-light`.
    visuals.selection.bg_fill =
        if colors.dark { Color32::from_rgb(0x4f, 0x4d, 0x6f) } else { Color32::from_rgb(0xc5, 0xc1, 0xff) };
    visuals.selection.stroke.color = colors.selected_fg;
    visuals.text_cursor.stroke.color = colors.on_surface;
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.fg_stroke.color = colors.on_surface;
        widget.bg_fill = colors.input;
    }
}
