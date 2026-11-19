//! The ⌘K palette of recent files (the start screen shows them as a gallery).
//!
//! Type to filter: every space-separated word of the query must match the file. Matches are
//! grouped by how well their worst word matches (name prefix, then name, then path, then
//! scattered letters of the name); within a group, files keep their most-recent-first order.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Galley, Id, Key, Margin, Modal, Modifiers, Rect, RichText,
    ScrollArea, Sense, Shadow, Stroke, TextEdit, Ui, pos2, text::LayoutJob, vec2,
};

use crate::recents::Recents;
use crate::theme::Palette;

const ID: &str = "quick_open";
const WIDTH: f32 = 560.0;
/// Below the tab strip and the toolbar.
const TOP: f32 = 112.0;
const SEARCH_HEIGHT: f32 = 44.0;
const ROW_HEIGHT: f32 = 40.0;
const MAX_PALETTE_ROWS: usize = 12;
/// Room on the right of a row for when it was opened.
const AGE_WIDTH: f32 = 84.0;
const REMOVE_SIZE: f32 = 22.0;

pub struct Item {
    pub path: PathBuf,
    /// Unix seconds.
    pub opened: u64,
    /// The file is gone from disk.
    pub missing: bool,
}

pub enum Action {
    Open(PathBuf),
    /// Forget a file.
    Remove(PathBuf),
    Dismiss,
}

pub struct Picker {
    query: String,
    selected: usize,
    items: Vec<Item>,
    /// Shown with `~` in place of the home folder.
    home: Option<PathBuf>,
}

impl Picker {
    pub fn new(recents: &Recents) -> Self {
        let mut picker = Self {
            query: String::new(),
            selected: 0,
            items: Vec::new(),
            home: std::env::var_os("HOME").map(PathBuf::from),
        };
        picker.refresh(recents);
        picker
    }

    /// Re-reads the recents list and which files still exist, keeping the query.
    pub fn refresh(&mut self, recents: &Recents) {
        self.items = recents
            .entries()
            .iter()
            .map(|e| Item { path: e.path.clone(), opened: e.opened, missing: !e.path.exists() })
            .collect();
    }

    /// The ⌘K palette: a modal over whatever is showing. `Some(Dismiss)` when it should close.
    pub fn palette(&mut self, ctx: &Context, palette: &Palette, now: u64) -> Option<Action> {
        let width = WIDTH.min(ctx.content_rect().width() - 32.0);
        let area = Modal::default_area(Id::new(ID)).anchor(Align2::CENTER_TOP, vec2(0.0, TOP));
        let frame = Frame::new()
            .fill(palette.content)
            .stroke(Stroke::new(1.0_f32, palette.separator))
            .corner_radius(CornerRadius::same(12))
            .shadow(Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(60) })
            .inner_margin(Margin { left: 6, right: 6, top: 0, bottom: 6 });
        let modal = Modal::new(Id::new(ID))
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(40))
            .show(ctx, |ui| self.list(ui, width, Some(MAX_PALETTE_ROWS), palette, now));
        if modal.should_close() {
            return Some(Action::Dismiss);
        }
        modal.inner
    }

    /// The filter box and the matching rows. `max_rows` of `None` scrolls through all of them.
    fn list(
        &mut self,
        ui: &mut Ui,
        width: f32,
        max_rows: Option<usize>,
        palette: &Palette,
        now: u64,
    ) -> Option<Action> {
        ui.set_width(width);
        let (down, up, enter) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown) || i.consume_key(Modifiers::CTRL, Key::N),
                i.consume_key(Modifiers::NONE, Key::ArrowUp) || i.consume_key(Modifiers::CTRL, Key::P),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });

        // A quiet search row: magnifier, borderless field, and a hairline under it.
        let (row, _) = ui.allocate_exact_size(vec2(width, SEARCH_HEIGHT), Sense::hover());
        let icon = Rect::from_center_size(pos2(row.left() + 16.0, row.center().y), vec2(16.0, 16.0));
        paint_magnifier(ui, icon, palette.text_weak);
        let font = FontId::proportional(15.0);
        let text_height = ui.fonts_mut(|f| f.row_height(&font));
        let field_rect = Rect::from_min_max(
            pos2(icon.right() + 10.0, row.center().y - text_height / 2.0),
            pos2(row.right() - 10.0, row.center().y + text_height / 2.0),
        );
        let field = ui.put(
            field_rect,
            TextEdit::singleline(&mut self.query)
                .frame(false)
                .hint_text("Search recent drawings")
                .font(font)
                .text_color(palette.text)
                .margin(Margin::ZERO)
                .desired_width(field_rect.width()),
        );
        field.request_focus();
        if field.changed() {
            self.selected = 0;
        }
        ui.painter().hline(row.left() - 6.0..=row.right() + 6.0, row.bottom(), Stroke::new(1.0_f32, palette.separator));
        ui.add_space(6.0);

        let matches: Vec<usize> = ranked_matches(&self.items, &self.query).collect();
        if matches.is_empty() {
            let text = if self.items.is_empty() { "Files you open will appear here" } else { "No matching files" };
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new(text).color(palette.text_weak).size(12.5));
            });
            ui.add_space(6.0);
            return None;
        }
        let moved = (down || up) && matches.len() > 1;
        if down {
            self.selected = (self.selected + 1).min(matches.len() - 1);
        }
        if up {
            self.selected = self.selected.saturating_sub(1);
        }
        self.selected = self.selected.min(matches.len() - 1);

        let mut action = None;
        let pointer_moved = ui.input(|i| i.pointer.delta() != vec2(0.0, 0.0));
        let mut rows = |ui: &mut Ui| {
            for (row, &index) in matches.iter().take(max_rows.unwrap_or(usize::MAX)).enumerate() {
                let item = &self.items[index];
                let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
                if response.hovered() && pointer_moved {
                    self.selected = row;
                }
                let selected = row == self.selected;
                if selected && moved {
                    ui.scroll_to_rect(rect, None);
                }
                // The remove button covers the right end of the row, so it is hit-tested first.
                let show_remove = item.missing || response.hovered();
                let remove_rect = Rect::from_center_size(
                    pos2(rect.right() - 6.0 - REMOVE_SIZE / 2.0, rect.center().y),
                    vec2(REMOVE_SIZE, REMOVE_SIZE),
                );
                let remove = show_remove.then(|| ui.interact(remove_rect, Id::new(("remove", index)), Sense::click()));
                if remove.as_ref().is_some_and(|r| r.clicked()) {
                    action = Some(Action::Remove(item.path.clone()));
                } else if response.clicked() {
                    action = Some(Action::Open(item.path.clone()));
                }
                self.paint_row(
                    ui,
                    rect,
                    item,
                    selected,
                    remove.as_ref().map(|r| (remove_rect, r.hovered())),
                    palette,
                    now,
                );
            }
        };
        match max_rows {
            Some(_) => rows(ui),
            None => {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| rows(ui));
            }
        }
        action.or_else(|| {
            let selected = matches.get(self.selected).map(|&i| &self.items[i])?;
            enter.then(|| Action::Open(selected.path.clone()))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_row(
        &self,
        ui: &Ui,
        rect: Rect,
        item: &Item,
        selected: bool,
        remove: Option<(Rect, bool)>,
        palette: &Palette,
        now: u64,
    ) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, CornerRadius::same(8), palette.hover);
        }
        let (text, weak) = if item.missing {
            (palette.text_weak.gamma_multiply(0.7), palette.text_weak.gamma_multiply(0.5))
        } else {
            (palette.text, palette.text_weak)
        };
        let text_width = rect.width() - 20.0 - AGE_WIDTH - REMOVE_SIZE;
        let name =
            item.path.file_name().map_or_else(|| item.path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let folder = item.path.parent().map(|p| tidy(self.home.as_deref(), p)).unwrap_or_default();
        let left = rect.left() + 10.0;
        painter.galley(pos2(left, rect.top() + 5.0), line(ui, name, 13.5, text, text_width), text);
        painter.galley(pos2(left, rect.top() + 22.0), line(ui, folder, 11.0, weak, text_width), weak);
        let age = if item.missing { "missing".to_string() } else { format_age(item.opened, now) };
        painter.text(
            pos2(rect.right() - 12.0 - REMOVE_SIZE, rect.center().y),
            Align2::RIGHT_CENTER,
            age,
            FontId::proportional(11.5),
            weak,
        );
        if let Some((remove_rect, hovered)) = remove {
            if hovered {
                painter.rect_filled(remove_rect, CornerRadius::same(5), palette.hover);
            }
            // Drawn, since the default fonts have no ✕.
            let (c, r, ink) = (remove_rect.center(), 4.0, Stroke::new(1.5_f32, text));
            painter.line_segment([c + vec2(-r, -r), c + vec2(r, r)], ink);
            painter.line_segment([c + vec2(-r, r), c + vec2(r, -r)], ink);
        }
    }
}

/// `folder` with `~` in place of the home folder.
pub(crate) fn tidy(home: Option<&Path>, folder: &Path) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

/// A magnifying glass in `rect`, for search fields.
pub(crate) fn paint_magnifier(ui: &Ui, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let c = rect.center() - vec2(1.5, 1.5);
    ui.painter().circle_stroke(c, 5.0, stroke);
    ui.painter().line_segment([c + vec2(3.6, 3.6), c + vec2(7.0, 7.0)], stroke);
}

/// One line of text, cut off with `…` past `width`.
pub(crate) fn line(ui: &Ui, text: String, size: f32, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text, FontId::proportional(size), color);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

/// Indexes of the items matching `query`, best first.
pub(crate) fn ranked_matches<'a>(items: &'a [Item], query: &str) -> impl Iterator<Item = usize> + 'a {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let mut hits: Vec<(u8, usize)> =
        items.iter().enumerate().filter_map(|(i, item)| Some((match_tier(&item.path, &words)?, i))).collect();
    // Stable, so files within a tier stay most-recent first.
    hits.sort_by_key(|(tier, _)| *tier);
    hits.into_iter().map(|(_, i)| i)
}

/// How well `path` matches every word (lower is better), or `None` if some word doesn't match.
fn match_tier(path: &Path, words: &[String]) -> Option<u8> {
    let full = path.to_string_lossy().to_lowercase();
    let name = path.file_name().map_or_else(|| full.clone(), |n| n.to_string_lossy().to_lowercase());
    words.iter().try_fold(0, |worst, word| {
        let tier = if name.starts_with(word.as_str()) {
            0
        } else if name.contains(word.as_str()) {
            1
        } else if full.contains(word.as_str()) {
            2
        } else if is_subsequence(word, &name) {
            3
        } else {
            return None;
        };
        Some(worst.max(tier))
    })
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut rest = haystack.chars();
    needle.chars().all(|c| rest.any(|h| h == c))
}

/// "5 min ago", "yesterday": when a file was opened, for the list.
pub fn format_age(opened: u64, now: u64) -> String {
    const MIN: u64 = 60;
    const HOUR: u64 = 60 * MIN;
    const DAY: u64 = 24 * HOUR;
    let age = now.saturating_sub(opened);
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match age {
        0..MIN => "just now".to_string(),
        MIN..HOUR => format!("{} min ago", age / MIN),
        HOUR..DAY => format!("{} h ago", age / HOUR),
        _ if age < 2 * DAY => "yesterday".to_string(),
        _ if age < 30 * DAY => plural(age / DAY, "day"),
        _ if age < 365 * DAY => plural(age / (30 * DAY), "month"),
        _ => plural(age / (365 * DAY), "year"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(paths: &[&str]) -> Vec<Item> {
        paths.iter().map(|p| Item { path: PathBuf::from(p), opened: 0, missing: false }).collect()
    }

    fn find(paths: &[&str], query: &str) -> Vec<String> {
        let items = items(paths);
        ranked_matches(&items, query).map(|i| items[i].path.display().to_string()).collect()
    }

    #[test]
    fn empty_query_keeps_recency_order() {
        assert_eq!(find(&["/b.excalidraw", "/a.excalidraw"], ""), ["/b.excalidraw", "/a.excalidraw"]);
    }

    #[test]
    fn better_matches_come_first() {
        let files =
            ["/x/synth-jam.excalidraw", "/jam/notes.excalidraw", "/Jam Session.excalidraw", "/j_a_m.excalidraw"];
        assert_eq!(
            find(&files, "jam"),
            ["/Jam Session.excalidraw", "/x/synth-jam.excalidraw", "/jam/notes.excalidraw", "/j_a_m.excalidraw"]
        );
        assert_eq!(find(&files, "jm"), ["/x/synth-jam.excalidraw", "/Jam Session.excalidraw", "/j_a_m.excalidraw"]);
    }

    #[test]
    fn every_word_must_match() {
        let files = ["/music/layout.excalidraw", "/work/layout.excalidraw", "/music/chords.excalidraw"];
        assert_eq!(find(&files, "music lay"), ["/music/layout.excalidraw"]);
        assert!(find(&files, "zzz").is_empty());
    }

    /// Runs the palette for one frame of synthetic input, returning what it asked for.
    fn frame(ctx: &Context, picker: &mut Picker, events: Vec<eframe::egui::Event>) -> Option<Action> {
        let raw = eframe::egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut action = None;
        let _ = ctx.run(raw, |ctx| {
            action = picker.palette(ctx, &crate::theme::palette(true), 1_000);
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

    #[test]
    fn clicking_a_row_opens_it_and_clicking_the_x_on_a_missing_file_removes_it() {
        use crate::config::tests::TempDir;
        let dir = TempDir::new("picker");
        let present = dir.0.join("present.excalidraw");
        std::fs::write(&present, "{}").unwrap();
        let missing = dir.0.join("gone.excalidraw");
        let mut recents = Recents::default();
        recents.visit(&present, 10);
        recents.visit(&missing, 20); // newest first, so the missing file is the first row

        let ctx = Context::default();
        let mut picker = Picker::new(&recents);
        assert!(picker.items[0].missing && !picker.items[1].missing);
        // The modal sizes itself over its first frames.
        for _ in 0..4 {
            frame(&ctx, &mut picker, vec![]);
        }

        let x = ctx.read_response(Id::new(("remove", 0))).expect("missing files show a remove button").rect;
        let action = frame(&ctx, &mut picker, click(x.center()));
        let action = action.or_else(|| frame(&ctx, &mut picker, vec![]));
        assert!(matches!(&action, Some(Action::Remove(p)) if *p == missing), "got a different action");

        // A click on the left of the second row opens it.
        let row = ctx.read_response(Id::new(("remove", 0))).unwrap().rect;
        let second = pos2(row.left() - 300.0, row.center().y + ROW_HEIGHT);
        let mut opened = frame(&ctx, &mut picker, click(second));
        opened = opened.or_else(|| frame(&ctx, &mut picker, vec![]));
        assert!(matches!(&opened, Some(Action::Open(p)) if *p == present), "got a different action");
    }

    #[test]
    fn ages_read_naturally() {
        let now = 100_000_000;
        assert_eq!(format_age(now, now), "just now");
        assert_eq!(format_age(now + 100, now), "just now", "clock skew doesn't go negative");
        assert_eq!(format_age(now - 59, now), "just now");
        assert_eq!(format_age(now - 60, now), "1 min ago");
        assert_eq!(format_age(now - 59 * 60, now), "59 min ago");
        assert_eq!(format_age(now - 3 * 3600, now), "3 h ago");
        assert_eq!(format_age(now - 30 * 3600, now), "yesterday");
        assert_eq!(format_age(now - 3 * 86_400, now), "3 days ago");
        assert_eq!(format_age(now - 45 * 86_400, now), "1 month ago");
        assert_eq!(format_age(now - 200 * 86_400, now), "6 months ago");
        assert_eq!(format_age(now - 800 * 86_400, now), "2 years ago");
    }
}
