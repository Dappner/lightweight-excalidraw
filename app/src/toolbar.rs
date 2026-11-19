//! The floating toolbar, top centre, and the hint line under it, drawn like excalidraw.com's.
//!
//! Sizes and colours come from Excalidraw's `css/theme.scss`, `ToolIcon.scss`, `Island.scss` and
//! `HintViewer.scss` (MIT).

use eframe::egui::{
    self, Align2, Area, Color32, Context, CornerRadius, FontId, Frame, Id, Margin, Order, Pos2, Rect, Sense, Shadow,
    Stroke, StrokeKind, Vec2, vec2,
};

use crate::icons::{Glyph, Icons, icon_rect};
use crate::tool::{TOOLS, Tool};

/// `--default-button-size`: 2rem.
const BUTTON: f32 = 32.0;
/// The island's padding (`padding={1}` = 0.25rem) and the gap between buttons.
const PADDING: i8 = 4;
const GAP: f32 = 4.0;
/// `--border-radius-lg`.
const RADIUS: u8 = 8;
/// Distance of the toolbar from the top of the canvas.
const TOP_OFFSET: f32 = 12.0;

/// Excalidraw's colours for the toolbar in the light and dark themes.
#[derive(Clone, Copy)]
pub struct Colors {
    pub island: Color32,
    pub on_surface: Color32,
    /// `--color-surface-high`: hover background and dividers.
    pub surface_high: Color32,
    /// `--color-surface-primary-container`: the selected tool's background.
    pub selected_bg: Color32,
    /// `--color-on-primary-container`: the selected tool's icon.
    pub selected_fg: Color32,
    pub keybinding: Color32,
    pub hint: Color32,
}

impl Colors {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                island: Color32::from_rgb(0x23, 0x23, 0x29),
                on_surface: Color32::from_rgb(0xe3, 0xe3, 0xe8),
                surface_high: Color32::from_rgb(0x2e, 0x2d, 0x39),
                selected_bg: Color32::from_rgb(0x40, 0x3e, 0x6a),
                selected_fg: Color32::from_rgb(0xe0, 0xdf, 0xff),
                keybinding: Color32::from_rgb(0x7a, 0x7a, 0x7a),
                hint: Color32::from_rgb(0x7a, 0x7a, 0x7a),
            }
        } else {
            Self {
                island: Color32::WHITE,
                on_surface: Color32::from_rgb(0x1b, 0x1b, 0x1f),
                surface_high: Color32::from_rgb(0xf1, 0xf0, 0xff),
                selected_bg: Color32::from_rgb(0xe0, 0xdf, 0xff),
                selected_fg: Color32::from_rgb(0x03, 0x00, 0x64),
                keybinding: Color32::from_rgb(0xb8, 0xb8, 0xb8),
                hint: Color32::from_rgb(0xb8, 0xb8, 0xb8),
            }
        }
    }
}

/// What the user did in the toolbar this frame.
pub struct Output {
    pub picked: Option<Tool>,
    pub toggle_lock: bool,
    /// The toolbar's rectangle, to keep the canvas from reacting underneath.
    pub rect: Rect,
}

#[derive(Default)]
pub struct Toolbar {
    icons: Icons,
    /// Where the canvas starts, below the tab strip.
    pub top: f32,
    /// Keep right of this x (the style panel's right edge) when the window is narrow.
    pub clear_left: f32,
    /// The toolbar's width last frame.
    width: f32,
}

impl Toolbar {
    pub fn show(&mut self, ctx: &Context, colors: &Colors, active: Tool, locked: bool, hint: Option<&str>) -> Output {
        let mut out = Output { picked: None, toggle_lock: false, rect: Rect::NOTHING };
        let icons = &mut self.icons;
        // Centred, unless that would put it over the style panel: then just right of the panel, as
        // far as the window allows.
        let screen = ctx.content_rect();
        let centred_left = screen.center().x - self.width / 2.0;
        let room = (screen.right() - 12.0 - self.width - centred_left).max(0.0);
        let shift = (self.clear_left + 12.0 - centred_left).clamp(0.0, room);
        let island = Area::new(Id::new("toolbar"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, vec2(shift, self.top + TOP_OFFSET))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(colors.island)
                    .corner_radius(CornerRadius::same(RADIUS))
                    .inner_margin(Margin::same(PADDING))
                    .shadow(Shadow { offset: [0, 3], blur: 9, spread: 0, color: Color32::from_black_alpha(34) })
                    .stroke(Stroke::new(0.5_f32, Color32::from_black_alpha(20)))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                        ui.horizontal(|ui| {
                            let glyph = if locked { Glyph::Locked } else { Glyph::Unlocked };
                            let tip = "Keep selected tool active after drawing — Q";
                            if button(ui, ctx, icons, colors, glyph, locked, false, None, tip) {
                                out.toggle_lock = true;
                            }
                            divider(ui, colors);
                            for tool in TOOLS {
                                let tip = tooltip(tool);
                                let selected = tool == active;
                                if button(
                                    ui,
                                    ctx,
                                    icons,
                                    colors,
                                    Glyph::Tool(tool),
                                    selected,
                                    tool.fillable(),
                                    tool.number(),
                                    &tip,
                                ) {
                                    out.picked = Some(tool);
                                }
                            }
                        });
                    });
            });
        out.rect = island.response.rect;
        self.width = out.rect.width();
        if let Some(hint) = hint {
            Area::new(Id::new("toolbar-hint"))
                .order(Order::Foreground)
                .interactable(false)
                .fixed_pos(Pos2::new(out.rect.center().x, out.rect.bottom() + 8.0))
                .pivot(Align2::CENTER_TOP)
                .show(ctx, |ui| {
                    ui.set_max_width((ctx.content_rect().width() - 32.0).max(120.0));
                    ui.label(egui::RichText::new(hint).size(12.0).color(colors.hint));
                });
        }
        out
    }
}

fn tooltip(tool: Tool) -> String {
    let shortcut = match (tool.letter(), tool.number()) {
        (Some(l), Some(n)) => format!(" — {l} or {n}"),
        (Some(l), None) => format!(" — {l}"),
        _ => String::new(),
    };
    format!("{}{shortcut}", tool.label())
}

fn divider(ui: &mut egui::Ui, colors: &Colors) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 24.0), Sense::hover());
    // Centred vertically in the row of 32 point buttons.
    let rect = rect.translate(vec2(0.0, (BUTTON - 24.0) / 2.0));
    ui.painter().rect_filled(rect, 0.0, colors.surface_high);
}

#[allow(clippy::too_many_arguments)]
fn button(
    ui: &mut egui::Ui,
    ctx: &Context,
    icons: &mut Icons,
    colors: &Colors,
    glyph: Glyph,
    selected: bool,
    fill: bool,
    number: Option<char>,
    tip: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::CLICK);
    let response = response.on_hover_text(tip);
    let radius = CornerRadius::same(RADIUS);
    if selected {
        ui.painter().rect_filled(rect, radius, colors.selected_bg);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, colors.surface_high);
    }
    let color = if selected { colors.selected_fg } else { colors.on_surface };
    // A selected fillable tool's icon is filled in, as on excalidraw.com.
    let texture = icons.get(ctx, glyph, selected && fill, color);
    let icon = icon_rect(ctx, rect.center());
    ui.painter().image(texture.id(), icon, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    if let Some(n) = number {
        let keybinding = if selected { colors.selected_fg } else { colors.keybinding };
        ui.painter().text(
            rect.right_bottom() - vec2(4.0, 3.0),
            Align2::RIGHT_BOTTOM,
            n,
            FontId::proportional(10.0),
            keybinding,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(rect, radius, Stroke::new(2.0_f32, colors.selected_fg), StrokeKind::Inside);
    }
    response.clicked()
}
