//! Groups: selecting whole groups, entering them, Group / Ungroup, and how duplicate, delete,
//! z-order and the eraser treat them.

use super::editing::{doc, rect_json};
use crate::{Document, Point, ZOrder};

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

/// A filled rectangle (so clicking inside hits it) in the given groups, innermost first.
fn rect(id: &str, x: f64, groups: &[&str]) -> String {
    let groups = serde_json::to_string(groups).unwrap();
    rect_json(id, x, 0.0, 100.0, 100.0, "")
        .replace(r#""groupIds":[]"#, &format!(r#""groupIds":{groups}"#))
        .replace(r#""backgroundColor":"transparent""#, r##""backgroundColor":"#ffc9c9""##)
}

fn sorted(ids: &[String]) -> Vec<String> {
    let mut ids = ids.to_vec();
    ids.sort();
    ids
}

fn order(d: &Document) -> Vec<String> {
    d.elements().iter().filter(|e| !e.is_deleted).map(|e| e.id.clone()).collect()
}

/// a and b in group g1 inside g2, c in g2 only, d alone.
fn nested() -> Document {
    doc(&[
        rect("a", 0.0, &["g1", "g2"]),
        rect("b", 200.0, &["g1", "g2"]),
        rect("c", 400.0, &["g2"]),
        rect("d", 600.0, &[]),
    ])
}

#[test]
fn selecting_a_member_selects_its_outermost_group() {
    let mut d = nested();
    d.set_selection(&["a".into()]);
    assert_eq!(sorted(d.selection()), ["a", "b", "c"]);
    assert_eq!(d.selected_group_ids(), ["g2"]);
    // The overlay outlines the group, not its members.
    let overlay = d.selection_overlay(1.0);
    assert!(overlay.outlines.is_empty());
    assert_eq!(overlay.group_outlines.len(), 1);
    let g = overlay.group_outlines[0];
    assert!((g.x + 4.0).abs() < 1e-9 && (g.width - 508.0).abs() < 1e-9, "{g:?}");
    // A loose element next to it gets its own outline.
    d.add_to_selection("d");
    assert_eq!(sorted(d.selection()), ["a", "b", "c", "d"]);
    assert_eq!(d.selection_overlay(1.0).outlines.len(), 1);
}

#[test]
fn double_click_enters_groups_one_level_at_a_time() {
    let mut d = nested();
    d.set_selection(&["a".into()]);
    assert!(d.enter_group_at(p(50.0, 50.0), 1.0));
    assert_eq!(d.editing_group(), Some("g2"));
    assert_eq!(sorted(d.selection()), ["a", "b"], "the group one level down");
    assert_eq!(d.selected_group_ids(), ["g1"]);
    // The overlay shows the inner group and the group being edited.
    assert_eq!(d.selection_overlay(1.0).group_outlines.len(), 2);
    assert!(d.enter_group_at(p(50.0, 50.0), 1.0));
    assert_eq!(d.editing_group(), Some("g1"));
    assert_eq!(d.selection(), ["a"]);
    assert!(d.selected_group_ids().is_empty());
    assert!(!d.enter_group_at(p(50.0, 50.0), 1.0), "nothing further down");
    let overlay = d.selection_overlay(1.0);
    assert_eq!(overlay.outlines.len(), 1, "a is outlined on its own");
    assert_eq!(overlay.group_outlines.len(), 1, "and the group being edited");
    // A press on a sibling keeps editing the group; anything else leaves it.
    d.clear_selection_for_hit(Some("b"));
    d.add_to_selection("b");
    assert_eq!((d.editing_group(), d.selection()), (Some("g1"), &["b".to_string()][..]));
    d.clear_selection_for_hit(Some("d"));
    assert_eq!(d.editing_group(), None);
}

#[test]
fn cmd_click_drills_down_to_the_element() {
    let mut d = nested();
    d.edit_group_for_element("a");
    assert_eq!(d.editing_group(), Some("g1"));
    assert_eq!(d.selection(), ["a"]);
    // Deselecting everything leaves the group.
    d.clear_selection();
    assert_eq!(d.editing_group(), None);
}

#[test]
fn shift_click_on_a_grouped_element_deselects_the_whole_group() {
    let mut d = nested();
    d.set_selection(&["d".into()]);
    d.toggle_selected("a");
    assert_eq!(sorted(d.selection()), ["a", "b", "c", "d"]);
    d.toggle_selected("b");
    assert_eq!(d.selection(), ["d"]);
}

#[test]
fn select_all_takes_groups_and_leaves_the_group_being_edited() {
    let mut d = nested();
    d.edit_group_for_element("a");
    d.select_all();
    assert_eq!(d.editing_group(), None);
    assert_eq!(sorted(&d.selected_group_ids()), ["g2"]);
    assert_eq!(d.selection().len(), 4);
}

#[test]
fn a_group_needs_two_live_members() {
    let mut d = doc(&[rect("a", 0.0, &["g"]), rect("b", 200.0, &[])]);
    d.set_selection(&["a".into()]);
    assert!(d.selected_group_ids().is_empty(), "a group of one is no group");
    assert_eq!(d.selection(), ["a"]);
}

#[test]
fn group_moves_the_members_together_below_the_topmost_and_selects_the_group() {
    let mut d = doc(&[rect("a", 0.0, &[]), rect("x", 200.0, &[]), rect("b", 400.0, &[]), rect("y", 600.0, &[])]);
    d.set_selection(&["a".into(), "b".into()]);
    assert!(d.can_group());
    assert!(d.group_selection());
    let (a, b) = (d.element("a").unwrap().clone(), d.element("b").unwrap().clone());
    assert_eq!(a.group_ids.len(), 1);
    assert_eq!(a.group_ids, b.group_ids);
    assert_eq!(order(&d), ["x", "a", "b", "y"]);
    assert_eq!(d.selected_group_ids(), a.group_ids);
    assert!(!d.can_group(), "already one group");
    assert!(!d.group_selection());
    assert!(d.can_ungroup());
    // Saved as Excalidraw writes it, with fractional indices still in order.
    let raw = d.raw_element("a").unwrap();
    assert_eq!(raw["groupIds"], serde_json::json!(a.group_ids));
    // One undo step for the lot.
    d.undo();
    assert!(d.element("a").unwrap().group_ids.is_empty());
    assert_eq!(order(&d), ["a", "x", "b", "y"]);
}

#[test]
fn grouping_inside_a_group_being_edited_nests_the_new_group() {
    let mut d = nested();
    d.edit_group_for_element("a");
    // Editing g1: select a and b, group them.
    d.add_to_selection("b");
    assert_eq!(sorted(d.selection()), ["a", "b"]);
    assert!(d.group_selection());
    let a = d.element("a").unwrap();
    assert_eq!(a.group_ids.len(), 3);
    assert_eq!(&a.group_ids[1..], ["g1", "g2"], "the new group goes just inside the edited one");
}

#[test]
fn ungroup_removes_the_selected_group_only() {
    let mut d = nested();
    d.set_selection(&["c".into()]);
    assert!(d.ungroup_selection());
    assert_eq!(d.element("a").unwrap().group_ids, ["g1"]);
    assert!(d.element("c").unwrap().group_ids.is_empty());
    // a and b are still a group, and stay selected as one.
    assert_eq!(sorted(d.selection()), ["a", "b", "c"]);
    assert_eq!(d.selected_group_ids(), ["g1"]);
    assert!(d.ungroup_selection());
    assert!(d.element("a").unwrap().group_ids.is_empty());
    assert!(!d.ungroup_selection(), "no group left");
    d.undo();
    d.undo();
    assert_eq!(d.element("a").unwrap().group_ids, ["g1", "g2"]);
}

#[test]
fn duplicating_a_group_gives_the_copies_fresh_group_ids() {
    let mut d = doc(&[rect("a", 0.0, &["g"]), rect("x", 200.0, &[]), rect("b", 400.0, &["g"])]);
    d.set_selection(&["a".into()]);
    let copies = d.duplicate_selection();
    assert_eq!(copies.len(), 2);
    let ids = order(&d);
    // Both copies come right after the group's topmost member.
    assert_eq!(&ids[..3], ["a", "x", "b"]);
    let groups: Vec<Vec<String>> = copies.iter().map(|id| d.element(id).unwrap().group_ids.clone()).collect();
    assert_eq!(groups[0], groups[1]);
    assert_ne!(groups[0], ["g"]);
    assert_eq!(d.selected_group_ids(), groups[0], "the copy is selected as a group");
    assert_eq!(d.element(&copies[0]).unwrap().x, 10.0);

    // Duplicating inside a group being edited keeps the copy in that group.
    let mut d = nested();
    d.edit_group_for_element("a");
    let copy = d.duplicate_selection();
    assert_eq!(d.element(&copy[0]).unwrap().group_ids, ["g1", "g2"]);
    assert_eq!(d.selection(), copy);
}

#[test]
fn deleting_inside_a_group_being_edited_selects_what_is_left() {
    let mut d = doc(&[rect("a", 0.0, &["g1", "g2"]), rect("b", 200.0, &["g1", "g2"]), rect("c", 400.0, &["g2"])]);
    d.edit_group_for_element("a");
    assert!(d.delete_selection());
    // Only b is left in g1: editing moves up to g2, with g2's members selected.
    assert_eq!(d.editing_group(), Some("g2"));
    assert_eq!(d.selection(), ["b"]);
    // Outside any group, delete just deselects.
    let mut d = nested();
    d.set_selection(&["d".into()]);
    assert!(d.delete_selection());
    assert!(d.selection().is_empty());
}

#[test]
fn z_order_steps_over_a_whole_group() {
    let mut d = doc(&[rect("a", 0.0, &["g"]), rect("b", 200.0, &["g"]), rect("x", 400.0, &[])]);
    d.set_selection(&["x".into()]);
    assert!(d.change_z_order(ZOrder::SendBackward));
    assert_eq!(order(&d), ["x", "a", "b"], "one step back passes the whole group");
    // Inside a group being edited, a member stays within the group's range.
    let mut d = doc(&[rect("a", 0.0, &["g"]), rect("b", 200.0, &["g"]), rect("x", 400.0, &[])]);
    d.edit_group_for_element("a");
    assert!(d.change_z_order(ZOrder::BringToFront));
    assert_eq!(order(&d), ["b", "a", "x"]);
    assert!(!d.change_z_order(ZOrder::BringForward), "x is outside the group");
}

#[test]
fn the_eraser_takes_whole_groups() {
    let d = nested();
    assert_eq!(sorted(&d.with_outermost_groups(&["a".into()])), ["a", "b", "c"]);
    assert_eq!(d.with_outermost_groups(&["d".into()]), ["d"]);
}
