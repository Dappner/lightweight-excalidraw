//! The floating toolbar, top centre, and the hint line under it, drawn like excalidraw.com's.
//!
//! Sizes and colours come from Excalidraw's `css/theme.scss`, `ToolIcon.scss`, `Island.scss` and
//! `HintViewer.scss` (MIT).

use eframe::egui::{self, Align2, Area, Context, Id, Order, Pos2, Rect, Sense, vec2};

use crate::icons::{Glyph, Icons};
use crate::tool::{TOOLS, Tool};
use crate::ui::island::{self, Colors, IconButton};

/// `--default-button-size`: 2rem.
const BUTTON: f32 = 32.0;
/// The island's padding (`padding={1}` = 0.25rem) and the gap between buttons.
const PADDING: i8 = 4;
const GAP: f32 = 4.0;
/// Distance of the toolbar from the top of the canvas.
const TOP_OFFSET: f32 = 12.0;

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
                island::frame(colors, PADDING).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                    ui.horizontal(|ui| {
                        let glyph = if locked { Glyph::Locked } else { Glyph::Unlocked };
                        let tip = "Keep selected tool active after drawing — Q";
                        if IconButton::new(glyph, BUTTON, tip)
                            .selected(locked)
                            .filled(false)
                            .number(None)
                            .show(ui, ctx, icons, colors)
                        {
                            out.toggle_lock = true;
                        }
                        divider(ui, colors);
                        for tool in TOOLS {
                            let tip = tooltip(tool);
                            let selected = tool == active;
                            if IconButton::new(Glyph::Tool(tool), BUTTON, &tip)
                                .selected(selected)
                                .filled(tool.fillable())
                                .number(tool.number())
                                .show(ui, ctx, icons, colors)
                            {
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
        (None, Some(n)) => format!(" — {n}"),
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
