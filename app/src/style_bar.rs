//! The properties panel and the bottom bar, laid out like excalidraw.com (and Obsidian's Excalidraw).
//!
//! The panel edits the selection, or the defaults for the active tool when nothing is selected
//! (`currentItem*`). Those defaults live in the app config. Bar icons are Excalidraw's (MIT),
//! rasterised the same way as the toolbar.

use eframe::egui::{
    self, Align2, Area, Color32, Context, CornerRadius, FontId, Id, Order, Pos2, Rect, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Ui, vec2,
};
use excalidraw_edit::{ArrowType, Document, ItemStyle, PanelModel, Prop, StyleChange, StyleSubject, ZOrder};
use excalidraw_render::text::{
    CASCADIA, COMIC_SHANNS, EXCALIFONT, HELVETICA, LIBERATION_SANS, LILITA_ONE, NUNITO, VIRGIL,
};

use crate::icons::{Glyph, Icons};
use crate::tool::Tool;
use crate::ui::island::{self, Colors, IconButton, LABEL};

const GAP: f32 = 6.0;
const BTN: f32 = 36.0;
const MARGIN: f32 = 12.0;
/// The selected swatch's ring (`--color-primary-darkest`, light theme; `#beb9ff` in the dark one).
const RING: Color32 = Color32::from_rgb(0x4a, 0x47, 0xb5);
const RING_DARK: Color32 = Color32::from_rgb(0xbe, 0xb9, 0xff);

const STROKE_PICKS: [&str; 5] = ["#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00"];
const BACKGROUND_PICKS: [&str; 5] = ["transparent", "#ffc9c9", "#b2f2bb", "#a5d8ff", "#ffec99"];
const CANVAS_PICKS: [&str; 5] = ["#ffffff", "#f8f9fa", "#f5faff", "#fffce8", "#fdf8f6"];

/// Shade rows of the colour popover, from Excalidraw's `colors.ts` (open-color indexes 0, 2, 4, 6, 8).
const PALETTE: &[&[&str]] = &[
    &["transparent", "#ffffff", "#f8f9fa", "#dee2e6", "#adb5bd"],
    &["#495057", "#212529", "#1e1e1e", "#f8f1ee", "#eaddd7"],
    &["#d2bab0", "#a18072", "#846358", "#e3fafc", "#99e9f2"],
    &["#3bc9db", "#15aabf", "#0c8599", "#e7f5ff", "#a5d8ff"],
    &["#4dabf7", "#228be6", "#1971c2", "#f3f0ff", "#d0bfff"],
    &["#9775fa", "#7950f2", "#6741d9", "#f8f0fc", "#eebefa"],
    &["#da77f2", "#be4bdb", "#9c36b5", "#fff0f6", "#fcc2d7"],
    &["#f783ac", "#e64980", "#c2255c", "#ebfbee", "#b2f2bb"],
    &["#69db7c", "#40c057", "#2f9e44", "#e6fcf5", "#96f2d7"],
    &["#38d9a9", "#12b886", "#099268", "#fff9db", "#ffec99"],
    &["#ffd43b", "#fab005", "#f08c00", "#fff4e6", "#ffd8a8"],
    &["#ffa94d", "#fd7e14", "#e8590c", "#fff5f5", "#ffc9c9"],
    &["#ff8787", "#fa5252", "#e03131"],
];

const FONT_SIZES: [(&str, f64); 5] = [("XS", 12.0), ("S", 16.0), ("M", 20.0), ("L", 28.0), ("XL", 36.0)];
const MAIN_FONTS: [(i64, &str); 4] =
    [(EXCALIFONT, "Excalifont"), (NUNITO, "Nunito"), (COMIC_SHANNS, "Code"), (LILITA_ONE, "Bold")];
const MORE_FONTS: [(i64, &str); 4] =
    [(VIRGIL, "Virgil"), (HELVETICA, "Helvetica"), (CASCADIA, "Cascadia"), (LIBERATION_SANS, "Liberation Sans")];
const ARROWHEADS: &[(&str, &str)] = &[
    ("", "None"),
    ("arrow", "Arrow"),
    ("triangle", "Triangle"),
    ("triangle_outline", "Outline"),
    ("circle", "Circle"),
    ("circle_outline", "Circle outline"),
    ("diamond", "Diamond"),
    ("diamond_outline", "Diamond outline"),
    ("bar", "Bar"),
    ("crowfoot_one", "One"),
    ("crowfoot_many", "Many"),
    ("crowfoot_one_or_many", "One or many"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum PickerKind {
    Stroke,
    Background,
    Canvas,
}

/// What the bar asked the window to do.
#[derive(Default)]
pub struct Output {
    pub open: bool,
    pub recent: bool,
    pub export: bool,
    pub zoom_in: bool,
    pub zoom_out: bool,
    pub zoom_reset: bool,
    /// The creation defaults changed and should be written to the config.
    pub style_changed: bool,
}

pub struct StyleBar {
    icons: Icons,
    panel_open: bool,
    menu: bool,
    shortcuts: bool,
    picker: Option<PickerKind>,
    hex: String,
    /// `Some(true)` edits the start arrowhead.
    arrowheads: Option<bool>,
    /// The arrowhead button that opened the picker, to place the picker beside it.
    arrowhead_anchor: Rect,
    fonts: bool,
    /// A popup was opened by this frame's click, so that click must not close it.
    opened_popup: bool,
    /// Where the canvas starts (below the tab strip), and the toolbar's rect: the style panel
    /// grows up to whichever it would run into.
    pub canvas_top: f32,
    pub toolbar: Rect,
    /// The style panel's rect last frame, if it was showing (the toolbar keeps clear of it).
    pub panel_rect: Option<Rect>,
    /// The panel content's height last frame, to place the panel by its top edge.
    panel_content_h: Option<f32>,
}

impl Default for StyleBar {
    fn default() -> Self {
        Self {
            icons: Icons::default(),
            panel_open: true,
            menu: false,
            shortcuts: false,
            picker: None,
            hex: String::new(),
            arrowheads: None,
            arrowhead_anchor: Rect::NOTHING,
            fonts: false,
            opened_popup: false,
            canvas_top: 0.0,
            toolbar: Rect::NOTHING,
            panel_rect: None,
            panel_content_h: None,
        }
    }
}

impl StyleBar {
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &Context,
        colors: &Colors,
        doc: &mut Document,
        tool: Tool,
        editing_text: Option<&str>,
        zoom: f32,
        style: &mut ItemStyle,
    ) -> Output {
        let mut out = Output::default();
        self.opened_popup = false;
        let mut popups = Vec::new();

        let ids = style_ids(doc, editing_text);
        let styling = !ids.is_empty() || subject_of(tool).is_some();
        let model = if ids.is_empty() { subject_of(tool).map(|s| style.panel(s)) } else { Some(doc.style_of(&ids)) };

        let bar = self.bottom_bar(ctx, colors, doc, styling, zoom, &mut out);
        popups.push(bar);
        self.panel_rect = None;
        if styling
            && self.panel_open
            && let Some(model) = model.as_ref()
        {
            let panel = self.panel(ctx, colors, doc, &ids, style, model, bar, &mut out);
            self.panel_rect = Some(panel);
            popups.push(panel);
        }
        if self.menu {
            popups.push(self.menu_popup(ctx, colors, bar.left(), bar.top(), &mut out));
        }
        if let Some(kind) = self.picker {
            popups.push(self.picker_popup(ctx, colors, doc, &ids, style, kind, bar, &mut out));
        }
        if self.arrowheads.is_some() {
            popups.push(self.arrowhead_popup(ctx, colors, doc, &ids, style, bar, &mut out));
        }
        if self.fonts {
            popups.push(self.font_popup(ctx, colors, doc, &ids, style, bar, &mut out));
        }
        if self.shortcuts {
            popups.push(self.shortcuts_popup(ctx, colors));
        }

        if std::env::var_os("LWX_AUTOPILOT").is_some() {
            // Screenshot hooks. A press and release arrive in one frame, so `key_pressed` misses them.
            let keys: Vec<egui::Key> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, .. } => Some(*key),
                        _ => None,
                    })
                    .collect()
            });
            if keys.contains(&egui::Key::F2) {
                self.menu = true;
                self.opened_popup = true;
            }
            if keys.contains(&egui::Key::F3) {
                let current = style.stroke_color.clone();
                self.open_picker(PickerKind::Stroke, &current);
            }
            if keys.contains(&egui::Key::F4) {
                self.fonts = true;
                self.opened_popup = true;
            }
        }
        let clicked = ctx.input(|i| i.pointer.any_pressed());
        let inside = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| popups.iter().any(|r| r.contains(p)));
        if clicked && !self.opened_popup && !inside {
            self.close_popups();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close_popups();
        }
        out
    }

    fn close_popups(&mut self) {
        self.menu = false;
        self.picker = None;
        self.arrowheads = None;
        self.fonts = false;
        self.shortcuts = false;
    }

    fn open_picker(&mut self, kind: PickerKind, current: &str) {
        self.picker = Some(kind);
        self.hex = if current == "transparent" { String::new() } else { current.to_string() };
        self.opened_popup = true;
        self.menu = false;
    }

    fn bottom_bar(
        &mut self,
        ctx: &Context,
        colors: &Colors,
        doc: &mut Document,
        styling: bool,
        zoom: f32,
        out: &mut Output,
    ) -> Rect {
        let mut toggle_menu = false;
        let mut toggle_panel = false;
        let island = Area::new(Id::new("bottom-bar"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(MARGIN, -MARGIN))
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                    ui.horizontal(|ui| {
                        // A button whose menu or panel is open stays highlighted, so it's clear what
                        // belongs to what.
                        if IconButton::new(Glyph::Menu, BTN, "Menu").selected(self.menu).enabled(true).show(
                            ui,
                            ctx,
                            &mut self.icons,
                            colors,
                        ) {
                            toggle_menu = true;
                        }
                        if styling
                            && IconButton::new(Glyph::Palette, BTN, "Properties")
                                .selected(self.panel_open)
                                .enabled(true)
                                .show(ui, ctx, &mut self.icons, colors)
                        {
                            toggle_panel = true;
                        }
                        if IconButton::new(Glyph::Undo, BTN, &format!("Undo — {CMD}Z"))
                            .selected(false)
                            .enabled(doc.can_undo())
                            .show(ui, ctx, &mut self.icons, colors)
                        {
                            doc.undo();
                        }
                        if IconButton::new(Glyph::Redo, BTN, &format!("Redo — {CMD}{SHIFT}Z"))
                            .selected(false)
                            .enabled(doc.can_redo())
                            .show(ui, ctx, &mut self.icons, colors)
                        {
                            doc.redo();
                        }
                    });
                });
            });
        let bar = island.response.rect;
        let zoom_island = Area::new(Id::new("zoom-bar"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(bar.right() + 8.0, bar.top()))
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    ui.horizontal(|ui| {
                        if IconButton::new(Glyph::ZoomOut, BTN, &format!("Zoom out — {CMD}−"))
                            .selected(false)
                            .enabled(true)
                            .show(ui, ctx, &mut self.icons, colors)
                        {
                            out.zoom_out = true;
                        }
                        let label = format!("{}%", (zoom * 100.0).round() as i32);
                        if island::text_button(
                            ui,
                            colors,
                            &label,
                            vec2(58.0, BTN),
                            false,
                            &format!("Zoom to 100% — {CMD}1"),
                        ) {
                            out.zoom_reset = true;
                        }
                        if IconButton::new(Glyph::ZoomIn, BTN, &format!("Zoom in — {CMD}+"))
                            .selected(false)
                            .enabled(true)
                            .show(ui, ctx, &mut self.icons, colors)
                        {
                            out.zoom_in = true;
                        }
                    });
                });
            });
        // One menu at a time: the main menu and the properties panel replace each other.
        if toggle_menu {
            self.menu = !self.menu;
            self.opened_popup = true;
            if self.menu {
                self.close_panel_popups();
                self.panel_open = false;
            }
        }
        if toggle_panel {
            self.panel_open = !self.panel_open;
            if self.panel_open {
                self.menu = false;
                self.shortcuts = false;
            } else {
                self.close_panel_popups();
            }
        }
        bar.union(zoom_island.response.rect)
    }

    /// Closes the popups that hang off the properties panel (colour picker, arrowheads, fonts).
    fn close_panel_popups(&mut self) {
        self.picker = None;
        self.arrowheads = None;
        self.fonts = false;
    }

    #[allow(clippy::too_many_arguments)]
    fn panel(
        &mut self,
        ctx: &Context,
        colors: &Colors,
        doc: &mut Document,
        ids: &[String],
        style: &mut ItemStyle,
        model: &PanelModel,
        bar: Rect,
        out: &mut Output,
    ) -> Rect {
        // The panel grows up from the bottom bar to the toolbar if it's above the panel, else to
        // the top of the canvas.
        let under_toolbar = self.toolbar.is_positive() && self.toolbar.left() < bar.left() + PANEL_WIDTH + 12.0;
        let ceiling = if under_toolbar { self.toolbar.bottom() + 12.0 } else { self.canvas_top + 12.0 };
        // Placed by its top edge: pivoting an egui Area at its bottom lays it out with only the room
        // below the pivot on the first frame, so the scroll area came out short and stayed short.
        // The panel sits just above the bottom bar, as tall as its content (last frame), and scrolls
        // only when the window can't fit it.
        // The frame's inner margin and its outline, top and bottom.
        let pad = 2.0 * (f32::from(PAD_I8) + island::RING.width);
        let floor = bar.top() - 8.0;
        let room = (floor - ceiling - pad).max(120.0);
        let wanted = self.panel_content_h.unwrap_or(room).min(room);
        let top = floor - pad - wanted;
        let mut content_h = wanted;
        let mut picked_stroke = None;
        let mut picked_bg = None;
        let mut open_stroke = false;
        let mut open_bg = false;
        let mut change = None;
        let mut opacity = model.opacity.value().copied().unwrap_or(100.0);
        let mut opacity_changed = false;
        let mut opacity_done = false;
        let shown = Area::new(Id::new("style-panel"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(bar.left(), top))
            .show(ctx, |ui| {
                // An Area lays its content out within its own size from the frame before (400
                // points tall at first): without this, the scroll area could never grow past it.
                ui.set_max_height(wanted + pad);
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.set_max_width(PANEL_WIDTH);
                    ui.set_min_width(232.0);
                    ui.set_max_height(wanted);
                    content_h = ScrollArea::vertical()
                        .max_height(wanted)
                        .min_scrolled_height(wanted)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(GAP, 6.0);
                            color_section(
                                ui,
                                colors,
                                "Stroke",
                                &model.stroke_color,
                                &STROKE_PICKS,
                                &mut picked_stroke,
                                &mut open_stroke,
                            );
                            color_section(
                                ui,
                                colors,
                                "Background",
                                &model.background_color,
                                &BACKGROUND_PICKS,
                                &mut picked_bg,
                                &mut open_bg,
                            );
                            if !matches!(model.fill_style, Prop::Hidden) {
                                island::section_label(ui, colors, "Fill");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (value, tip) in
                                        [("hachure", "Hachure"), ("cross-hatch", "Cross-hatch"), ("solid", "Solid")]
                                    {
                                        let on = model.fill_style.value().is_some_and(|v| v == value);
                                        if fill_button(ui, colors, value, on, tip) {
                                            change = Some(StyleChange::FillStyle(value.to_string()));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.stroke_width, Prop::Hidden) {
                                island::section_label(ui, colors, "Stroke width");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for slot in 0..5 {
                                        let on = model.stroke_width.value() == Some(&slot);
                                        if stroke_width_button(ui, colors, slot, on) {
                                            change = Some(StyleChange::StrokeWidth(slot));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.stroke_style, Prop::Hidden) {
                                island::section_label(ui, colors, "Stroke style");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for style_name in ["solid", "dashed", "dotted"] {
                                        let on = model.stroke_style.value().is_some_and(|v| v == style_name);
                                        if dash_button(ui, colors, style_name, on) {
                                            change = Some(StyleChange::StrokeStyle(style_name.to_string()));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.roughness, Prop::Hidden) {
                                island::section_label(ui, colors, "Sloppiness");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (value, waves) in [(0.0, 0.0), (1.0, 1.0), (2.0, 2.2)] {
                                        let on = model.roughness.value().is_some_and(|v| (*v - value).abs() < 0.01);
                                        if wave_button(ui, colors, waves, on) {
                                            change = Some(StyleChange::Roughness(value));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.edges_round, Prop::Hidden) {
                                island::section_label(ui, colors, "Edges");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (round, glyph, tip) in
                                        [(false, Glyph::EdgeSharp, "Sharp"), (true, Glyph::EdgeRound, "Round")]
                                    {
                                        let on = model.edges_round.value() == Some(&round);
                                        if IconButton::new(glyph, BTN, tip).selected(on).enabled(true).show(
                                            ui,
                                            ctx,
                                            &mut self.icons,
                                            colors,
                                        ) {
                                            change = Some(StyleChange::EdgesRound(round));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.arrow_type, Prop::Hidden) {
                                island::section_label(ui, colors, "Arrow type");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (kind, label) in [
                                        (ArrowType::Sharp, "Sharp"),
                                        (ArrowType::Round, "Curved"),
                                        (ArrowType::Elbow, "Elbow"),
                                    ] {
                                        let on = model.arrow_type.value() == Some(&kind);
                                        if arrow_type_button(ui, colors, kind, on, label) {
                                            change = Some(StyleChange::ArrowType(kind));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.start_arrowhead, Prop::Hidden) {
                                island::section_label(ui, colors, "Arrowheads");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    let start = model.start_arrowhead.value().and_then(|v| v.as_deref()).unwrap_or("");
                                    let end = model.end_arrowhead.value().and_then(|v| v.as_deref()).unwrap_or("");
                                    for (is_start, head, tip) in
                                        [(true, start, "Start arrowhead"), (false, end, "End arrowhead")]
                                    {
                                        let open = self.arrowheads == Some(is_start);
                                        let (clicked, rect) = arrowhead_button(ui, colors, head, is_start, open, tip);
                                        if clicked {
                                            self.arrowheads = if open { None } else { Some(is_start) };
                                            self.arrowhead_anchor = rect;
                                            self.opened_popup = true;
                                        }
                                    }
                                });
                            }
                            if !matches!(model.font_family, Prop::Hidden) {
                                island::section_label(ui, colors, "Font family");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    let current = model.font_family.value().copied();
                                    for (family, label) in MAIN_FONTS {
                                        let on = current == Some(family);
                                        let face = match family {
                                            EXCALIFONT => "Aa",
                                            COMIC_SHANNS => "</>",
                                            LILITA_ONE => "B",
                                            _ => "A",
                                        };
                                        if island::text_button(ui, colors, face, vec2(BTN, BTN), on, label) {
                                            change = Some(StyleChange::FontFamily(family));
                                        }
                                    }
                                    let extra = current.is_some_and(|f| !MAIN_FONTS.iter().any(|(id, _)| *id == f));
                                    if island::text_button(ui, colors, "A", vec2(BTN, BTN), extra, "More fonts") {
                                        self.fonts = !self.fonts;
                                        self.opened_popup = true;
                                    }
                                });
                            }
                            if !matches!(model.font_size, Prop::Hidden) {
                                island::section_label(ui, colors, "Font size");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (label, size) in FONT_SIZES {
                                        let on = model.font_size.value().is_some_and(|v| (*v - size).abs() < 0.01);
                                        if island::text_button(ui, colors, label, vec2(BTN, BTN), on, label) {
                                            change = Some(StyleChange::FontSize(size));
                                        }
                                    }
                                });
                            }
                            align_row(
                                ui,
                                colors,
                                "Text align",
                                &model.text_align,
                                &[("left", "Left"), ("center", "Center"), ("right", "Right")],
                                |v| {
                                    change = Some(StyleChange::TextAlign(v.to_string()));
                                },
                            );
                            align_row(
                                ui,
                                colors,
                                "",
                                &model.vertical_align,
                                &[("top", "Top"), ("middle", "Middle"), ("bottom", "Bottom")],
                                |v| {
                                    change = Some(StyleChange::VerticalAlign(v.to_string()));
                                },
                            );
                            if !matches!(model.opacity, Prop::Hidden) {
                                let (changed, done) = opacity_slider(ui, colors, &mut opacity);
                                opacity_changed |= changed;
                                opacity_done |= done;
                            }
                            if model.layers {
                                island::section_label(ui, colors, "Layers");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    let buttons = [
                                        (Glyph::LayerBack, ZOrder::SendToBack, "Send to back"),
                                        (Glyph::LayerBackward, ZOrder::SendBackward, "Send backward"),
                                        (Glyph::LayerForward, ZOrder::BringForward, "Bring forward"),
                                        (Glyph::LayerFront, ZOrder::BringToFront, "Bring to front"),
                                    ];
                                    for (glyph, order, tip) in buttons {
                                        if IconButton::new(glyph, BTN, tip).selected(false).enabled(true).show(
                                            ui,
                                            ctx,
                                            &mut self.icons,
                                            colors,
                                        ) {
                                            doc.change_z_order(order);
                                        }
                                    }
                                });
                            }
                            if !doc.selection().is_empty() {
                                island::section_label(ui, colors, "Actions");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    let duplicate = format!("Duplicate — {CMD}D");
                                    if IconButton::new(Glyph::Duplicate, BTN, &duplicate).show(
                                        ui,
                                        ctx,
                                        &mut self.icons,
                                        colors,
                                    ) {
                                        doc.duplicate_selection();
                                    }
                                    if IconButton::new(Glyph::Trash, BTN, "Delete — ⌫").show(
                                        ui,
                                        ctx,
                                        &mut self.icons,
                                        colors,
                                    ) {
                                        doc.delete_selection();
                                    }
                                });
                            }
                        })
                        .content_size
                        .y;
                });
            });
        if self.panel_content_h != Some(content_h) {
            // The content changed height (another kind of element selected): place it again.
            self.panel_content_h = Some(content_h);
            ctx.request_repaint();
        }
        if let Some(color) = picked_stroke {
            change = Some(StyleChange::StrokeColor(color));
        }
        if let Some(color) = picked_bg {
            change = Some(StyleChange::BackgroundColor(color));
        }
        if open_stroke {
            let current = model.stroke_color.value().map(String::as_str).unwrap_or("#1e1e1e");
            self.open_picker(PickerKind::Stroke, current);
        }
        if open_bg {
            let current = model.background_color.value().map(String::as_str).unwrap_or("transparent");
            self.open_picker(PickerKind::Background, current);
        }
        if opacity_changed {
            apply(doc, ids, style, StyleChange::Opacity(opacity));
        }
        if let Some(change) = change {
            apply(doc, ids, style, change);
            out.style_changed = true;
        }
        if opacity_done {
            doc.commit();
            out.style_changed = true;
        }
        shown.response.rect
    }

    fn menu_popup(&mut self, ctx: &Context, colors: &Colors, x: f32, y: f32, out: &mut Output) -> Rect {
        let cmd = if cfg!(target_os = "macos") { "\u{2318}" } else { "Ctrl+" };
        let shown = Area::new(Id::new("main-menu"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(x, y - 8.0))
            .pivot(Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.set_min_width(220.0);
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if island::menu_row(ui, colors, "Open…", &format!("{cmd}O")) {
                        out.open = true;
                        self.menu = false;
                    }
                    if island::menu_row(ui, colors, "Recent files", &format!("{cmd}K")) {
                        out.recent = true;
                        self.menu = false;
                    }
                    if island::menu_row(ui, colors, "Export image…", &format!("{cmd}Shift+E")) {
                        out.export = true;
                        self.menu = false;
                    }
                    if island::menu_row(ui, colors, "Canvas background", "") {
                        self.open_picker(PickerKind::Canvas, "#ffffff");
                    }
                    if island::menu_row(ui, colors, "Keyboard shortcuts", "") {
                        self.shortcuts = true;
                        self.menu = false;
                        self.opened_popup = true;
                    }
                });
            });
        shown.response.rect
    }

    #[allow(clippy::too_many_arguments)]
    fn picker_popup(
        &mut self,
        ctx: &Context,
        colors: &Colors,
        doc: &mut Document,
        ids: &[String],
        style: &mut ItemStyle,
        kind: PickerKind,
        bar: Rect,
        out: &mut Output,
    ) -> Rect {
        let mut chosen = None;
        let shown = Area::new(Id::new("color-picker"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(bar.left() + 260.0, bar.top() - 8.0))
            .pivot(Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.set_width(196.0);
                    let title = match kind {
                        PickerKind::Stroke => "Stroke",
                        PickerKind::Background => "Background",
                        PickerKind::Canvas => "Canvas background",
                    };
                    island::section_label(ui, colors, title);
                    if kind == PickerKind::Canvas {
                        swatch_row(ui, colors, &CANVAS_PICKS, "", &mut chosen);
                    }
                    ui.add_space(4.0);
                    for row in PALETTE {
                        swatch_row(ui, colors, row, "", &mut chosen);
                    }
                    ui.add_space(6.0);
                    island::island_controls(ui, colors);
                    let response =
                        ui.add(TextEdit::singleline(&mut self.hex).hint_text("#rrggbb").desired_width(160.0));
                    if response.changed()
                        && let Some(color) = parse_hex(&self.hex)
                    {
                        chosen = Some(color);
                    }
                });
            });
        if let Some(color) = chosen {
            match kind {
                PickerKind::Canvas => {
                    doc.set_view_background(&color);
                }
                PickerKind::Stroke => apply(doc, ids, style, StyleChange::StrokeColor(color)),
                PickerKind::Background => apply(doc, ids, style, StyleChange::BackgroundColor(color)),
            }
            out.style_changed = true;
        }
        shown.response.rect
    }

    #[allow(clippy::too_many_arguments)]
    fn arrowhead_popup(
        &mut self,
        ctx: &Context,
        colors: &Colors,
        doc: &mut Document,
        ids: &[String],
        style: &mut ItemStyle,
        bar: Rect,
        out: &mut Output,
    ) -> Rect {
        let start = self.arrowheads == Some(true);
        let mut chosen: Option<Option<String>> = None;
        let model = if ids.is_empty() { None } else { Some(doc.style_of(ids)) };
        let current = match (&model, start) {
            (Some(m), true) => m.start_arrowhead.value().cloned(),
            (Some(m), false) => m.end_arrowhead.value().cloned(),
            (None, true) => Some(style.start_arrowhead.clone()),
            (None, false) => Some(style.end_arrowhead.clone()),
        };
        let current = current.map(|v| v.unwrap_or_default());
        // Beside the panel, level with the button that opened it.
        // Over the panel, just under the button that opened it, as on excalidraw.com.
        let (left, top) = if self.arrowhead_anchor.is_finite() {
            (self.arrowhead_anchor.left() - f32::from(PAD_I8), self.arrowhead_anchor.bottom() + 4.0)
        } else {
            (bar.left(), bar.top())
        };
        let shown = Area::new(Id::new("arrowhead-menu"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(left, top))
            .constrain(true)
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                    for row in ARROWHEADS.chunks(4) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                            for (value, label) in row {
                                let on = current.as_deref() == Some(*value);
                                if arrowhead_cell(ui, colors, value, start, on, label) {
                                    chosen = Some((!value.is_empty()).then(|| (*value).to_string()));
                                }
                            }
                        });
                    }
                });
            });
        // Above the panel, even after the panel was clicked (which raises it).
        ctx.move_to_top(shown.response.layer_id);
        if let Some(head) = chosen {
            let change = if start { StyleChange::StartArrowhead(head) } else { StyleChange::EndArrowhead(head) };
            apply(doc, ids, style, change);
            out.style_changed = true;
            self.arrowheads = None;
        }
        shown.response.rect
    }

    #[allow(clippy::too_many_arguments)]
    fn font_popup(
        &mut self,
        ctx: &Context,
        colors: &Colors,
        doc: &mut Document,
        ids: &[String],
        style: &mut ItemStyle,
        bar: Rect,
        out: &mut Output,
    ) -> Rect {
        let mut chosen = None;
        let shown = Area::new(Id::new("font-menu"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(bar.left() + 260.0, bar.top() - 8.0))
            .pivot(Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    island::section_label(ui, colors, "Font");
                    for (family, label) in MAIN_FONTS.into_iter().chain(MORE_FONTS) {
                        if island::menu_row(ui, colors, label, "") {
                            chosen = Some(family);
                        }
                    }
                });
            });
        if let Some(family) = chosen {
            apply(doc, ids, style, StyleChange::FontFamily(family));
            out.style_changed = true;
            self.fonts = false;
        }
        shown.response.rect
    }

    fn shortcuts_popup(&mut self, ctx: &Context, colors: &Colors) -> Rect {
        let cmd = if cfg!(target_os = "macos") { "\u{2318}" } else { "Ctrl+" };
        let lines = [
            (format!("{cmd}N"), "New drawing"),
            (format!("{cmd}O"), "Open"),
            (format!("{cmd}K"), "Add or edit the selected element's link, else recent files"),
            (format!("{cmd}W"), "Close tab"),
            ("Ctrl+Tab".into(), "Next tab (Shift for previous)"),
            (format!("{cmd}+ / {cmd}−"), "Zoom in / out"),
            (format!("{cmd}0"), "Zoom to fit"),
            (format!("{cmd}1 \u{2026} {cmd}9"), "Go to tab (9 is the last)"),
            ("Space+drag".into(), "Pan"),
            (format!("{cmd}Shift+E"), "Export image"),
            (format!("{cmd}Z"), "Undo"),
            (format!("{cmd}Shift+Z"), "Redo"),
            (format!("{cmd}C / {cmd}X / {cmd}V"), "Copy, cut, paste (images too)"),
            (format!("{cmd}Shift+V"), "Paste text as one element"),
            (format!("{cmd}D"), "Duplicate"),
            (format!("{cmd}G / {cmd}Shift+G"), "Group, ungroup"),
            (format!("{cmd}Shift+L"), "Lock or unlock (right-click a locked element to unlock it)"),
            ("Right-click".into(), "Menu of what can be done with the selection or the canvas"),
            ("Double-click".into(), "Select inside a group, rename a frame"),
            (format!("{cmd}A"), "Select all"),
            ("Delete".into(), "Delete"),
            ("V 1 / R 2 / D 3 / O 4".into(), "Select, rectangle, diamond, ellipse"),
            ("A 5 / L 6 / P 7 / T 8 / E 0".into(), "Arrow, line, draw, text, eraser"),
            ("9".into(), "Insert image"),
            ("F".into(), "Frame"),
            ("H".into(), "Hand"),
            ("Q".into(), "Keep the tool selected"),
            ("Enter".into(), "Edit the selected element's text"),
            ("Esc".into(), "Deselect, or leave text editing"),
            ("Arrows".into(), "Nudge, or pan when nothing is selected"),
            ("Shift+drag".into(), "Keep the aspect ratio"),
            ("Alt+drag".into(), "Resize from the centre, or duplicate"),
        ];
        Area::new(Id::new("shortcuts"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                island::frame(colors, PAD_I8).show(ui, |ui| {
                    ui.set_min_width(360.0);
                    island::section_label(ui, colors, "Keyboard shortcuts");
                    ui.add_space(4.0);
                    for (keys, action) in &lines {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(keys).size(12.5).strong().color(colors.on_surface));
                            ui.label(RichText::new(*action).size(12.5).color(colors.label));
                        });
                    }
                });
            })
            .response
            .rect
    }
}

fn style_ids(doc: &Document, editing_text: Option<&str>) -> Vec<String> {
    let mut ids: Vec<String> = doc.selection().to_vec();
    if ids.is_empty()
        && let Some(id) = editing_text
    {
        ids.push(id.to_string());
    }
    ids
}

fn subject_of(tool: Tool) -> Option<StyleSubject> {
    Some(match tool {
        Tool::Rectangle => StyleSubject::Rectangle,
        Tool::Diamond => StyleSubject::Diamond,
        Tool::Ellipse => StyleSubject::Ellipse,
        Tool::Arrow => StyleSubject::Arrow,
        Tool::Line => StyleSubject::Line,
        Tool::Freedraw => StyleSubject::Freedraw,
        Tool::Text => StyleSubject::Text,
        _ => return None,
    })
}

fn apply(doc: &mut Document, ids: &[String], style: &mut ItemStyle, change: StyleChange) {
    style.apply(&change);
    doc.set_creation_style(style.clone());
    if !ids.is_empty() {
        doc.apply_style(ids, change);
    }
}

/// An option button showing a short arrow with `head` on it: on the left end for a start
/// arrowhead, the right end otherwise. Returns whether it was clicked, and its rect.
fn arrowhead_button(ui: &mut Ui, colors: &Colors, head: &str, start: bool, selected: bool, tip: &str) -> (bool, Rect) {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let response = response.on_hover_text(tip);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let bg = if selected { colors.selected_bg } else { colors.surface_high };
    paint_arrowhead(ui.painter(), rect, head, start, color, bg);
    (response.clicked(), rect)
}

/// A cell in the arrowhead picker: no background until hovered or selected, so the picker reads
/// as a menu over the panel rather than more panel buttons.
fn arrowhead_cell(ui: &mut Ui, colors: &Colors, head: &str, start: bool, selected: bool, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(BTN, BTN), Sense::click());
    let response = response.on_hover_text(tip);
    let bg = if selected {
        colors.selected_bg
    } else if response.hovered() {
        colors.surface_high
    } else {
        colors.island
    };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::ui::RADIUS), bg);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    paint_arrowhead(ui.painter(), rect, head, start, color, bg);
    response.clicked()
}

/// An option button showing the arrow type: a straight, a curved or an elbow arrow.
fn arrow_type_button(ui: &mut Ui, colors: &Colors, kind: ArrowType, selected: bool, tip: &str) -> bool {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let response = response.on_hover_text(tip);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let stroke = Stroke::new(1.5_f32, color);
    let painter = ui.painter();
    let c = rect.center();
    let (tip_pos, dir) = match kind {
        ArrowType::Sharp => {
            let (a, b) = (c + vec2(-7.0, 7.0), c + vec2(7.0, -7.0));
            painter.line_segment([a, b], stroke);
            (b, (b - a).normalized())
        }
        ArrowType::Round => {
            let (a, ctrl, b) = (c + vec2(-7.0, 8.0), c + vec2(-7.0, -7.0), c + vec2(8.0, -6.0));
            let points: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    let u = 1.0 - t;
                    (a.to_vec2() * u * u + ctrl.to_vec2() * 2.0 * u * t + b.to_vec2() * t * t).to_pos2()
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
            (b, (b - ctrl).normalized())
        }
        ArrowType::Elbow => {
            let points = vec![c + vec2(-8.0, 7.0), c + vec2(-1.0, 7.0), c + vec2(-1.0, -6.0), c + vec2(8.0, -6.0)];
            let b = points[3];
            painter.add(egui::Shape::line(points, stroke));
            (b, vec2(1.0, 0.0))
        }
    };
    let side = vec2(-dir.y, dir.x);
    for s in [-1.0, 1.0] {
        painter.line_segment([tip_pos, tip_pos - dir * 5.0 + side * s * 3.5], stroke);
    }
    response.clicked()
}

/// Excalidraw's arrowhead icons: a horizontal shaft with the head at one end. `bg` fills the
/// outline heads.
fn paint_arrowhead(painter: &egui::Painter, rect: Rect, head: &str, start: bool, color: Color32, bg: Color32) {
    let dir = if start { -1.0 } else { 1.0 };
    let cy = rect.center().y;
    let tip_x = rect.center().x + dir * 11.0;
    let tail_x = rect.center().x - dir * 11.0;
    // A point `back` from the tip along the shaft, `dy` off it.
    let at = |back: f32, dy: f32| Pos2::new(tip_x - dir * back, cy + dy);
    let stroke = Stroke::new(1.5_f32, color);
    // How far back from the tip the shaft stops, so filled and outline heads sit on its end.
    let shaft_end = match head {
        "triangle" | "triangle_outline" => 8.0,
        "circle" | "circle_outline" => 7.0,
        "diamond" | "diamond_outline" => 11.0,
        _ => 0.0,
    };
    painter.line_segment([Pos2::new(tail_x, cy), at(shaft_end, 0.0)], stroke);
    let shape = |points: Vec<Pos2>, filled: bool| {
        let fill = if filled { color } else { bg };
        painter.add(egui::Shape::convex_polygon(points, fill, stroke));
    };
    match head {
        "arrow" => {
            painter.line_segment([at(7.0, -4.5), at(0.0, 0.0)], stroke);
            painter.line_segment([at(7.0, 4.5), at(0.0, 0.0)], stroke);
        }
        "triangle" | "triangle_outline" => {
            shape(vec![at(0.0, 0.0), at(8.0, -4.5), at(8.0, 4.5)], head == "triangle");
        }
        "circle" | "circle_outline" => {
            let fill = if head == "circle" { color } else { bg };
            painter.circle(at(3.5, 0.0), 3.5, fill, stroke);
        }
        "diamond" | "diamond_outline" => {
            shape(vec![at(0.0, 0.0), at(5.5, -4.0), at(11.0, 0.0), at(5.5, 4.0)], head == "diamond");
        }
        "bar" => {
            painter.line_segment([at(0.0, -5.0), at(0.0, 5.0)], stroke);
        }
        "crowfoot_one" => {
            painter.line_segment([at(4.0, -5.0), at(4.0, 5.0)], stroke);
        }
        "crowfoot_many" | "crowfoot_one_or_many" => {
            painter.line_segment([at(7.0, 0.0), at(0.0, -5.0)], stroke);
            painter.line_segment([at(7.0, 0.0), at(0.0, 5.0)], stroke);
            if head == "crowfoot_one_or_many" {
                painter.line_segment([at(9.0, -5.0), at(9.0, 5.0)], stroke);
            }
        }
        _ => {}
    }
}

const PAD_I8: i8 = 10;
/// How the command and shift keys are written in tooltips on this platform.
const CMD: &str = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
const SHIFT: &str = if cfg!(target_os = "macos") { "⇧" } else { "Shift+" };
const PANEL_WIDTH: f32 = 248.0;

/// "Opacity" with its value on the right, and a slider under it: a filled track and a round
/// thumb, like Excalidraw's range input. Returns whether the value changed, and whether the
/// gesture finished (to commit one undo step).
fn opacity_slider(ui: &mut Ui, colors: &Colors, value: &mut f64) -> (bool, bool) {
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(vec2(width, LABEL + 4.0), Sense::hover());
    let painter = ui.painter();
    painter.text(header.left_center(), Align2::LEFT_CENTER, "Opacity", FontId::proportional(LABEL), colors.label);
    let shown = format!("{:.0}", value.round());
    painter.text(header.right_center(), Align2::RIGHT_CENTER, shown, FontId::proportional(LABEL), colors.on_surface);

    const THUMB: f32 = 7.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 2.0 * THUMB + 4.0), Sense::click_and_drag());
    let track = Rect::from_min_max(
        egui::pos2(rect.left() + THUMB, rect.center().y - 2.0),
        egui::pos2(rect.right() - THUMB, rect.center().y + 2.0),
    );
    let mut changed = false;
    if let Some(p) = response.interact_pointer_pos()
        && (response.dragged() || response.clicked() || response.drag_started())
    {
        let new = f64::from((((p.x - track.left()) / track.width()).clamp(0.0, 1.0) * 100.0).round());
        if new != *value {
            *value = new;
            changed = true;
        }
    }
    let x = track.left() + track.width() * (*value as f32 / 100.0);
    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(2), colors.surface_high);
    let filled = Rect::from_min_max(track.min, egui::pos2(x, track.max.y));
    painter.rect_filled(filled, CornerRadius::same(2), colors.primary);
    let thumb = egui::pos2(x, rect.center().y);
    let grow = if response.hovered() || response.dragged() { 1.0 } else { 0.0 };
    painter.circle(thumb, THUMB + grow, colors.island, Stroke::new(1.5_f32, colors.primary));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    (changed, response.drag_stopped() || response.clicked())
}

fn color_section(
    ui: &mut Ui,
    colors: &Colors,
    title: &str,
    prop: &Prop<String>,
    picks: &[&str],
    picked: &mut Option<String>,
    open: &mut bool,
) {
    if matches!(prop, Prop::Hidden) {
        return;
    }
    island::section_label(ui, colors, title);
    let current = prop.value().map(String::as_str).unwrap_or("");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        for color in picks {
            let on = !current.is_empty() && colors_equal(current, color);
            if swatch(ui, colors, color, on) {
                *picked = Some((*color).to_string());
            }
        }
        let custom = !current.is_empty() && !picks.iter().any(|c| colors_equal(current, c));
        let shown = if current.is_empty() { "#ffffff" } else { current };
        if swatch(ui, colors, shown, custom) {
            *open = true;
        }
    });
}

fn swatch_row(ui: &mut Ui, theme: &Colors, colors: &[&str], current: &str, chosen: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for color in colors {
            if swatch(ui, theme, color, colors_equal(current, color)) {
                *chosen = Some((*color).to_string());
            }
        }
    });
}

/// A colour swatch. In the dark theme it shows the colour as the dark canvas will (Excalidraw's
/// `.color-picker__button` has `filter: var(--theme-filter)`).
fn swatch(ui: &mut Ui, colors: &Colors, color: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(square(26.0), Sense::click());
    let painter = ui.painter();
    if is_clear(color) {
        checker(painter, colors, rect);
    } else if let Some(paint) = parse_color32(color) {
        painter.rect_filled(rect, CornerRadius::same(6), colors.canvas(paint));
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, Color32::from_black_alpha(30)),
        egui::StrokeKind::Inside,
    );
    if selected {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, if colors.dark { RING_DARK } else { RING }),
            egui::StrokeKind::Outside,
        );
    }
    response.clicked()
}

fn checker(painter: &egui::Painter, colors: &Colors, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(6), colors.canvas(Color32::from_rgb(0xf1, 0xf0, 0xff)));
    let cell = rect.width() / 4.0;
    for y in 0..4 {
        for x in 0..4 {
            if (x + y) % 2 == 0 {
                let r = Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell));
                painter.rect_filled(r, 0.0, colors.canvas(Color32::WHITE));
            }
        }
    }
}

fn align_row(
    ui: &mut Ui,
    colors: &Colors,
    title: &str,
    prop: &Prop<String>,
    options: &[(&str, &str)],
    mut on: impl FnMut(&str),
) {
    if matches!(prop, Prop::Hidden) {
        return;
    }
    island::section_label(ui, colors, title);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
        for (value, label) in options {
            let selected = prop.value().is_some_and(|v| v == value);
            if align_button(ui, colors, value, selected, label) {
                on(value);
            }
        }
    });
}

/// Three bars, packed left, centre or right (or top to bottom), like Excalidraw's align icons.
fn align_button(ui: &mut Ui, colors: &Colors, value: &str, selected: bool, tip: &str) -> bool {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let response = response.on_hover_text(tip);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let vertical = matches!(value, "top" | "middle" | "bottom");
    let lengths = [16.0_f32, 10.0, 13.0];
    let painter = ui.painter();
    for (i, len) in lengths.into_iter().enumerate() {
        let t = i as f32;
        if vertical {
            let y = match value {
                "bottom" => rect.bottom() - 8.0 - t * 5.0,
                "middle" => rect.center().y + (t - 1.0) * 5.0,
                _ => rect.top() + 8.0 + t * 5.0,
            };
            let x0 = rect.center().x - len / 2.0;
            painter.line_segment([Pos2::new(x0, y), Pos2::new(x0 + len, y)], Stroke::new(1.6_f32, color));
        } else {
            let y = rect.center().y + (t - 1.0) * 5.0;
            let x0 = match value {
                "right" => rect.right() - 8.0 - len,
                "center" => rect.center().x - len / 2.0,
                _ => rect.left() + 8.0,
            };
            painter.line_segment([Pos2::new(x0, y), Pos2::new(x0 + len, y)], Stroke::new(1.6_f32, color));
        }
    }
    response.clicked()
}

fn stroke_width_button(ui: &mut Ui, colors: &Colors, slot: usize, selected: bool) -> bool {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let width = [1.0_f32, 1.6, 2.4, 3.6, 5.2][slot];
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let y = rect.center().y;
    ui.painter()
        .line_segment([Pos2::new(rect.left() + 8.0, y), Pos2::new(rect.right() - 8.0, y)], Stroke::new(width, color));
    response.clicked()
}

/// A square swatch filled the way the fill style fills: diagonal lines, crossed lines, or solid.
fn fill_button(ui: &mut Ui, colors: &Colors, style: &str, selected: bool, tip: &str) -> bool {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let response = response.on_hover_text(tip);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let ppp = ui.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let c = Pos2::new(snap(rect.center().x), snap(rect.center().y));
    let square = Rect::from_center_size(c, square(14.0));
    let painter = ui.painter();
    let stroke = Stroke::new(1.25_f32, color);
    match style {
        "solid" => {
            painter.rect_filled(square, CornerRadius::same(3), color);
        }
        _ => {
            let clip = painter.with_clip_rect(square.shrink(0.5));
            let mut lines = vec![-1.0_f32];
            if style == "cross-hatch" {
                lines.push(1.0);
            }
            for dir in lines {
                for k in [-8.0_f32, -4.0, 0.0, 4.0, 8.0] {
                    let (a, b) = if dir < 0.0 {
                        (Pos2::new(square.left() + k, square.bottom()), Pos2::new(square.right() + k, square.top()))
                    } else {
                        (Pos2::new(square.left() + k, square.top()), Pos2::new(square.right() + k, square.bottom()))
                    };
                    clip.line_segment([a, b], Stroke::new(1.0_f32, color));
                }
            }
        }
    }
    painter.rect_stroke(square, CornerRadius::same(3), stroke, egui::StrokeKind::Inside);
    response.clicked()
}

fn dash_button(ui: &mut Ui, colors: &Colors, style: &str, selected: bool) -> bool {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let y = rect.center().y;
    let painter = ui.painter();
    match style {
        "dashed" => {
            for (a, b) in [(8.0, 16.0), (20.0, 28.0)] {
                painter.line_segment(
                    [Pos2::new(rect.left() + a, y), Pos2::new(rect.left() + b, y)],
                    Stroke::new(2.0_f32, color),
                );
            }
        }
        "dotted" => {
            for x in [10.0, 18.0, 26.0] {
                painter.circle_filled(Pos2::new(rect.left() + x, y), 1.6_f32, color);
            }
        }
        _ => {
            painter.line_segment(
                [Pos2::new(rect.left() + 8.0, y), Pos2::new(rect.right() - 8.0, y)],
                Stroke::new(2.0_f32, color),
            );
        }
    }
    response.clicked()
}

fn wave_button(ui: &mut Ui, colors: &Colors, amplitude: f32, selected: bool) -> bool {
    let (rect, response) = island::option_rect(ui, colors, selected, vec2(BTN, BTN));
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let painter = ui.painter();
    let left = rect.left() + 7.0;
    let right = rect.right() - 7.0;
    let mid = rect.center().y;
    let mut points = Vec::new();
    let steps = 12;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = left + (right - left) * t;
        let y = mid + (t * std::f32::consts::TAU * 1.5).sin() * amplitude;
        points.push(Pos2::new(x, y));
    }
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(1.4_f32, color));
    }
    response.clicked()
}

fn square(v: f32) -> egui::Vec2 {
    vec2(v, v)
}

fn is_clear(color: &str) -> bool {
    let c = color.trim().to_ascii_lowercase();
    c.is_empty() || c == "transparent"
}

fn colors_equal(a: &str, b: &str) -> bool {
    if is_clear(a) && is_clear(b) {
        return true;
    }
    a.eq_ignore_ascii_case(b)
}

fn parse_hex(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('#');
    let expanded: String = if text.len() == 3 { text.chars().flat_map(|c| [c, c]).collect() } else { text.to_string() };
    if expanded.len() == 6 && expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", expanded.to_ascii_lowercase()))
    } else {
        None
    }
}

fn parse_color32(color: &str) -> Option<Color32> {
    let hex = parse_hex(color)?;
    let bytes = u32::from_str_radix(&hex[1..], 16).ok()?;
    Some(Color32::from_rgb((bytes >> 16) as u8, (bytes >> 8) as u8, bytes as u8))
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    /// Runs the style bar for a few frames in a window `height` tall, with a selected rectangle (so
    /// the panel has every section, Layers included), and returns the panel's rect, its content
    /// height and the bottom bar's top.
    fn panel_in(height: f32) -> (Rect, f32, f32) {
        let ctx = Context::default();
        let mut bar = StyleBar::default();
        let mut doc = Document::load_str(
            r##"{"elements":[{"id":"a","type":"rectangle","x":0,"y":0,"width":100,"height":50,"angle":0,
            "strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
            "strokeStyle":"solid","roughness":1,"opacity":100,"roundness":{"type":3},"seed":1}]}"##,
        )
        .unwrap();
        doc.select_all();
        let mut style = ItemStyle::default();
        let colors = Colors::new(false);
        let mut bottom_bar = f32::NAN;
        for _ in 0..4 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, height))),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                bar.canvas_top = 30.0;
                bar.show(ctx, &colors, &mut doc, Tool::Selection, None, 1.0, &mut style);
                bottom_bar = ctx.memory(|m| m.area_rect(Id::new("bottom-bar"))).map_or(f32::NAN, |r| r.top());
            });
        }
        (bar.panel_rect.expect("the panel shows"), bar.panel_content_h.unwrap(), bottom_bar)
    }

    #[test]
    fn the_panel_fits_its_content_just_above_the_bottom_bar_when_there_is_room() {
        let (panel, content, bottom_bar) = panel_in(1000.0);
        assert!(content > 400.0, "the content is taller than egui's default area ({content})");
        let pad = 2.0 * (f32::from(PAD_I8) + island::RING.width);
        assert!((panel.height() - (content + pad)).abs() < 1.5, "no scrolling: {panel:?} for {content}");
        assert!((bottom_bar - 8.0 - panel.bottom()).abs() < 1.5, "attached: {panel:?}, bar at {bottom_bar}");
    }

    #[test]
    fn a_short_window_makes_the_panel_scroll_from_the_top_down_to_the_bar() {
        let (panel, content, bottom_bar) = panel_in(400.0);
        assert!(panel.height() < content, "scrolls: {panel:?} for {content}");
        assert!((panel.top() - 42.0).abs() < 1.5, "from the top of the canvas: {panel:?}");
        assert!((bottom_bar - 8.0 - panel.bottom()).abs() < 1.5, "to the bar: {panel:?}, bar at {bottom_bar}");
    }
}
