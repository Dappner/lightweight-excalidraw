//! The properties panel and the bottom bar, laid out like excalidraw.com (and Obsidian's Excalidraw).
//!
//! The panel edits the selection, or the defaults for the active tool when nothing is selected
//! (`currentItem*`). Those defaults live in the app config. Bar icons are Excalidraw's (MIT),
//! rasterised the same way as the toolbar.

use eframe::egui::{
    self, Align2, Area, Color32, Context, CornerRadius, FontId, Frame, Id, Margin, Order, Pos2, Rect, RichText,
    ScrollArea, Sense, Shadow, Stroke, TextEdit, Ui, vec2,
};
use excalidraw_edit::{ArrowType, Document, ItemStyle, PanelModel, Prop, StyleChange, StyleSubject, ZOrder};
use excalidraw_render::text::{
    CASCADIA, COMIC_SHANNS, EXCALIFONT, HELVETICA, LIBERATION_SANS, LILITA_ONE, NUNITO, VIRGIL,
};

use crate::icons::{Glyph, Icons, icon_rect};
use crate::tool::Tool;
use crate::toolbar::Colors;

const GAP: f32 = 6.0;
const BTN: f32 = 36.0;
const RADIUS: u8 = 8;
const MARGIN: f32 = 12.0;
const LABEL: f32 = 12.5;
const LABEL_COLOR: Color32 = Color32::from_rgb(0x5b, 0x5b, 0x66);
const RING: Color32 = Color32::from_rgb(0x4a, 0x47, 0xb5);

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
        let selected = !doc.selection().is_empty();
        let island = Area::new(Id::new("bottom-bar"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(MARGIN, -MARGIN))
            .show(ctx, |ui| {
                chrome(ui, colors, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                    ui.horizontal(|ui| {
                        // A button whose menu or panel is open stays highlighted, so it's clear what
                        // belongs to what.
                        if icon_button(ui, ctx, &mut self.icons, colors, Glyph::Menu, self.menu, true, "Menu") {
                            toggle_menu = true;
                        }
                        if styling
                            && icon_button(
                                ui,
                                ctx,
                                &mut self.icons,
                                colors,
                                Glyph::Palette,
                                self.panel_open,
                                true,
                                "Properties",
                            )
                        {
                            toggle_panel = true;
                        }
                        if selected {
                            if icon_button(
                                ui,
                                ctx,
                                &mut self.icons,
                                colors,
                                Glyph::Duplicate,
                                false,
                                true,
                                &format!("Duplicate — {CMD}D"),
                            ) {
                                doc.duplicate_selection();
                            }
                            if icon_button(ui, ctx, &mut self.icons, colors, Glyph::Trash, false, true, "Delete — ⌫")
                            {
                                doc.delete_selection();
                            }
                        }
                        if icon_button(
                            ui,
                            ctx,
                            &mut self.icons,
                            colors,
                            Glyph::Undo,
                            false,
                            doc.can_undo(),
                            &format!("Undo — {CMD}Z"),
                        ) {
                            doc.undo();
                        }
                        if icon_button(
                            ui,
                            ctx,
                            &mut self.icons,
                            colors,
                            Glyph::Redo,
                            false,
                            doc.can_redo(),
                            &format!("Redo — {CMD}{SHIFT}Z"),
                        ) {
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
                chrome(ui, colors, |ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    ui.horizontal(|ui| {
                        if icon_button(
                            ui,
                            ctx,
                            &mut self.icons,
                            colors,
                            Glyph::ZoomOut,
                            false,
                            true,
                            &format!("Zoom out — {CMD}−"),
                        ) {
                            out.zoom_out = true;
                        }
                        let label = format!("{}%", (zoom * 100.0).round() as i32);
                        if text_button(ui, colors, &label, 58.0, false, &format!("Zoom to 100% — {CMD}1")) {
                            out.zoom_reset = true;
                        }
                        if icon_button(
                            ui,
                            ctx,
                            &mut self.icons,
                            colors,
                            Glyph::ZoomIn,
                            false,
                            true,
                            &format!("Zoom in — {CMD}+"),
                        ) {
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
        let pad = 2.0 * (f32::from(PAD_I8) + ISLAND_RING.width);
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
                chrome(ui, colors, |ui| {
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
                                "Stroke",
                                &model.stroke_color,
                                &STROKE_PICKS,
                                &mut picked_stroke,
                                &mut open_stroke,
                            );
                            color_section(
                                ui,
                                "Background",
                                &model.background_color,
                                &BACKGROUND_PICKS,
                                &mut picked_bg,
                                &mut open_bg,
                            );
                            if !matches!(model.fill_style, Prop::Hidden) {
                                section_label(ui, "Fill");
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
                                section_label(ui, "Stroke width");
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
                                section_label(ui, "Stroke style");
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
                                section_label(ui, "Sloppiness");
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
                                section_label(ui, "Edges");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (round, glyph, tip) in
                                        [(false, Glyph::EdgeSharp, "Sharp"), (true, Glyph::EdgeRound, "Round")]
                                    {
                                        let on = model.edges_round.value() == Some(&round);
                                        if icon_button(ui, ctx, &mut self.icons, colors, glyph, on, true, tip) {
                                            change = Some(StyleChange::EdgesRound(round));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.arrow_type, Prop::Hidden) {
                                section_label(ui, "Arrow type");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (kind, label) in [
                                        (ArrowType::Sharp, "Sharp"),
                                        (ArrowType::Round, "Curved"),
                                        (ArrowType::Elbow, "Elbow"),
                                    ] {
                                        let on = model.arrow_type.value() == Some(&kind);
                                        if text_button(ui, colors, label, 64.0, on, label) {
                                            change = Some(StyleChange::ArrowType(kind));
                                        }
                                    }
                                });
                            }
                            if !matches!(model.start_arrowhead, Prop::Hidden) {
                                section_label(ui, "Arrowheads");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    let start = model.start_arrowhead.value().and_then(|v| v.as_deref()).unwrap_or("");
                                    let end = model.end_arrowhead.value().and_then(|v| v.as_deref()).unwrap_or("");
                                    if text_button(ui, colors, &head_label(start), 96.0, false, "Start arrowhead") {
                                        self.arrowheads = Some(true);
                                        self.opened_popup = true;
                                    }
                                    if text_button(ui, colors, &head_label(end), 96.0, false, "End arrowhead") {
                                        self.arrowheads = Some(false);
                                        self.opened_popup = true;
                                    }
                                });
                            }
                            if !matches!(model.font_family, Prop::Hidden) {
                                section_label(ui, "Font family");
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
                                        if text_button(ui, colors, face, BTN, on, label) {
                                            change = Some(StyleChange::FontFamily(family));
                                        }
                                    }
                                    let extra = current.is_some_and(|f| !MAIN_FONTS.iter().any(|(id, _)| *id == f));
                                    if text_button(ui, colors, "A", BTN, extra, "More fonts") {
                                        self.fonts = !self.fonts;
                                        self.opened_popup = true;
                                    }
                                });
                            }
                            if !matches!(model.font_size, Prop::Hidden) {
                                section_label(ui, "Font size");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    for (label, size) in FONT_SIZES {
                                        let on = model.font_size.value().is_some_and(|v| (*v - size).abs() < 0.01);
                                        if text_button(ui, colors, label, BTN, on, label) {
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
                                section_label(ui, "Layers");
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                                    let buttons = [
                                        (Glyph::LayerBack, ZOrder::SendToBack, "Send to back"),
                                        (Glyph::LayerBackward, ZOrder::SendBackward, "Send backward"),
                                        (Glyph::LayerForward, ZOrder::BringForward, "Bring forward"),
                                        (Glyph::LayerFront, ZOrder::BringToFront, "Bring to front"),
                                    ];
                                    for (glyph, order, tip) in buttons {
                                        if icon_button(ui, ctx, &mut self.icons, colors, glyph, false, true, tip) {
                                            doc.change_z_order(order);
                                        }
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
                chrome(ui, colors, |ui| {
                    ui.set_min_width(220.0);
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    if menu_row(ui, colors, "Open…", &format!("{cmd}O")) {
                        out.open = true;
                        self.menu = false;
                    }
                    if menu_row(ui, colors, "Recent files", &format!("{cmd}K")) {
                        out.recent = true;
                        self.menu = false;
                    }
                    if menu_row(ui, colors, "Export image…", &format!("{cmd}Shift+E")) {
                        out.export = true;
                        self.menu = false;
                    }
                    if menu_row(ui, colors, "Canvas background", "") {
                        self.open_picker(PickerKind::Canvas, "#ffffff");
                    }
                    if menu_row(ui, colors, "Keyboard shortcuts", "") {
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
                chrome(ui, colors, |ui| {
                    ui.set_width(196.0);
                    let title = match kind {
                        PickerKind::Stroke => "Stroke",
                        PickerKind::Background => "Background",
                        PickerKind::Canvas => "Canvas background",
                    };
                    section_label(ui, title);
                    if kind == PickerKind::Canvas {
                        swatch_row(ui, &CANVAS_PICKS, "", &mut chosen);
                    }
                    ui.add_space(4.0);
                    for row in PALETTE {
                        swatch_row(ui, row, "", &mut chosen);
                    }
                    ui.add_space(6.0);
                    light_controls(ui, colors);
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
        let shown = Area::new(Id::new("arrowhead-menu"))
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(bar.left() + 260.0, bar.top() - 8.0))
            .pivot(Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                chrome(ui, colors, |ui| {
                    section_label(ui, if start { "Start" } else { "End" });
                    for (value, label) in ARROWHEADS {
                        if menu_row(ui, colors, label, "") {
                            chosen = Some((!value.is_empty()).then(|| (*value).to_string()));
                        }
                    }
                });
            });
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
                chrome(ui, colors, |ui| {
                    section_label(ui, "Font");
                    for (family, label) in MAIN_FONTS.into_iter().chain(MORE_FONTS) {
                        if menu_row(ui, colors, label, "") {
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
            (format!("{cmd}K"), "Recent files"),
            (format!("{cmd}W"), "Close tab"),
            ("Ctrl+Tab".into(), "Next tab (Shift for previous)"),
            (format!("{cmd}+ / {cmd}−"), "Zoom in / out"),
            (format!("{cmd}0"), "Zoom to fit"),
            (format!("{cmd}1"), "Actual size"),
            ("Space+drag".into(), "Pan"),
            (format!("{cmd}Shift+E"), "Export image"),
            (format!("{cmd}Z"), "Undo"),
            (format!("{cmd}Shift+Z"), "Redo"),
            (format!("{cmd}D"), "Duplicate"),
            (format!("{cmd}A"), "Select all"),
            ("Delete".into(), "Delete"),
            ("V 1 / R 2 / D 3 / O 4".into(), "Select, rectangle, diamond, ellipse"),
            ("A 5 / L 6 / P 7 / T 8 / E 0".into(), "Arrow, line, draw, text, eraser"),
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
                chrome(ui, colors, |ui| {
                    ui.set_min_width(360.0);
                    section_label(ui, "Keyboard shortcuts");
                    ui.add_space(4.0);
                    for (keys, action) in &lines {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(keys).size(12.5).strong().color(colors.on_surface));
                            ui.label(RichText::new(*action).size(12.5).color(LABEL_COLOR));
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

fn head_label(value: &str) -> String {
    ARROWHEADS.iter().find(|(v, _)| *v == value).map(|(_, label)| (*label).to_string()).unwrap_or_else(|| "None".into())
}

fn chrome(ui: &mut Ui, colors: &Colors, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(colors.island)
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::same(PAD_I8))
        .shadow(ISLAND_SHADOW)
        .stroke(ISLAND_RING)
        .show(ui, body);
}

const PAD_I8: i8 = 10;
/// Excalidraw's island shadow: a hairline ring and a soft drop shadow.
pub const ISLAND_SHADOW: Shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: Color32::from_black_alpha(16) };
pub const ISLAND_RING: Stroke = Stroke { width: 1.0, color: Color32::from_black_alpha(22) };
/// How the command and shift keys are written in tooltips on this platform.
const CMD: &str = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
const SHIFT: &str = if cfg!(target_os = "macos") { "⇧" } else { "Shift+" };
const PANEL_WIDTH: f32 = 248.0;

/// The islands are always light, even when the desktop theme is dark.
fn light_controls(ui: &mut Ui, colors: &Colors) {
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = Color32::WHITE;
    visuals.selection.bg_fill = Color32::from_rgb(0xc5, 0xc1, 0xff);
    visuals.selection.stroke.color = colors.selected_fg;
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.fg_stroke.color = colors.on_surface;
        widget.bg_fill = Color32::WHITE;
    }
}

/// "Opacity" with its value on the right, and a slider under it: a filled track and a round
/// thumb, like Excalidraw's range input. Returns whether the value changed, and whether the
/// gesture finished (to commit one undo step).
fn opacity_slider(ui: &mut Ui, colors: &Colors, value: &mut f64) -> (bool, bool) {
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(vec2(width, LABEL + 4.0), Sense::hover());
    let painter = ui.painter();
    painter.text(header.left_center(), Align2::LEFT_CENTER, "Opacity", FontId::proportional(LABEL), LABEL_COLOR);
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
    painter.rect_filled(filled, CornerRadius::same(2), SLIDER_FILL);
    let thumb = egui::pos2(x, rect.center().y);
    let grow = if response.hovered() || response.dragged() { 1.0 } else { 0.0 };
    painter.circle(thumb, THUMB + grow, Color32::WHITE, Stroke::new(1.5_f32, SLIDER_FILL));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    (changed, response.drag_stopped() || response.clicked())
}

/// Excalidraw's primary purple.
const SLIDER_FILL: Color32 = Color32::from_rgb(0x69, 0x65, 0xdb);

fn section_label(ui: &mut Ui, text: &str) {
    if text.is_empty() {
        return;
    }
    ui.label(RichText::new(text).size(LABEL).color(LABEL_COLOR));
}

fn color_section(
    ui: &mut Ui,
    title: &str,
    prop: &Prop<String>,
    picks: &[&str],
    picked: &mut Option<String>,
    open: &mut bool,
) {
    if matches!(prop, Prop::Hidden) {
        return;
    }
    section_label(ui, title);
    let current = prop.value().map(String::as_str).unwrap_or("");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        for color in picks {
            let on = !current.is_empty() && colors_equal(current, color);
            if swatch(ui, color, on) {
                *picked = Some((*color).to_string());
            }
        }
        let custom = !current.is_empty() && !picks.iter().any(|c| colors_equal(current, c));
        let shown = if current.is_empty() { "#ffffff" } else { current };
        if swatch(ui, shown, custom) {
            *open = true;
        }
    });
}

fn swatch_row(ui: &mut Ui, colors: &[&str], current: &str, chosen: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for color in colors {
            if swatch(ui, color, colors_equal(current, color)) {
                *chosen = Some((*color).to_string());
            }
        }
    });
}

fn swatch(ui: &mut Ui, color: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(square(26.0), Sense::click());
    let painter = ui.painter();
    if is_clear(color) {
        checker(painter, rect);
    } else if let Some(paint) = parse_color32(color) {
        painter.rect_filled(rect, CornerRadius::same(6), paint);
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
            Stroke::new(2.0_f32, RING),
            egui::StrokeKind::Outside,
        );
    }
    response.clicked()
}

fn checker(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(0xf1, 0xf0, 0xff));
    let cell = rect.width() / 4.0;
    for y in 0..4 {
        for x in 0..4 {
            if (x + y) % 2 == 0 {
                let r = Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell));
                painter.rect_filled(r, 0.0, Color32::WHITE);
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
    section_label(ui, title);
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
    let (rect, response) = option_rect(ui, colors, selected, BTN);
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
    let (rect, response) = option_rect(ui, colors, selected, BTN);
    let width = [1.0_f32, 1.6, 2.4, 3.6, 5.2][slot];
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    let y = rect.center().y;
    ui.painter()
        .line_segment([Pos2::new(rect.left() + 8.0, y), Pos2::new(rect.right() - 8.0, y)], Stroke::new(width, color));
    response.clicked()
}

/// A square swatch filled the way the fill style fills: diagonal lines, crossed lines, or solid.
fn fill_button(ui: &mut Ui, colors: &Colors, style: &str, selected: bool, tip: &str) -> bool {
    let (rect, response) = option_rect(ui, colors, selected, BTN);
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
    let (rect, response) = option_rect(ui, colors, selected, BTN);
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
    let (rect, response) = option_rect(ui, colors, selected, BTN);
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

fn option_rect(ui: &mut Ui, colors: &Colors, selected: bool, width: f32) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, BTN), Sense::click());
    let fill = if selected { colors.selected_bg } else { colors.surface_high };
    ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), fill);
    (rect, response)
}

fn text_button(ui: &mut Ui, colors: &Colors, label: &str, width: f32, selected: bool, tip: &str) -> bool {
    let (rect, response) = option_rect(ui, colors, selected, width);
    let response = response.on_hover_text(tip);
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), color);
    response.clicked()
}

#[allow(clippy::too_many_arguments)]
fn icon_button(
    ui: &mut Ui,
    ctx: &Context,
    icons: &mut Icons,
    colors: &Colors,
    glyph: Glyph,
    selected: bool,
    enabled: bool,
    tip: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(square(BTN), Sense::click());
    let response = response.on_hover_text(tip);
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), colors.selected_bg);
    } else if response.hovered() && enabled {
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), colors.surface_high);
    }
    let mut color = if selected { colors.selected_fg } else { colors.on_surface };
    if !enabled {
        color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 70);
    }
    let texture = icons.get(ctx, glyph, false, color);
    let icon = icon_rect(ctx, rect.center());
    ui.painter().image(texture.id(), icon, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    response.clicked() && enabled
}

fn menu_row(ui: &mut Ui, colors: &Colors, label: &str, shortcut: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(220.0, 32.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), colors.surface_high);
    }
    ui.painter().text(
        rect.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        colors.on_surface,
    );
    if !shortcut.is_empty() {
        ui.painter().text(
            rect.right_center() - vec2(8.0, 0.0),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::proportional(12.0),
            LABEL_COLOR,
        );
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
        let pad = 2.0 * (f32::from(PAD_I8) + ISLAND_RING.width);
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
