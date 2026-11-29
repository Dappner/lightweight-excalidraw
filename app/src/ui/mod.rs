//! The app's components, shared by every screen so the same thing always looks the same.
//!
//! Two families, as in Excalidraw: [`chrome`] for the app's own surfaces (start screen, tabs,
//! palette, settings, dialogs), which follow the system's light or dark appearance through
//! [`crate::theme::Palette`]; and [`island`] for the floating islands on the canvas (toolbar,
//! properties panel, bottom bar), which are always light like excalidraw.com's.
//!
//! Sizes and radii live here as tokens; components take them from here rather than spelling
//! numbers out.

pub mod chrome;
pub mod island;

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{Color32, FontFamily, FontId, Galley, Rect, Stroke, Ui, text::LayoutJob, vec2};

/// Corner radius of controls: buttons, fields, segments, menu rows.
pub const RADIUS: u8 = 8;
/// Corner radius of small things inside controls (a close button's hover, a key hint).
pub const RADIUS_SMALL: u8 = 6;
/// Corner radius of cards (the gallery's), so thumbnails 8 points in come out at 6.
pub const RADIUS_CARD: u8 = 14;
/// Corner radius of dialogs and popovers (settings, palette, rename).
pub const RADIUS_DIALOG: u8 = 12;
/// Corner radius of a field typed into on the canvas itself (a frame's name being renamed).
pub const RADIUS_INLINE: u8 = 4;
/// Padding of that field around its text.
pub const INLINE_PADDING: f32 = 6.0;
/// Padding inside dialogs and popovers that hold rows (the ⌘K palette, menus).
pub const POPOVER_PADDING: u8 = 6;
/// Rows inside a popover: concentric with its corners (see [`inner_radius`]).
pub const RADIUS_ROW: u8 = inner_radius(RADIUS_DIALOG, POPOVER_PADDING);

/// The radius for something `inset` inside a shape rounded by `outer`, so the two curves run
/// parallel (concentric corners). Never sharper than 2.
pub const fn inner_radius(outer: u8, inset: u8) -> u8 {
    let r = outer.saturating_sub(inset);
    if r < 2 { 2 } else { r }
}

/// Height of buttons and single-line fields.
pub const CONTROL_HEIGHT: f32 = 36.0;

/// Text sizes.
pub const TEXT_TITLE: f32 = 22.0;
pub const TEXT_HEADING: f32 = 15.0;
pub const TEXT_BODY: f32 = 14.0;
pub const TEXT_SMALL: f32 = 12.5;

/// The regular UI font (Inter).
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// The semibold UI font (Inter SemiBold), registered by [`install_fonts`].
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Inter (regular and semibold) as the UI fonts, in place of egui's Ubuntu Light, which is faint
/// and soft at 1x. egui's fonts stay as fallbacks for emoji and symbols.
pub fn install_fonts(ctx: &eframe::egui::Context) {
    use eframe::egui::{FontData, FontDefinitions};
    static REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
    static SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("ui".into(), FontData::from_static(REGULAR).into());
    fonts.font_data.insert("ui-semibold".into(), FontData::from_static(SEMIBOLD).into());
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    let mut semibold = vec!["ui-semibold".to_string()];
    semibold.extend(fonts.families[&FontFamily::Proportional].iter().skip(1).cloned());
    fonts.families.insert(FontFamily::Name("semibold".into()), semibold);
    ctx.set_fonts(fonts);
}

/// One line of text, cut off with `…` past `width`.
pub fn line(ui: &Ui, text: String, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text, body(size), color);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

/// `folder` with `~` in place of the home folder.
pub fn tidy(home: Option<&Path>, folder: &Path) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

/// [`tidy`] with the current user's home folder.
pub fn tidy_home(folder: &Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    tidy(home.as_deref(), folder)
}

/// A magnifying glass in `rect`, for search fields.
pub fn paint_magnifier(ui: &Ui, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let c = rect.center() - vec2(1.5, 1.5);
    ui.painter().circle_stroke(c, 5.0, stroke);
    ui.painter().line_segment([c + vec2(3.6, 3.6), c + vec2(7.0, 7.0)], stroke);
}
