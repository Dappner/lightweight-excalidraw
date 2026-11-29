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
    /// Where the Appearance control was laid out (on screen or scrolled off it).
    #[cfg(test)]
    pub appearance: Option<Rect>,
    /// Where the close button is.
    #[cfg(test)]
    pub close_button: Option<Rect>,
    /// The dialog's outline.
    #[cfg(test)]
    pub rect: Option<Rect>,
}

/// `drafts`: the folder drafts go to now (the default when none is set).
pub fn show(ctx: &Context, palette: &Palette, settings: &mut Settings, drafts: Option<&Path>) -> Output {
    let mut out = Output::default();
    let frame = chrome::dialog_frame(palette, Margin { left: 28, right: 28, top: 24, bottom: 28 });
    let modal = Modal::new(Id::new("settings")).frame(frame).backdrop_color(chrome::BACKDROP).show(ctx, |ui| {
        // In a window smaller than the dialog, the sections scroll under the title bar instead of
        // spilling past the edges. The modal's area offers its last size as room, which would
        // keep a scroll area as small as it ever was: give it the window's room instead.
        let room = ctx.content_rect().size() - vec2(56.0 + 2.0 * WINDOW_MARGIN, 52.0 + 2.0 * WINDOW_MARGIN);
        let width = WIDTH.min(room.x.max(120.0));
        ui.set_max_size(vec2(width, room.y.max(120.0)));
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

        let (bar, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
        ui.painter().text(bar.left_center(), Align2::LEFT_CENTER, "Settings", semibold(TEXT_TITLE), palette.text);
        let close = Rect::from_center_size(pos2(bar.right() - 12.0, bar.center().y), vec2(28.0, 28.0));
        out.close |= chrome::close_button(ui, close, Id::new("settings-close")).on_hover_text("Close").clicked();
        #[cfg(test)]
        {
            out.close_button = Some(close);
        }
        ui.add_space(14.0);

        ScrollArea::both().show(ui, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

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
                let response = ui.add(Segmented::new(&mut settings.appearance, &options));
                out.changed |= response.changed();
                #[cfg(test)]
                {
                    out.appearance = Some(response.rect);
                }
            });
        });
    });
    out.close |= modal.should_close();
    #[cfg(test)]
    {
        out.rect = Some(modal.response.rect);
    }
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

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Modifiers, MouseWheelUnit, RawInput, Vec2};

    use super::*;

    /// Shows the dialog in a window of `size` for a few frames, turning the wheel by `wheel` points
    /// over it on the second.
    fn lay_out(ctx: &Context, size: Vec2, wheel: f32) -> Output {
        let palette = crate::theme::palette(false);
        let mut settings = Settings::default();
        let mut out = Output::default();
        for i in 0..30 {
            let mut events = Vec::new();
            if i > 0 && wheel != 0.0 {
                events.push(Event::PointerMoved((size / 2.0).to_pos2()));
                if i == 1 {
                    events.push(Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -wheel),
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                time: Some(f64::from(i) / 10.0),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| out = show(ctx, &palette, &mut settings, None));
        }
        out
    }

    #[test]
    fn the_dialog_is_its_full_size_when_it_fits_and_scrolls_when_it_does_not() {
        let ctx = Context::default();
        crate::ui::install_fonts(&ctx);
        let big = lay_out(&ctx, vec2(1280.0, 900.0), 0.0);
        let rect = big.rect.unwrap();
        // The size it had before it could scroll: 600 wide in its margins and ring, every
        // section showing.
        assert_eq!(rect.size(), vec2(WIDTH + 56.0 + 2.0, 544.0));
        assert!(rect.contains_rect(big.appearance.unwrap()));

        let ctx = Context::default();
        crate::ui::install_fonts(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 360.0));
        let small = lay_out(&ctx, screen.size(), 0.0);
        let rect = small.rect.unwrap();
        assert!(screen.contains_rect(rect), "{rect:?}");
        assert!(small.appearance.unwrap().min.y > rect.max.y, "below the fold before scrolling");
        let scrolled = lay_out(&ctx, screen.size(), 2000.0);
        let rect = scrolled.rect.unwrap();
        assert!(rect.contains_rect(scrolled.appearance.unwrap()), "{:?} in {rect:?}", scrolled.appearance);
        assert!(rect.contains_rect(scrolled.close_button.unwrap()), "the close button does not scroll away");
    }
}
