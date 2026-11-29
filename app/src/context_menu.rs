//! The canvas' right-click menu: Excalidraw's `ContextMenu.tsx` with the items of `App.tsx`
//! `getContextMenuItems`, restricted to the actions this app has. Right-click on an element (or
//! inside the selection) shows the element menu, on empty canvas the canvas menu; see
//! [`crate::editor::Editor::context_menu_at`] for how the selection changes first.
//!
//! Items are filtered by their action's `predicate` every frame, separators are not doubled, and
//! each item shows its shortcut (`actions/shortcuts.ts`) the way `getShortcutKey` writes it.

use eframe::egui::{Area, Context, Id, Order, Pos2, Rect, ScrollArea};
use excalidraw_edit::{Document, Point};

use crate::ui::{POPOVER_PADDING, island};

/// What the menu was opened on (`getContextMenuItems`' `type`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuKind {
    Canvas,
    Element,
}

/// The menu's items that this app implements.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Cut,
    Copy,
    Paste,
    SelectAll,
    UnlockAll,
    Group,
    Ungroup,
    SendBackward,
    BringForward,
    SendToBack,
    BringToFront,
    Link,
    Duplicate,
    ToggleLock,
    Delete,
    /// `actionToggleGridMode`.
    ToggleGrid,
}

/// A line of the menu.
#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    /// `checked`: the action's `checked(appState)`, shown as a check mark.
    Item {
        action: Action,
        label: String,
        shortcut: String,
        checked: bool,
    },
    Separator,
}

/// An open menu.
#[derive(Clone, Copy, Debug)]
pub struct ContextMenu {
    /// Where it was opened, in window points (its top-left corner).
    pub pos: Pos2,
    /// The same point in the scene: where Paste puts things.
    pub at: Point,
    pub kind: MenuKind,
}

/// `getShortcutKey`: `CtrlOrCmd` is Cmd on macOS and Ctrl elsewhere, Alt is Option on macOS.
fn key(shortcut: &str) -> String {
    if cfg!(target_os = "macos") {
        shortcut.replace("CtrlOrCmd", "Cmd").replace("Alt", "Option")
    } else {
        shortcut.replace("CtrlOrCmd", "Ctrl")
    }
}

impl Action {
    /// The label (`labels.*` in `locales/en.json`).
    fn label(self, doc: &Document) -> String {
        match self {
            Action::Cut => "Cut".into(),
            Action::Copy => "Copy".into(),
            Action::Paste => "Paste".into(),
            Action::SelectAll => "Select all".into(),
            Action::UnlockAll => "Unlock all".into(),
            Action::Group => "Group selection".into(),
            Action::Ungroup => "Ungroup selection".into(),
            Action::SendBackward => "Send backward".into(),
            Action::BringForward => "Bring forward".into(),
            Action::SendToBack => "Send to back".into(),
            Action::BringToFront => "Bring to front".into(),
            // `getContextMenuLabel`
            Action::Link => {
                let has_link = doc
                    .link_subject()
                    .and_then(|id| doc.element(&id).and_then(|e| e.link.clone()))
                    .is_some_and(|l| !l.is_empty());
                if has_link { "Edit link" } else { "Add link" }.into()
            }
            Action::Duplicate => "Duplicate".into(),
            Action::ToggleLock => doc.lock_label().text().into(),
            Action::Delete => "Delete".into(),
            Action::ToggleGrid => "Toggle grid".into(),
        }
    }

    /// Whether the item shows a check mark (its action's `checked`).
    fn checked(self, doc: &Document) -> bool {
        match self {
            Action::ToggleGrid => doc.grid().enabled,
            _ => false,
        }
    }

    /// The shortcut shown on the right (`shortcutMap`).
    fn shortcut(self) -> String {
        let send_to_back = if cfg!(target_os = "macos") { "CtrlOrCmd+Alt+[" } else { "CtrlOrCmd+Shift+[" };
        let bring_to_front = if cfg!(target_os = "macos") { "CtrlOrCmd+Alt+]" } else { "CtrlOrCmd+Shift+]" };
        key(match self {
            Action::Cut => "CtrlOrCmd+X",
            Action::Copy => "CtrlOrCmd+C",
            Action::Paste => "CtrlOrCmd+V",
            Action::SelectAll => "CtrlOrCmd+A",
            Action::UnlockAll => "",
            Action::Group => "CtrlOrCmd+G",
            Action::Ungroup => "CtrlOrCmd+Shift+G",
            Action::SendBackward => "CtrlOrCmd+[",
            Action::BringForward => "CtrlOrCmd+]",
            Action::SendToBack => send_to_back,
            Action::BringToFront => bring_to_front,
            Action::Link => "CtrlOrCmd+K",
            Action::Duplicate => "CtrlOrCmd+D",
            Action::ToggleLock => "CtrlOrCmd+Shift+L",
            Action::Delete => "Delete",
            Action::ToggleGrid => "CtrlOrCmd+'",
        })
    }

    /// Whether the item is shown (its action's `predicate`; none means always).
    fn applies(self, doc: &Document) -> bool {
        match self {
            Action::UnlockAll => doc.can_unlock_all(),
            Action::Group => doc.can_group(),
            Action::Ungroup => doc.can_ungroup(),
            Action::Link => doc.link_subject().is_some(),
            Action::ToggleLock => doc.can_toggle_lock(),
            _ => true,
        }
    }
}

/// `getContextMenuItems` for `kind`, then `ContextMenu`'s filtering: items whose predicate fails
/// are left out, and a separator never starts the menu, follows another or ends it.
pub fn entries(kind: MenuKind, doc: &Document) -> Vec<Entry> {
    use Action::*;
    const SEP: Option<Action> = None;
    let items: &[Option<Action>] = match kind {
        // Excalidraw's canvas menu also has copy as PNG / SVG / text, and the snapping, zen
        // mode, view mode and stats toggles, which this app doesn't have.
        MenuKind::Canvas => &[Some(Paste), SEP, Some(SelectAll), Some(UnlockAll), SEP, Some(ToggleGrid)],
        // Left out for lack of the action: the frame actions, crop, copy as PNG / SVG / text,
        // copy / paste styles, the text binding actions, add to library, flip, the line editor
        // and copy link to element.
        MenuKind::Element => &[
            SEP,
            Some(Cut),
            Some(Copy),
            Some(Paste),
            SEP,
            Some(Group),
            Some(Ungroup),
            SEP,
            Some(SendBackward),
            Some(BringForward),
            Some(SendToBack),
            Some(BringToFront),
            SEP,
            Some(Link),
            SEP,
            Some(Duplicate),
            Some(ToggleLock),
            SEP,
            Some(Delete),
        ],
    };
    let mut out: Vec<Entry> = Vec::new();
    for item in items {
        match item {
            Some(action) if action.applies(doc) => out.push(Entry::Item {
                action: *action,
                label: action.label(doc),
                shortcut: action.shortcut(),
                checked: action.checked(doc),
            }),
            Some(_) => {}
            None if out.last().is_some_and(|e| *e != Entry::Separator) => out.push(Entry::Separator),
            None => {}
        }
    }
    if out.last() == Some(&Entry::Separator) {
        out.pop();
    }
    out
}

/// What showing the menu gave.
pub struct Shown {
    pub chosen: Option<Action>,
    /// Where the menu is on screen.
    pub rect: Rect,
    /// Where its last item was laid out (on screen or scrolled off it).
    #[cfg(test)]
    pub last_row: Rect,
}

/// The gap kept between the menu and the window's edges when the window is short.
const WINDOW_MARGIN: f32 = 8.0;

/// Shows `menu` for `doc` as an island at its position, kept inside the window
/// (`fitInViewport`), in the canvas' theme (`dark`).
pub fn show(ctx: &Context, menu: &ContextMenu, doc: &Document, dark: bool) -> Shown {
    let colors = island::Colors::new(dark);
    let entries = entries(menu.kind, doc);
    let mut chosen = None;
    let mut last_row = Rect::NOTHING;
    let shown = Area::new(Id::new("canvas-context-menu"))
        .order(Order::Foreground)
        .fixed_pos(menu.pos)
        .constrain(true)
        .show(ctx, |ui| {
            island::frame(&colors, POPOVER_PADDING as i8).show(ui, |ui| {
                ui.spacing_mut().item_spacing = eframe::egui::vec2(0.0, 0.0);
                // In a window shorter than the menu, scroll so every item stays reachable. The
                // area offers its last size as room, which would keep a scroll area as small as
                // it ever was: give it the window's room instead.
                let room = ctx.content_rect().height() - 2.0 * f32::from(POPOVER_PADDING) - 2.0 * WINDOW_MARGIN;
                ui.set_max_height(room.max(80.0));
                ScrollArea::vertical().show(ui, |ui| {
                    for entry in &entries {
                        match entry {
                            Entry::Item { action, label, shortcut, checked } => {
                                let danger = *action == Action::Delete;
                                let row = island::menu_item_checked(ui, &colors, label, shortcut, danger, *checked);
                                if row.clicked() {
                                    chosen = Some(*action);
                                }
                                last_row = row.rect;
                            }
                            Entry::Separator => island::menu_separator(ui, &colors),
                        }
                    }
                });
            });
        });
    #[cfg(not(test))]
    let _ = last_row;
    Shown {
        chosen,
        rect: shown.response.rect,
        #[cfg(test)]
        last_row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(entries: &[Entry]) -> Vec<&str> {
        entries
            .iter()
            .map(|e| match e {
                Entry::Item { label, .. } => label.as_str(),
                Entry::Separator => "---",
            })
            .collect()
    }

    fn doc(locked: bool) -> Document {
        let rect = |id: &str, x: u32| {
            format!(
                r##"{{"id":"{id}","type":"rectangle","x":{x},"y":0,"width":100,"height":100,"angle":0,
                "strokeColor":"#1e1e1e","backgroundColor":"#ffc9c9","fillStyle":"solid","strokeWidth":2,
                "strokeStyle":"solid","roughness":0,"opacity":100,"groupIds":[],"frameId":null,"roundness":null,
                "seed":1,"version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,
                "link":null,"locked":{locked}}}"##
            )
        };
        let json = format!(
            r#"{{"type":"excalidraw","version":2,"elements":[{},{}],"appState":{{}}}}"#,
            rect("a", 0),
            rect("b", 200)
        );
        Document::load_str(&json).unwrap()
    }

    #[test]
    fn the_element_menu_follows_excalidraws_order_and_predicates() {
        let mut d = doc(false);
        d.set_selection(&["a".into()]);
        assert_eq!(
            labels(&entries(MenuKind::Element, &d)),
            [
                "Cut",
                "Copy",
                "Paste",
                "---",
                "Send backward",
                "Bring forward",
                "Send to back",
                "Bring to front",
                "---",
                "Add link",
                "---",
                "Duplicate",
                "Lock",
                "---",
                "Delete"
            ]
        );
        // Two selected: Group appears, Add link (one element only) goes.
        d.set_selection(&["a".into(), "b".into()]);
        let two = labels(&entries(MenuKind::Element, &d)).join(",");
        assert!(two.contains("Paste,---,Group selection,---,Send backward"), "{two}");
        assert!(!two.contains("link"), "{two}");
        assert!(two.contains("Lock all"), "{two}");
        // Grouped: Ungroup instead of Group.
        d.group_selection();
        let grouped = labels(&entries(MenuKind::Element, &d)).join(",");
        assert!(grouped.contains("Ungroup selection") && !grouped.contains("Group selection"), "{grouped}");
        // A link: Edit link.
        d.set_selection(&["a".into()]);
        d.ungroup_selection();
        d.set_selection(&["a".into()]);
        d.set_link("a", "https://excalidraw.com");
        assert!(labels(&entries(MenuKind::Element, &d)).contains(&"Edit link"));
    }

    #[test]
    fn the_canvas_menu_offers_unlock_all_only_with_nothing_selected_and_something_locked() {
        let d = doc(false);
        assert_eq!(labels(&entries(MenuKind::Canvas, &d)), ["Paste", "---", "Select all", "---", "Toggle grid"]);
        let mut d = doc(true);
        assert_eq!(
            labels(&entries(MenuKind::Canvas, &d)),
            ["Paste", "---", "Select all", "Unlock all", "---", "Toggle grid"]
        );
        d.set_selection(&["a".into()]);
        assert_eq!(labels(&entries(MenuKind::Canvas, &d)), ["Paste", "---", "Select all", "---", "Toggle grid"]);
    }

    #[test]
    fn toggle_grid_is_checked_while_the_grid_is_on() {
        let mut d = doc(false);
        let grid_item = |d: &Document| {
            entries(MenuKind::Canvas, d).into_iter().find_map(|e| match e {
                Entry::Item { action: Action::ToggleGrid, checked, shortcut, .. } => Some((checked, shortcut)),
                _ => None,
            })
        };
        let mac = cfg!(target_os = "macos");
        assert_eq!(grid_item(&d), Some((false, if mac { "Cmd+'" } else { "Ctrl+'" }.to_string())));
        d.toggle_grid_mode();
        assert!(grid_item(&d).unwrap().0);
    }

    #[test]
    fn shortcuts_are_written_like_excalidraw() {
        let mac = cfg!(target_os = "macos");
        assert_eq!(Action::Copy.shortcut(), if mac { "Cmd+C" } else { "Ctrl+C" });
        assert_eq!(Action::SendToBack.shortcut(), if mac { "Cmd+Option+[" } else { "Ctrl+Shift+[" });
        assert_eq!(Action::Delete.shortcut(), "Delete");
        assert_eq!(Action::UnlockAll.shortcut(), "");
    }

    /// Lays the element menu out at (100, 100) in a window of `size` for a few frames, scrolling the
    /// wheel by `wheel` points over it from the second frame on.
    fn lay_out(ctx: &Context, size: eframe::egui::Vec2, wheel: f32) -> Shown {
        let mut d = doc(false);
        d.set_selection(&["a".into()]);
        let menu =
            ContextMenu { pos: eframe::egui::pos2(100.0, 100.0), at: Point::new(0.0, 0.0), kind: MenuKind::Element };
        let mut shown = None;
        for i in 0..30 {
            let mut events = Vec::new();
            if i > 0 && wheel != 0.0 {
                events.push(eframe::egui::Event::PointerMoved(eframe::egui::pos2(200.0, size.y / 2.0)));
                if i == 1 {
                    events.push(eframe::egui::Event::MouseWheel {
                        unit: eframe::egui::MouseWheelUnit::Point,
                        delta: eframe::egui::vec2(0.0, -wheel),
                        modifiers: eframe::egui::Modifiers::NONE,
                    });
                }
            }
            let raw = eframe::egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(f64::from(i) / 10.0),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| shown = Some(show(ctx, &menu, &d, false)));
        }
        shown.unwrap()
    }

    #[test]
    fn the_menu_is_its_full_size_when_it_fits_and_scrolls_when_it_does_not() {
        let ctx = Context::default();
        crate::ui::install_fonts(&ctx);
        // 1280 x 900: what it was before it could scroll, its rows and separators in the padding
        // and the one-point ring.
        let big = lay_out(&ctx, eframe::egui::vec2(1280.0, 900.0), 0.0);
        let mut d = doc(false);
        d.set_selection(&["a".into()]);
        let rows: f32 =
            entries(MenuKind::Element, &d).iter().map(|e| if matches!(e, Entry::Separator) { 9.0 } else { 32.0 }).sum();
        let edge = 2.0 * f32::from(POPOVER_PADDING) + 2.0;
        assert_eq!(
            big.rect,
            Rect::from_min_size(
                eframe::egui::pos2(100.0, 100.0),
                eframe::egui::vec2(island::MENU_WIDTH + edge, rows + edge)
            )
        );
        assert!(big.rect.contains_rect(big.last_row));

        // 500 x 360: inside the window, and Delete, the last row, is scrolled to.
        let ctx = Context::default();
        crate::ui::install_fonts(&ctx);
        let small = lay_out(&ctx, eframe::egui::vec2(500.0, 360.0), 0.0);
        assert!(small.rect.min.y >= 0.0 && small.rect.max.y <= 360.0, "{:?}", small.rect);
        assert_eq!(small.rect.width(), big.rect.width(), "rows as wide as before");
        assert!(small.last_row.min.y > 360.0, "not shown before scrolling: {:?}", small.last_row);
        let scrolled = lay_out(&ctx, eframe::egui::vec2(500.0, 360.0), 1000.0);
        assert!(scrolled.rect.contains_rect(scrolled.last_row), "{:?} in {:?}", scrolled.last_row, scrolled.rect);
    }
}
