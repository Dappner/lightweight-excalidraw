//! The start screen: recent drawings as a grid of thumbnail cards, a quiet search field (`/` to
//! focus), and a New Drawing card. Each card's ⋯ button or right-click opens its menu: reveal,
//! rename, duplicate, remove from recents.

use std::path::{Path, PathBuf};

use eframe::egui::{
    Align, Align2, Button, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id, Image, Key, Label, Layout,
    Margin, Modal, Modifiers, Popup, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit,
    Ui, pos2, vec2,
};

use crate::picker::{Item, format_age, line, ranked_matches, tidy};
use crate::recents::Recents;
use crate::theme::Palette;
use crate::thumbs::{Thumb, Thumbs};

const MAX_WIDTH: f32 = 1120.0;
const GUTTER: f32 = 32.0;
const MIN_CARD: f32 = 230.0;
const GAP: f32 = 18.0;
/// Thumbnail height per unit of width (16:10, like [`crate::thumbs::SIZE`]).
const THUMB_RATIO: f32 = 0.625;
const INSET: f32 = 6.0;
/// The name, folder and age under the thumbnail.
const CAPTION: f32 = 50.0;
const MENU_BUTTON: f32 = 22.0;

pub enum Action {
    Open(PathBuf),
    New,
    /// Show the Open dialog.
    OpenDialog,
    Remove(PathBuf),
    Reveal(PathBuf),
    Duplicate(PathBuf),
    /// Rename the file to `name` (without the extension, which is kept).
    Rename {
        from: PathBuf,
        name: String,
    },
}

/// The rename dialog, while open.
struct Rename {
    path: PathBuf,
    name: String,
}

pub struct Gallery {
    query: String,
    items: Vec<Item>,
    home: Option<PathBuf>,
    thumbs: Thumbs,
    /// The card picked with the arrow keys (the New Drawing card counts), if any.
    selected: Option<usize>,
    rename: Option<Rename>,
    search_id: Id,
}

impl Gallery {
    pub fn new(ctx: &Context, recents: &Recents, cache: Option<PathBuf>) -> Self {
        let mut gallery = Self {
            query: String::new(),
            items: Vec::new(),
            home: std::env::var_os("HOME").map(PathBuf::from),
            thumbs: Thumbs::new(ctx, cache),
            selected: None,
            rename: None,
            search_id: Id::new("gallery-search"),
        };
        gallery.refresh(recents);
        gallery
    }

    /// Re-reads the recents, which files still exist, and which have changed since their
    /// thumbnails were made.
    pub fn refresh(&mut self, recents: &Recents) {
        self.items = recents
            .entries()
            .iter()
            .map(|e| Item { path: e.path.clone(), opened: e.opened, missing: !e.path.exists() })
            .collect();
        let paths: Vec<PathBuf> = self.items.iter().filter(|i| !i.missing).map(|i| i.path.clone()).collect();
        self.thumbs.refresh(&paths);
    }

    /// Fills `ui`. `hints`: how the Open and New shortcuts are written on this platform.
    pub fn show(&mut self, ui: &mut Ui, palette: &Palette, now: u64, hints: (&str, &str)) -> Option<Action> {
        let mut action = self.rename_dialog(ui.ctx(), palette);
        let width = (ui.available_width() - 2.0 * GUTTER).clamp(MIN_CARD, MAX_WIDTH);
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let left = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(left);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(28.0);
                    if let Some(a) = self.header(ui, palette, hints) {
                        action = Some(a);
                    }
                    ui.add_space(18.0);
                    let (searching, submitted) = self.search(ui, palette);
                    ui.add_space(22.0);
                    if let Some(a) = self.grid(ui, width, searching, submitted, palette, now) {
                        action = Some(a);
                    }
                    ui.add_space(28.0);
                    let hint = format!("Open an existing file with {}, or drop a .excalidraw file anywhere", hints.0);
                    ui.vertical_centered(|ui| {
                        let footer = ui
                            .add(
                                Label::new(RichText::new(hint).size(12.5).color(palette.text_weak))
                                    .sense(Sense::click()),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if footer.clicked() {
                            action = Some(Action::OpenDialog);
                        }
                    });
                    ui.add_space(24.0);
                });
            });
        });
        action
    }

    fn header(&mut self, ui: &mut Ui, palette: &Palette, hints: (&str, &str)) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Recent drawings").size(26.0).strong().color(palette.text));
                ui.add_space(2.0);
                ui.label(RichText::new("Pick up where you left off.").size(13.5).color(palette.text_weak));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = Button::new(RichText::new("+  New Drawing").size(14.0).color(Color32::WHITE))
                    .fill(palette.accent)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(vec2(0.0, 34.0));
                if ui.add(button).on_hover_text(format!("New Drawing ({})", hints.1)).clicked() {
                    action = Some(Action::New);
                }
            });
        });
        action
    }

    /// The search field. Returns whether it has the keyboard, and whether Enter was pressed in it
    /// (the field takes that key and lets go of the keyboard).
    fn search(&mut self, ui: &mut Ui, palette: &Palette) -> (bool, bool) {
        let focused = ui.memory(|m| m.has_focus(self.search_id));
        let nothing_focused = ui.memory(|m| m.focused().is_none()) && self.rename.is_none();
        if nothing_focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Slash)) {
            ui.memory_mut(|m| m.request_focus(self.search_id));
        }
        let fill = if focused { palette.hover } else { palette.hover.gamma_multiply(0.7) };
        let mut has_focus = focused;
        let mut submitted = false;
        Frame::new().fill(fill).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 4)).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    paint_magnifier(ui, icon, palette.text_weak);
                    let field = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .id(self.search_id)
                            .frame(false)
                            .hint_text("Search drawings")
                            .font(FontId::proportional(14.0))
                            .text_color(palette.text)
                            .margin(Margin::symmetric(4, 6))
                            .desired_width(ui.available_width() - 28.0),
                    );
                    if field.changed() {
                        self.selected = None;
                    }
                    has_focus = field.has_focus();
                    submitted = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if has_focus && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                        self.query.clear();
                        field.surrender_focus();
                    }
                    if !has_focus {
                        let (key, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        ui.painter().rect_stroke(
                            key,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, palette.separator),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            key.center(),
                            Align2::CENTER_CENTER,
                            "/",
                            FontId::proportional(11.0),
                            palette.text_weak,
                        );
                    }
                });
            },
        );
        (has_focus, submitted)
    }

    #[allow(clippy::too_many_arguments)]
    fn grid(
        &mut self,
        ui: &mut Ui,
        width: f32,
        searching: bool,
        submitted: bool,
        palette: &Palette,
        now: u64,
    ) -> Option<Action> {
        let matches: Vec<usize> = ranked_matches(&self.items, &self.query).collect();
        let with_new = self.query.trim().is_empty();
        if matches.is_empty() && !with_new {
            ui.label(RichText::new("No matching drawings").size(13.0).color(palette.text_weak));
            return None;
        }
        let count = matches.len() + usize::from(with_new);
        let columns = (((width + GAP) / (MIN_CARD + GAP)).floor() as usize).max(1);
        let card_w = (width - GAP * (columns - 1) as f32) / columns as f32;
        let card_h = INSET + card_w * THUMB_RATIO + CAPTION;
        let rows = count.div_ceil(columns);
        let (grid, _) = ui.allocate_exact_size(
            vec2(width, rows as f32 * card_h + rows.saturating_sub(1) as f32 * GAP),
            Sense::hover(),
        );
        let card_rect = |i: usize| {
            let (row, col) = (i / columns, i % columns);
            Rect::from_min_size(
                pos2(grid.left() + col as f32 * (card_w + GAP), grid.top() + row as f32 * (card_h + GAP)),
                vec2(card_w, card_h),
            )
        };

        // Keyboard: Down leaves the search field for the grid, arrows move, Enter opens.
        let mut open_selected = false;
        let typing_elsewhere = !searching && ui.memory(|m| m.focused().is_some());
        if self.rename.is_none() && !typing_elsewhere {
            let columns = columns as isize;
            let step = ui.input_mut(|i| {
                let mut step = 0;
                if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    step = columns;
                }
                if !searching {
                    if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                        step = -columns;
                    }
                    if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                        step = 1;
                    }
                    if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                        step = -1;
                    }
                }
                open_selected = i.consume_key(Modifiers::NONE, Key::Enter);
                step
            });
            if step != 0 {
                if searching {
                    ui.memory_mut(|m| m.surrender_focus(self.search_id));
                    self.selected = Some(0);
                } else {
                    let next = self.selected.map_or(0, |s| (s as isize + step).clamp(0, count as isize - 1));
                    self.selected = Some(next as usize);
                }
                if let Some(s) = self.selected {
                    ui.scroll_to_rect(card_rect(s), None);
                }
            }
        }
        if submitted && !self.query.trim().is_empty() {
            open_selected = true;
            self.selected = Some(self.selected.unwrap_or(0));
        }
        self.selected = self.selected.filter(|&s| s < count);

        let mut action = None;
        for (slot, &index) in matches.iter().enumerate() {
            let rect = card_rect(slot);
            let selected = self.selected == Some(slot);
            if let Some(a) = self.card(ui, rect, index, selected, palette, now) {
                action = Some(a);
            }
            if open_selected && selected && !self.items[index].missing {
                action = Some(Action::Open(self.items[index].path.clone()));
            }
        }
        if with_new {
            let slot = matches.len();
            let selected = self.selected == Some(slot);
            if new_card(ui, card_rect(slot), selected, palette).clicked() || (open_selected && selected) {
                action = Some(Action::New);
            }
        }
        action
    }

    fn card(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        index: usize,
        selected: bool,
        palette: &Palette,
        now: u64,
    ) -> Option<Action> {
        let item = &self.items[index];
        let path = item.path.clone();
        let missing = item.missing;
        let response = ui.interact(rect, Id::new(("card", &path)), Sense::click());
        let response = if missing { response } else { response.on_hover_cursor(CursorIcon::PointingHand) };
        let thumb_rect = Rect::from_min_size(
            rect.min + vec2(INSET, INSET),
            vec2(rect.width() - 2.0 * INSET, (rect.width() - 2.0 * INSET) * THUMB_RATIO),
        );
        let menu_rect = Rect::from_center_size(
            pos2(rect.right() - 8.0 - MENU_BUTTON / 2.0, thumb_rect.bottom() + 8.0 + MENU_BUTTON / 2.0),
            vec2(MENU_BUTTON, MENU_BUTTON),
        );
        let menu = ui
            .interact(menu_rect, Id::new(("card-menu", &path)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hovered = response.hovered() || menu.hovered();

        // The card.
        let painter = ui.painter();
        let stroke = if selected {
            Stroke::new(2.0_f32, palette.accent)
        } else if hovered && !missing {
            Stroke::new(1.0_f32, palette.text_weak)
        } else {
            Stroke::new(1.0_f32, palette.separator)
        };
        painter.rect(rect, CornerRadius::same(10), palette.card, stroke, StrokeKind::Inside);

        // The thumbnail.
        let radius = CornerRadius::same(6);
        let placeholder = |text: &str, fill: Color32| {
            painter.rect_filled(thumb_rect, radius, fill);
            painter.text(
                thumb_rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(12.0),
                palette.text_weak,
            );
        };
        if missing {
            placeholder("File not found", palette.hover);
        } else {
            match self.thumbs.get(&path) {
                Thumb::Ready(texture, background) => {
                    painter.rect_filled(thumb_rect, radius, *background);
                    let size = texture.size_vec2();
                    let scale = (thumb_rect.width() / size.x).min(thumb_rect.height() / size.y);
                    let image_rect = Rect::from_center_size(thumb_rect.center(), size * scale);
                    Image::new(texture).corner_radius(radius).paint_at(ui, image_rect);
                }
                Thumb::Loading => placeholder("", palette.hover),
                Thumb::Empty => placeholder("Empty drawing", Color32::WHITE),
                Thumb::Failed => placeholder("Can't read this file", palette.hover),
            }
        }

        // The caption.
        let painter = ui.painter();
        let (text, weak) =
            if missing { (palette.text_weak, palette.text_weak) } else { (palette.text, palette.text_weak) };
        let left = rect.left() + INSET + 4.0;
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let name_width = menu_rect.left() - 6.0 - left;
        painter.galley(pos2(left, thumb_rect.bottom() + 10.0), line(ui, name, 13.5, text, name_width), text);
        let age = if missing { "missing".to_string() } else { format_age(self.items[index].opened, now) };
        let age_galley = line(ui, age, 11.5, weak, 100.0);
        let age_pos = pos2(rect.right() - 12.0 - age_galley.size().x, thumb_rect.bottom() + 29.0);
        let folder = path.parent().map(|p| tidy(self.home.as_deref(), p)).unwrap_or_default();
        let folder_width = age_pos.x - 8.0 - left;
        painter.galley(pos2(left, thumb_rect.bottom() + 29.0), line(ui, folder, 11.5, weak, folder_width), weak);
        painter.galley(age_pos, age_galley, weak);

        // The menu button: three dots.
        let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&menu));
        if menu.hovered() || open {
            painter.rect_filled(menu_rect, CornerRadius::same(5), palette.hover);
        }
        if hovered || open || selected {
            for dx in [-5.0, 0.0, 5.0] {
                painter.circle_filled(menu_rect.center() + vec2(dx, 0.0), 1.5, palette.text_weak);
            }
        }

        let mut action = None;
        Popup::menu(&menu).width(190.0).show(|ui| action = self.card_menu(ui, &path, missing));
        response.context_menu(|ui| {
            if let Some(a) = self.card_menu(ui, &path, missing) {
                action = Some(a);
            }
        });
        if response.clicked() && !missing && !menu.clicked() {
            action = Some(Action::Open(path));
        }
        action
    }

    fn card_menu(&mut self, ui: &mut Ui, path: &Path, missing: bool) -> Option<Action> {
        let mut action = None;
        if !missing {
            if ui.button("Open").clicked() {
                action = Some(Action::Open(path.to_path_buf()));
            }
            let reveal = if cfg!(target_os = "macos") { "Reveal in Finder" } else { "Show in Folder" };
            if ui.button(reveal).clicked() {
                action = Some(Action::Reveal(path.to_path_buf()));
            }
            if ui.button("Rename…").clicked() {
                self.rename = Some(Rename { path: path.to_path_buf(), name: crate::app::display_stem(path) });
            }
            if ui.button("Duplicate").clicked() {
                action = Some(Action::Duplicate(path.to_path_buf()));
            }
            ui.separator();
        }
        if ui.button("Remove from Recents").clicked() {
            action = Some(Action::Remove(path.to_path_buf()));
        }
        action
    }

    fn rename_dialog(&mut self, ctx: &Context, palette: &Palette) -> Option<Action> {
        let rename = self.rename.as_mut()?;
        let mut confirm = false;
        let mut cancel = false;
        let frame = Frame::new()
            .fill(palette.content)
            .stroke(Stroke::new(1.0_f32, palette.separator))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(16));
        let modal = Modal::new(Id::new("rename")).frame(frame).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Rename drawing").size(15.0).strong().color(palette.text));
            ui.add_space(10.0);
            let field = ui.add(
                TextEdit::singleline(&mut rename.name)
                    .font(FontId::proportional(14.0))
                    .margin(Margin::symmetric(8, 6))
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            confirm = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = Button::new(RichText::new("Rename").color(Color32::WHITE)).fill(palette.accent);
                confirm |= ui.add(ok).clicked();
                cancel |= ui.button("Cancel").clicked();
            });
        });
        if modal.should_close() || cancel {
            self.rename = None;
            return None;
        }
        if confirm {
            let rename = self.rename.take()?;
            let name = rename.name.trim().to_string();
            return (!name.is_empty()).then_some(Action::Rename { from: rename.path, name });
        }
        None
    }
}

/// The last card: a dashed outline with a plus.
fn new_card(ui: &mut Ui, rect: Rect, selected: bool, palette: &Palette) -> Response {
    let response = ui.interact(rect, Id::new("new-card"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(10), palette.hover.gamma_multiply(0.5));
    }
    let color = if selected { palette.accent } else { palette.text_weak.gamma_multiply(0.7) };
    let r = rect.shrink(1.0);
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    let outline = Shape::dashed_line(&corners, Stroke::new(1.2_f32, color), 6.0, 4.0);
    painter.extend(outline);

    let c = rect.center() - vec2(0.0, 18.0);
    let tile = Rect::from_center_size(c, vec2(36.0, 36.0));
    painter.rect_filled(tile, CornerRadius::same(8), palette.hover);
    let ink = Stroke::new(1.6_f32, palette.text);
    painter.line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], ink);
    painter.line_segment([c - vec2(0.0, 7.0), c + vec2(0.0, 7.0)], ink);
    painter.text(
        tile.center_bottom() + vec2(0.0, 14.0),
        Align2::CENTER_TOP,
        "New Drawing",
        FontId::proportional(14.0),
        palette.text,
    );
    painter.text(
        tile.center_bottom() + vec2(0.0, 34.0),
        Align2::CENTER_TOP,
        "Start with a blank canvas",
        FontId::proportional(11.5),
        palette.text_weak,
    );
    response
}

fn paint_magnifier(ui: &Ui, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let c = rect.center() - vec2(1.5, 1.5);
    ui.painter().circle_stroke(c, 5.0, stroke);
    ui.painter().line_segment([c + vec2(3.6, 3.6), c + vec2(7.0, 7.0)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::TempDir;

    fn frame(ctx: &Context, gallery: &mut Gallery, events: Vec<eframe::egui::Event>) -> Option<Action> {
        let raw = eframe::egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0))),
            events,
            ..Default::default()
        };
        let mut action = None;
        let _ = ctx.run(raw, |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                action = gallery.show(ui, &crate::theme::palette(true), 1_000, ("Ctrl+O", "Ctrl+N"));
            });
        });
        action
    }

    fn click(at: eframe::egui::Pos2) -> Vec<eframe::egui::Event> {
        let button = eframe::egui::PointerButton::Primary;
        let modifiers = Modifiers::NONE;
        vec![
            eframe::egui::Event::PointerMoved(at),
            eframe::egui::Event::PointerButton { pos: at, button, pressed: true, modifiers },
            eframe::egui::Event::PointerButton { pos: at, button, pressed: false, modifiers },
        ]
    }

    fn key(key: Key) -> Vec<eframe::egui::Event> {
        vec![eframe::egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    }

    /// Clicks, then runs one more frame (egui reports some clicks a frame late).
    fn click_and_settle(ctx: &Context, gallery: &mut Gallery, at: eframe::egui::Pos2) -> Option<Action> {
        frame(ctx, gallery, click(at)).or_else(|| frame(ctx, gallery, vec![]))
    }

    fn setup(name: &str) -> (TempDir, PathBuf, PathBuf, Gallery, Context) {
        let dir = TempDir::new(name);
        let present = dir.0.join("present.excalidraw");
        std::fs::write(&present, r#"{"elements":[]}"#).unwrap();
        let missing = dir.0.join("gone.excalidraw");
        let mut recents = Recents::default();
        recents.visit(&present, 10);
        recents.visit(&missing, 20);
        let ctx = Context::default();
        let mut gallery = Gallery::new(&ctx, &recents, None);
        frame(&ctx, &mut gallery, vec![]);
        frame(&ctx, &mut gallery, vec![]);
        (dir, present, missing, gallery, ctx)
    }

    #[test]
    fn clicking_a_card_opens_it_but_a_missing_file_does_not() {
        let (_dir, present, missing, mut gallery, ctx) = setup("gallery-click");
        let gone = ctx.read_response(Id::new(("card", &missing))).expect("a card for the missing file").rect;
        assert!(click_and_settle(&ctx, &mut gallery, gone.center()).is_none());
        let card = ctx.read_response(Id::new(("card", &present))).unwrap().rect;
        let opened = click_and_settle(&ctx, &mut gallery, card.center());
        assert!(matches!(&opened, Some(Action::Open(p)) if *p == present));
    }

    #[test]
    fn the_new_drawing_card_and_button_start_one() {
        let (_dir, _, _, mut gallery, ctx) = setup("gallery-new");
        let card = ctx.read_response(Id::new("new-card")).expect("the new drawing card").rect;
        assert!(matches!(click_and_settle(&ctx, &mut gallery, card.center()), Some(Action::New)));
    }

    #[test]
    fn searching_filters_and_enter_opens_the_best_match() {
        let (_dir, present, missing, mut gallery, ctx) = setup("gallery-search");
        frame(&ctx, &mut gallery, key(Key::Slash));
        frame(&ctx, &mut gallery, vec![eframe::egui::Event::Text("pres".into())]);
        assert_eq!(gallery.query, "pres");
        let found: Vec<&Path> =
            ranked_matches(&gallery.items, &gallery.query).map(|i| gallery.items[i].path.as_path()).collect();
        assert_eq!(found, [present.as_path()], "{missing:?} is filtered out");
        let opened = frame(&ctx, &mut gallery, key(Key::Enter));
        assert!(matches!(&opened, Some(Action::Open(p)) if *p == present));
    }

    #[test]
    fn arrow_keys_move_between_cards() {
        let (_dir, present, _, mut gallery, ctx) = setup("gallery-keys");
        frame(&ctx, &mut gallery, key(Key::ArrowRight));
        assert_eq!(gallery.selected, Some(0));
        frame(&ctx, &mut gallery, key(Key::ArrowRight));
        assert_eq!(gallery.selected, Some(1));
        let opened = frame(&ctx, &mut gallery, key(Key::Enter));
        assert!(matches!(&opened, Some(Action::Open(p)) if *p == present));
        frame(&ctx, &mut gallery, key(Key::ArrowRight));
        frame(&ctx, &mut gallery, key(Key::ArrowRight));
        assert_eq!(gallery.selected, Some(2), "the new drawing card, and no further");
    }
}
