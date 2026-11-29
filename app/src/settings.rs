//! The Settings window (⌘,): a modal over whatever is showing. Changes apply and are saved as you
//! make them, like macOS settings; the close button, Escape or a click outside closes it.

use std::path::Path;

use eframe::egui::{Align2, Context, Id, Margin, Modal, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use crate::config::{Appearance, Settings};
use crate::theme::Palette;
use crate::ui::chrome::{self, Button, Checkbox, Segmented};
use crate::ui::{CONTROL_HEIGHT, TEXT_TITLE, semibold};

const WIDTH: f32 = 600.0;
/// The gap kept between the dialog and the window's edges when the window is small.
const WINDOW_MARGIN: f32 = 12.0;
/// Space between a section's divider, its header, its controls, and the next divider.
const SECTION_GAP: f32 = 18.0;

/// What the window asks of the app this frame.
#[derive(Default)]
pub struct Output {
    /// A setting changed: save, and apply it.
    pub changed: bool,
    /// Show a folder picker for the drafts folder.
    pub choose_drafts: bool,
    pub close: bool,
}

/// `drafts`: the folder drafts go to now (the default when none is set).
pub fn show(ctx: &Context, palette: &Palette, settings: &mut Settings, drafts: Option<&Path>) -> Output {
    let mut out = Output::default();
    let frame = chrome::dialog_frame(palette, Margin { left: 28, right: 28, top: 24, bottom: 28 });
    let modal = Modal::new(Id::new("settings")).frame(frame).backdrop_color(chrome::BACKDROP).show(ctx, |ui| {
        // In a window smaller than the dialog, scroll instead of spilling past the edges.
        let room = ctx.content_rect().size() - vec2(56.0 + 2.0 * WINDOW_MARGIN, 52.0 + 2.0 * WINDOW_MARGIN);
        ScrollArea::both().max_width(room.x.max(120.0)).max_height(room.y.max(120.0)).show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

            let (bar, _) = ui.allocate_exact_size(vec2(WIDTH, 32.0), Sense::hover());
            ui.painter().text(bar.left_center(), Align2::LEFT_CENTER, "Settings", semibold(TEXT_TITLE), palette.text);
            let close = Rect::from_center_size(pos2(bar.right() - 12.0, bar.center().y), vec2(28.0, 28.0));
            out.close |= chrome::close_button(ui, close, Id::new("settings-close")).on_hover_text("Close").clicked();
            ui.add_space(14.0);

            section(ui, "Window", None, |ui| {
                out.changed |= ui
                    .add(Checkbox::new(&mut settings.remember_window, "Remember the window's size and position"))
                    .changed();
                ui.add_space(8.0);
                out.changed |=
                    ui.add(Checkbox::new(&mut settings.reopen_tabs, "Reopen the drawings that were open")).changed();
            });

            let hint = "New drawings start as drafts here; ⌘S names and saves them elsewhere.";
            section(ui, "Drafts", Some(hint), |ui| {
                let (row, _) = ui.allocate_exact_size(vec2(WIDTH, CONTROL_HEIGHT), Sense::hover());
                let button = Rect::from_min_max(pos2(row.right() - 100.0, row.top()), row.max);
                let field = Rect::from_min_max(row.min, pos2(button.left() - 12.0, row.bottom()));
                chrome::path_field(ui, field, Id::new("drafts-path"), drafts);
                out.choose_drafts |= ui.put(button, Button::secondary("Change…").min_width(100.0)).clicked();
                if settings.drafts_folder.is_some() {
                    ui.add_space(8.0);
                    if chrome::link(ui, "Use the default folder").clicked() {
                        settings.drafts_folder = None;
                        out.changed = true;
                    }
                }
            });

            section(ui, "Drawing", None, |ui| {
                let label = "Ellipse outlines end in small hooks, like excalidraw.com";
                out.changed |= ui.add(Checkbox::new(&mut settings.ellipse_hooks, label)).changed();
            });

            section(ui, "Appearance", None, |ui| {
                let options =
                    [(Appearance::System, "System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")];
                out.changed |= ui.add(Segmented::new(&mut settings.appearance, &options)).changed();
            });
        });
    });
    out.close |= modal.should_close();
    out
}

/// A divider, the section's header, then its controls.
fn section(ui: &mut Ui, title: &str, hint: Option<&str>, controls: impl FnOnce(&mut Ui)) {
    chrome::divider(ui, WIDTH);
    ui.add_space(SECTION_GAP);
    chrome::section_header(ui, WIDTH, title, hint);
    ui.add_space(12.0);
    controls(ui);
    ui.add_space(SECTION_GAP);
}
