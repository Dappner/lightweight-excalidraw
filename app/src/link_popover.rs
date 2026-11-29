//! The link popover of the one selected element (`components/hyperlink/Hyperlink.tsx`): above
//! the element, it shows the element's link (click to open it) with Edit and Remove buttons, or,
//! while editing, a field for the link. Enter keeps what was typed; Escape leaves the link as it
//! was (Excalidraw's Escape keeps the text too); Remove sets `link: null`. The popover that only
//! shows the link hides once the pointer has been away from the element and the popover for
//! `AUTO_HIDE_TIMEOUT`.
//!
//! The "link to element" button is left out: this app has no element link picker.

use eframe::egui::{
    Align, Area, Color32, Context, CursorIcon, Id, Key, Layout, Margin, Modifiers, Order, Pos2, Rect, RichText, Sense,
    TextEdit, vec2,
};
use excalidraw_edit::{Document, Point};

use crate::editor::LinkSession;
use crate::icons::{Glyph, Icons};
use crate::overlay::Mapper;
use crate::tool::Tool;
use crate::ui::island::{self, Colors, IconButton};

/// `POPUP_WIDTH`, `POPUP_HEIGHT`, `POPUP_PADDING` and `SPACE_BOTTOM`.
const POPUP_WIDTH: f32 = 380.0;
const POPUP_HEIGHT: f32 = 42.0;
const POPUP_PADDING: f32 = 5.0;
const SPACE_BOTTOM: f32 = 85.0;
/// `AUTO_HIDE_TIMEOUT`, seconds.
pub const AUTO_HIDE_TIMEOUT: f64 = 0.5;
/// `.excalidraw-hyperlinkContainer-input`: 18rem; `-link`: at most 15rem.
const INPUT_WIDTH: f32 = 288.0;
const LINK_MAX_WIDTH: f32 = 240.0;
/// `.ToolIcon__icon` in the popover: 2rem.
const BUTTON: f32 = 32.0;
/// `--link-color` (light theme).
const LINK_COLOR: Color32 = Color32::from_rgb(0x1c, 0x7e, 0xd6);
/// `--link-color` in the dark theme (`$oc-blue-4`).
const LINK_COLOR_DARK: Color32 = Color32::from_rgb(0x74, 0xc0, 0xfc);

/// What the user did in the popover.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Enter in the field: keep what was typed.
    Commit,
    /// Escape in the field: leave the link as it was.
    Cancel,
    /// The Edit button.
    Edit,
    /// The Remove button.
    Remove,
    /// The link was clicked.
    Open,
}

/// `getCoordsForPopover`: the popover's top-left corner on screen.
fn position(m: &Mapper, doc: &Document, id: &str) -> Option<Pos2> {
    let anchor = m.pt(doc.link_popover_anchor(id)?);
    Some(anchor - vec2(POPUP_WIDTH / 2.0, SPACE_BOTTOM))
}

/// `shouldHideLinkPopup` for the pointer at `pointer` (window points): away from the element,
/// the band above it and the popover (with 15 points to spare).
pub fn should_hide(m: &Mapper, doc: &Document, id: &str, pointer: Pos2) -> bool {
    let scene = m.view.canvas_to_scene(pointer - m.origin);
    let p = Point::new(f64::from(scene.x), f64::from(scene.y));
    if doc.link_popover_keeps_open(id, p, f64::from(SPACE_BOTTOM)) {
        return false;
    }
    let Some(at) = position(m, doc, id) else { return true };
    let threshold = 15.0 / m.view.zoom;
    let around = Rect::from_min_size(at, vec2(POPUP_WIDTH + POPUP_PADDING * 2.0, POPUP_HEIGHT + POPUP_PADDING * 2.0))
        .expand(threshold);
    !around.contains(pointer)
}

/// Whether the popover is shown now (`Hyperlink`'s early `return null`): not while a context
/// menu is open or the selection is being dragged, resized or rotated, and only with the
/// selection tool.
pub fn visible(tool: Tool, dragging: bool, menu_open: bool) -> bool {
    tool == Tool::Selection && !dragging && !menu_open
}

/// Shows the popover for `session`, in the canvas' theme (`dark`). `None` once its element is gone.
pub fn show(
    ctx: &Context,
    m: &Mapper,
    doc: &Document,
    session: &mut LinkSession,
    icons: &mut Icons,
    dark: bool,
) -> Option<(Option<Outcome>, Rect)> {
    let at = position(m, doc, &session.element)?;
    let link = doc.element(&session.element)?.link.clone().unwrap_or_default();
    let colors = Colors::new(dark);
    let link_color = if dark { LINK_COLOR_DARK } else { LINK_COLOR };
    let field_id = Id::new("link-editor");
    let mut outcome = None;
    // egui drops the focus on Escape before anything sees the key, so the keys are taken
    // whenever the editor is open (the canvas leaves the keyboard alone meanwhile).
    if session.editing {
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                outcome = Some(Outcome::Commit);
            } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                outcome = Some(Outcome::Cancel);
            }
        });
    }
    let shown =
        Area::new(Id::new("link-popover")).order(Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
            island::frame(&colors, POPUP_PADDING as i8).show(ui, |ui| {
                let inner = POPUP_WIDTH - 2.0 * POPUP_PADDING;
                ui.set_width(inner);
                ui.set_min_height(POPUP_HEIGHT - 2.0 * POPUP_PADDING);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    if session.editing {
                        island::island_controls(ui, &colors);
                        let response = ui.add(
                            TextEdit::singleline(&mut session.text)
                                .id(field_id)
                                .hint_text("Type or paste your link here")
                                .frame(false)
                                .margin(Margin::symmetric(8, 4))
                                .text_color(colors.on_surface)
                                .desired_width(INPUT_WIDTH),
                        );
                        if session.fresh && !ctx.input(|i| i.pointer.any_down()) {
                            session.fresh = false;
                            response.request_focus();
                            // `inputRef.current.select()`
                            select_all(ctx, field_id, &session.text);
                        }
                    } else if link.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new("No link is set").size(14.0).color(colors.on_surface));
                    } else {
                        ui.add_space(8.0);
                        let galley = crate::ui::line(ui, link.clone(), 14.0, link_color, LINK_MAX_WIDTH);
                        let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
                        let response = response.on_hover_cursor(CursorIcon::PointingHand);
                        ui.painter().galley(rect.min, galley, link_color);
                        if response.hovered() {
                            let y = rect.bottom() - 1.0;
                            ui.painter().hline(rect.x_range(), y, eframe::egui::Stroke::new(1.0_f32, link_color));
                        }
                        if response.clicked() {
                            outcome = Some(Outcome::Open);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !link.is_empty()
                            && IconButton::new(Glyph::Trash, BUTTON, "Remove").show(ui, ctx, icons, &colors)
                        {
                            outcome = Some(Outcome::Remove);
                        }
                        if !session.editing
                            && IconButton::new(Glyph::Tool(Tool::Freedraw), BUTTON, "Edit")
                                .show(ui, ctx, icons, &colors)
                        {
                            outcome = Some(Outcome::Edit);
                        }
                    });
                });
            });
        });
    Some((outcome, shown.response.rect))
}

fn select_all(ctx: &Context, id: Id, text: &str) {
    use eframe::egui::text::{CCursor, CCursorRange};
    let mut state = eframe::egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
    state.store(ctx, id);
}
