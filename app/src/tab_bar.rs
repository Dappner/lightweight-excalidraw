//! Chrome-style tab strip, drawn in the (transparent) macOS title bar. Ported from
//! lightweight-pdf-viewer's, without dragging tabs out into windows of their own.
//!
//! Tabs shrink to [`MIN_TAB`] and then scroll horizontally (trackpad or wheel over the strip).
//! Dragging a tab reorders it. Right-clicking a tab shows its file in Finder, copies its path or
//! closes tabs. A tab whose autosave is paused by a conflict shows a dot in place of its close
//! button until hovered. The `+` after the tabs opens a menu: new drawing, open, open recent.
//! Once a new version is downloaded, an update button sits at the right end of the strip.

use std::path::PathBuf;

use eframe::egui::{
    Button, CornerRadius, FontId, Painter, Popup, Rect, Response, Sense, Stroke, Ui, ViewportCommand, pos2,
    text::LayoutJob, vec2,
};

use crate::app::Command;
use crate::theme::Palette;
use crate::ui::chrome;

pub const HEIGHT: f32 = 30.0;
/// Room for the traffic-light window buttons, which sit over the strip on macOS.
const LEADING: f32 = if cfg!(target_os = "macos") { 78.0 } else { 8.0 };
/// macOS draws the traffic lights centred ~16pt below the window's top edge; tabs are
/// centred on the same line so titles, close buttons and `+` align with them.
const TRAFFIC_LIGHT_CENTER_Y: f32 = 16.0;
const TAB_TOP: f32 = 2.0 * TRAFFIC_LIGHT_CENTER_Y - HEIGHT;
const MIN_TAB: f32 = 110.0;
const MAX_TAB: f32 = 220.0;
const PLUS_WIDTH: f32 = 36.0;
const TRAILING: f32 = 12.0;
/// The update button's slot at the right end of the strip.
const UPDATE_WIDTH: f32 = 32.0;

/// What a tab shows.
pub struct Label {
    /// Stays the same while the tab is open (reloads included).
    pub id: u64,
    pub title: String,
    pub path: PathBuf,
    /// Edits not written to the file (autosave paused by a conflict).
    pub unsaved: bool,
}

pub enum Action {
    Select(usize),
    Close(usize),
    /// Closes every tab but this one.
    CloseOthers(usize),
    /// Shows the tab's file in Finder.
    Reveal(usize),
    Move {
        from: usize,
        to: usize,
    },
    Run(Command),
}

/// `scroll` is the strip's horizontal scroll offset, kept by the caller between frames. `update`:
/// the version that is downloaded and ready to install, if any.
pub fn show(
    ui: &mut Ui,
    tabs: &[Label],
    active: usize,
    scroll: &mut f32,
    palette: &Palette,
    update: Option<&str>,
) -> Option<Action> {
    let bar = ui.max_rect();
    let mut action = None;

    // Empty areas of the strip move the window, like a native title bar.
    let background = ui.interact(bar, ui.id().with("drag"), Sense::click_and_drag());
    if background.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if background.double_clicked() {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    ui.painter().rect_filled(bar, 0.0, palette.chrome);

    let n = tabs.len();
    let (area, tab_width) = strip(bar, n, update.is_some());
    let total = tab_width * n as f32;
    let max_scroll = (total - area.width()).max(0.0);

    if let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
        && area.contains(pointer)
    {
        let delta = ui.input(|i| i.smooth_scroll_delta);
        *scroll -= delta.x + delta.y;
    }
    let active_id = tabs.get(active).map(|t| t.id);
    let last_active_key = ui.id().with("last_active");
    if ui.data(|d| d.get_temp::<Option<u64>>(last_active_key)) != Some(active_id) {
        // Bring a newly active tab fully into view.
        let left = active as f32 * tab_width;
        *scroll = scroll.max(left + tab_width - area.width()).min(left);
        ui.data_mut(|d| d.insert_temp(last_active_key, active_id));
    }
    *scroll = scroll.clamp(0.0, max_scroll);
    let scroll = *scroll;

    let slot = |i: usize| {
        Rect::from_min_size(
            pos2(area.left() - scroll + i as f32 * tab_width, area.top()),
            vec2(tab_width, area.height()),
        )
    };

    // Register all interactions before painting; close buttons last so they win hit-tests.
    let responses: Vec<Response> = tabs
        .iter()
        .enumerate()
        .map(|(i, tab)| ui.interact(slot(i).intersect(area), ui.id().with(("tab", tab.id)), Sense::click_and_drag()))
        .collect();
    let closes: Vec<Response> = tabs
        .iter()
        .enumerate()
        .map(|(i, tab)| {
            ui.interact(close_rect(slot(i)).intersect(area), ui.id().with(("close", tab.id)), Sense::click())
        })
        .collect();

    let grab_key = ui.id().with("grab");
    let pointer_x = ui.input(|i| i.pointer.latest_pos()).map(|p| p.x);
    let mut dragged = None;
    for (i, response) in responses.iter().enumerate() {
        if response.drag_started()
            && let Some(x) = pointer_x
        {
            let pressed_x = ui.input(|input| input.pointer.press_origin()).map_or(x, |p| p.x);
            ui.data_mut(|d| d.insert_temp(grab_key, pressed_x - slot(i).left()));
            // Like browsers, dragging a tab also selects it.
            if i != active {
                action = Some(Action::Select(i));
            }
        }
        if response.dragged()
            && let Some(x) = pointer_x
        {
            let grab = ui.data(|d| d.get_temp::<f32>(grab_key)).unwrap_or(tab_width / 2.0);
            let left = (x - grab).clamp(area.left(), (area.right() - tab_width).max(area.left()));
            let target = (((left + tab_width / 2.0 - (area.left() - scroll)) / tab_width).floor() as usize).min(n - 1);
            if target != i {
                action = Some(Action::Move { from: i, to: target });
            }
            dragged = Some((i, Rect::from_min_size(pos2(left, area.top()), vec2(tab_width, area.height()))));
        }
    }

    let painter = ui.painter_at(area);
    for (i, tab) in tabs.iter().enumerate() {
        if dragged.is_some_and(|(d, _)| d == i) || !slot(i).intersect(area).is_positive() {
            continue;
        }
        let hovered = responses[i].hovered() || closes[i].hovered();
        let separator = i != active && !hovered && i + 1 != active && i + 1 < n;
        paint_tab(&painter, slot(i), tab, i == active, hovered, closes[i].hovered(), separator, palette);
    }
    if let Some((i, rect)) = dragged {
        paint_tab(&painter, rect, &tabs[i], true, true, false, false, palette);
    }

    for (i, (response, close)) in responses.iter().zip(&closes).enumerate() {
        if close.clicked() || response.middle_clicked() {
            action = Some(Action::Close(i));
        } else if response.clicked() {
            action = Some(Action::Select(i));
        }
        response.context_menu(|ui| {
            let reveal = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Folder" };
            if ui.button(reveal).clicked() {
                action = Some(Action::Reveal(i));
            }
            if ui.button("Copy Path").clicked() {
                ui.ctx().copy_text(tabs[i].path.display().to_string());
            }
            ui.separator();
            if ui.button("Close Tab").clicked() {
                action = Some(Action::Close(i));
            }
            if ui.add_enabled(tabs.len() > 1, Button::new("Close Other Tabs")).clicked() {
                action = Some(Action::CloseOthers(i));
            }
        });
    }

    let plus_center = pos2((area.left() - scroll + total).min(area.right()) + PLUS_WIDTH / 2.0, area.center().y);
    let plus = Rect::from_center_size(plus_center, vec2(24.0, 24.0));
    let plus_id = ui.id().with("new");
    // The button stays highlighted while its menu is open.
    let open = Popup::is_id_open(ui.ctx(), plus_id.with("popup"));
    let plus_response = chrome::icon_button(ui, plus, plus_id, open, |painter, rect, color| {
        let (c, stroke) = (rect.center(), Stroke::new(1.4_f32, color));
        painter.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], stroke);
        painter.line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], stroke);
    })
    .on_hover_text("New or open a drawing");
    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    Popup::menu(&plus_response).width(190.0).show(|ui| {
        for (label, key, command) in [
            ("New Drawing…", "N", Command::NewDrawing),
            ("Open…", "O", Command::Open),
            ("Open Recent…", "K", Command::QuickOpen),
        ] {
            if ui.add(Button::new(label).shortcut_text(format!("{cmd}{key}"))).clicked() {
                action = Some(Action::Run(command));
            }
        }
    });

    if let Some(version) = update {
        let center = pos2(bar.right() - TRAILING - UPDATE_WIDTH / 2.0, area.center().y);
        let rect = Rect::from_center_size(center, vec2(24.0, 24.0));
        let accent = palette.accent;
        let response = chrome::icon_button(ui, rect, ui.id().with("update"), false, |painter, rect, _| {
            // tabler `download`: a tray and an arrow into it, in the accent so it reads as news.
            let (c, stroke) = (rect.center(), Stroke::new(1.5_f32, accent));
            painter.line_segment([c + vec2(0.0, -6.0), c + vec2(0.0, 2.0)], stroke);
            painter.line_segment([c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0)], stroke);
            painter.line_segment([c + vec2(3.5, -1.5), c + vec2(0.0, 2.0)], stroke);
            painter.line_segment([c + vec2(-6.0, 3.0), c + vec2(-6.0, 6.0)], stroke);
            painter.line_segment([c + vec2(-6.0, 6.0), c + vec2(6.0, 6.0)], stroke);
            painter.line_segment([c + vec2(6.0, 6.0), c + vec2(6.0, 3.0)], stroke);
        })
        .on_hover_text(format!("Restart to update to {version}"));
        if response.clicked() {
            action = Some(Action::Run(Command::InstallUpdate));
        }
    }

    action
}

/// The tab area of a strip in `bar` holding `n` tabs, and the width of each tab. `update` keeps
/// room for the update button at the right end.
fn strip(bar: Rect, n: usize, update: bool) -> (Rect, f32) {
    let trailing = TRAILING + PLUS_WIDTH + if update { UPDATE_WIDTH } else { 0.0 };
    let area = Rect::from_min_max(
        pos2(bar.left() + LEADING, bar.top() + TAB_TOP),
        pos2((bar.right() - trailing).max(bar.left() + LEADING), bar.bottom()),
    );
    let tab_width = if n == 0 { 0.0 } else { (area.width() / n as f32).clamp(MIN_TAB, MAX_TAB) };
    (area, tab_width)
}

fn close_rect(tab: Rect) -> Rect {
    Rect::from_center_size(pos2(tab.right() - 16.0, tab.center().y), vec2(16.0, 16.0))
}

#[allow(clippy::too_many_arguments)]
fn paint_tab(
    painter: &Painter,
    rect: Rect,
    tab: &Label,
    is_active: bool,
    hovered: bool,
    close_hovered: bool,
    separator: bool,
    palette: &Palette,
) {
    if is_active {
        let radius = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
        painter.rect_filled(rect, radius, palette.content);
    } else if hovered {
        painter.rect_filled(rect.shrink2(vec2(2.0, 3.0)), CornerRadius::same(6), palette.hover);
    }
    if separator {
        let x = rect.right();
        painter.line_segment(
            [pos2(x, rect.top() + 8.0), pos2(x, rect.bottom() - 8.0)],
            Stroke::new(1.0_f32, palette.separator),
        );
    }

    let close = close_rect(rect);
    let title_rect = Rect::from_min_max(pos2(rect.left() + 12.0, rect.top()), pos2(close.left() - 4.0, rect.bottom()));
    let mut job = LayoutJob::simple_singleline(
        tab.title.clone(),
        FontId::proportional(12.5),
        if is_active { palette.text } else { palette.text_weak },
    );
    job.wrap.max_width = title_rect.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    painter.galley(pos2(title_rect.left(), rect.center().y - galley.size().y / 2.0), galley, palette.text);

    if tab.unsaved && !hovered {
        painter.circle_filled(close.center(), 3.5, palette.text_weak);
    } else if is_active || hovered {
        if close_hovered {
            painter.rect_filled(close, CornerRadius::same(4), palette.separator);
        }
        let c = close.center();
        let (d, stroke) = (3.5, Stroke::new(1.3_f32, palette.text_weak));
        painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
        painter.line_segment([c + vec2(d, -d), c + vec2(-d, d)], stroke);
    }
}

/// Where a tab dragged to `to` from `from` leaves the active tab, which follows its document.
pub fn active_after_move(active: usize, from: usize, to: usize) -> usize {
    if active == from {
        to
    } else if from < active && to >= active {
        active - 1
    } else if from > active && to <= active {
        active + 1
    } else {
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    #[test]
    fn the_active_tab_follows_its_document_when_tabs_move() {
        // Tabs a b c d, c active.
        assert_eq!(active_after_move(2, 2, 0), 0, "the active tab itself moved");
        assert_eq!(active_after_move(2, 0, 3), 1, "a tab before it moved past it");
        assert_eq!(active_after_move(2, 3, 1), 3, "a tab after it moved before it");
        assert_eq!(active_after_move(2, 0, 1), 2, "moves elsewhere don't matter");
    }

    #[test]
    fn tabs_shrink_to_fit_then_stop_at_the_minimum() {
        let bar = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, HEIGHT));
        assert_eq!(strip(bar, 1, false).1, MAX_TAB);
        let (area, width) = strip(bar, 6, false);
        assert!((width * 6.0 - area.width()).abs() < 0.01);
        assert_eq!(strip(bar, 40, false).1, MIN_TAB);
    }
}
