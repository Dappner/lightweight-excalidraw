//! The Settings window (⌘,): a small modal over whatever is showing.

use std::path::Path;

use eframe::egui::{
    Align, Button, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Modal, RichText, Shadow, Stroke, Ui,
};

use crate::config::{Appearance, Settings};
use crate::theme::Palette;

/// What the window asks of the app this frame.
#[derive(Default)]
pub struct Output {
    /// A setting changed: save, and apply it.
    pub changed: bool,
    /// Show a folder picker for the drafts folder.
    pub choose_drafts: bool,
    /// The window should close.
    pub close: bool,
}

/// `drafts`: the folder drafts go to now (the default when none is set).
pub fn show(ctx: &Context, palette: &Palette, settings: &mut Settings, drafts: Option<&Path>) -> Output {
    let mut out = Output::default();
    let frame = Frame::new()
        .fill(palette.content)
        .stroke(Stroke::new(1.0_f32, palette.separator))
        .corner_radius(CornerRadius::same(12))
        .shadow(Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(60) })
        .inner_margin(Margin::same(20));
    let modal =
        Modal::new(Id::new("settings")).frame(frame).backdrop_color(Color32::from_black_alpha(40)).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(RichText::new("Settings").size(18.0).strong().color(palette.text));
            ui.add_space(8.0);

            section(ui, palette, "Window");
            out.changed |=
                ui.checkbox(&mut settings.remember_window, "Remember the window's size and position").changed();
            out.changed |= ui.checkbox(&mut settings.reopen_tabs, "Reopen the drawings that were open").changed();

            section(ui, palette, "New drawings");
            ui.label(
                RichText::new("New drawings start as drafts here; ⌘S names and saves them somewhere else.")
                    .size(12.5)
                    .color(palette.text_weak),
            );
            ui.horizontal(|ui| {
                let shown = drafts.map_or_else(|| "(no folder)".to_string(), tidy);
                ui.label(RichText::new(shown).size(13.0).color(palette.text))
                    .on_hover_text(drafts.map(|d| d.display().to_string()).unwrap_or_default());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(settings.drafts_folder.is_some(), Button::new("Default")).clicked() {
                        settings.drafts_folder = None;
                        out.changed = true;
                    }
                    out.choose_drafts = ui.button("Choose…").clicked();
                });
            });

            section(ui, palette, "Drawing");
            out.changed |= ui
                .checkbox(&mut settings.ellipse_hooks, "Ellipse outlines end in small hooks, like excalidraw.com")
                .on_hover_text(
                    "Off draws smooth ellipse ends; drawings are otherwise unchanged and the file is not touched",
                )
                .changed();

            section(ui, palette, "Appearance");
            ui.horizontal(|ui| {
                for (value, label) in
                    [(Appearance::System, "System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")]
                {
                    out.changed |= ui.selectable_value(&mut settings.appearance, value, label).changed();
                }
            });

            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let done = Button::new(RichText::new("Done").color(Color32::WHITE)).fill(palette.accent);
                out.close = ui.add(done).clicked();
            });
        });
    out.close |= modal.should_close();
    out
}

fn section(ui: &mut Ui, palette: &Palette, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(13.0).strong().color(palette.text));
}

fn tidy(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    crate::picker::tidy(home.as_deref(), path)
}
