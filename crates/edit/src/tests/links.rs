//! Element links (the icon, hit testing it, setting and removing links, where they lead), the
//! context menu's hit test and Lock / Unlock.

use serde_json::Value;

use super::editing::{doc, rect_json};
use crate::{Document, LinkTarget, LockLabel, Point};

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn raw_link(d: &Document, id: &str) -> Value {
    let v: Value = serde_json::from_str(&d.serialize().unwrap()).unwrap();
    v["elements"].as_array().unwrap().iter().find(|e| e["id"] == id).unwrap()["link"].clone()
}

fn filled(id: &str, x: f64, extra: &str) -> String {
    rect_json(id, x, 0.0, 100.0, 100.0, extra)
        .replace(r#""backgroundColor":"transparent""#, r##""backgroundColor":"#ffc9c9""##)
}

#[test]
fn setting_and_removing_a_link_round_trips_and_undoes() {
    let mut d = doc(&[filled("a", 0.0, "")]);
    assert_eq!(raw_link(&d, "a"), Value::Null);
    assert!(d.set_link("a", "  https://excalidraw.com  "));
    assert_eq!(d.element("a").unwrap().link.as_deref(), Some("https://excalidraw.com"), "trimmed");
    let saved = d.serialize().unwrap();
    let reloaded = Document::load_str(&saved).unwrap();
    assert_eq!(reloaded.element("a").unwrap().link.as_deref(), Some("https://excalidraw.com"));
    assert!(!d.set_link("a", "https://excalidraw.com"), "the same link changes nothing");

    // Removing writes `link: null`, as Excalidraw does.
    assert!(d.set_link("a", "   "));
    assert_eq!(raw_link(&d, "a"), Value::Null);
    assert!(d.serialize().unwrap().contains(r#""link":null"#));

    assert!(d.undo());
    assert_eq!(d.element("a").unwrap().link.as_deref(), Some("https://excalidraw.com"));
    assert!(d.undo());
    assert_eq!(d.element("a").unwrap().link, None);
    assert!(d.redo());
    assert_eq!(raw_link(&d, "a"), "https://excalidraw.com");
}

#[test]
fn links_are_sanitised_like_excalidraw_on_the_way_in() {
    let mut d = doc(&[filled("a", 0.0, "")]);
    d.set_link("a", "javascript:alert(1)");
    assert_eq!(d.element("a").unwrap().link.as_deref(), Some("about:blank"), "`normalizeLink` stores about:blank");
    assert_eq!(d.link_target("javascript:alert(1)"), LinkTarget::None);
    assert_eq!(d.link_target("file:///etc/passwd"), LinkTarget::None);
    assert_eq!(d.link_target("about:blank"), LinkTarget::None);
    assert_eq!(d.link_target("https://example.com"), LinkTarget::Url("https://example.com".into()));
    assert_eq!(d.link_target("mailto:a@b.co"), LinkTarget::Url("mailto:a@b.co".into()));
}

#[test]
fn element_links_to_this_drawing_scroll_to_the_element_or_group() {
    let d = doc(&[
        filled("a", 0.0, ""),
        filled("b", 200.0, "").replace(r#""groupIds":[]"#, r#""groupIds":["g"]"#),
        filled("c", 400.0, "").replace(r#""groupIds":[]"#, r#""groupIds":["g"]"#),
    ]);
    assert_eq!(d.link_target("https://excalidraw.com/?element=a"), LinkTarget::Elements(vec!["a".into()]));
    assert_eq!(d.link_target("https://excalidraw.com/?element=g"), LinkTarget::Elements(vec!["b".into(), "c".into()]));
    // Not in this drawing: an ordinary web link.
    assert_eq!(
        d.link_target("https://excalidraw.com/?element=zzz"),
        LinkTarget::Url("https://excalidraw.com/?element=zzz".into())
    );
}

#[test]
fn the_link_icon_sits_outside_the_top_right_corner_and_turns_with_the_element() {
    let d = doc(&[filled("a", 0.0, r#","link":"https://x.com""#), filled("b", 300.0, "")]);
    assert!(d.link_icon("b", 1.0).is_none(), "no link, no icon");
    let icon = d.link_icon("a", 1.0).unwrap();
    // `getLinkHandleFromCoords`: x = x2 + 4 - 3, y = y1 - 4 - 14 + 3, 14 x 14.
    assert_eq!((icon.rect.x, icon.rect.y, icon.rect.width, icon.rect.height), (101.0, -15.0, 14.0, 14.0));
    assert!(!icon.element_link);
    // Constant on screen: half the scene size at twice the zoom.
    let zoomed = d.link_icon("a", 2.0).unwrap();
    assert_eq!(zoomed.rect.width, 7.0);

    let turned =
        doc(&[filled("a", 0.0, r#","link":"https://x.com""#).replace(r#""angle":0"#, r#""angle":3.141592653589793"#)]);
    let icon = turned.link_icon("a", 1.0).unwrap();
    // Half a turn about the centre (50, 50): the icon is now outside the bottom-left corner.
    let c = icon.rect.center();
    assert!((c.x - (50.0 - 58.0)).abs() < 1e-9 && (c.y - (50.0 + 58.0)).abs() < 1e-9, "{c:?}");
    assert_eq!(icon.angle, std::f64::consts::PI);
}

#[test]
fn the_link_icon_is_hit_only_while_its_element_is_not_selected() {
    let mut d = doc(&[filled("a", 0.0, r#","link":"https://x.com""#)]);
    let on_icon = p(108.0, -8.0);
    assert_eq!(d.link_at(on_icon, 1.0).as_deref(), Some("a"));
    assert_eq!(d.link_at(p(50.0, 50.0), 1.0), None, "the element itself is not its icon");
    assert_eq!(d.link_icons(1.0).len(), 1);
    d.set_selection(&["a".into()]);
    assert_eq!(d.link_at(on_icon, 1.0), None, "selected: the resize handle is there instead");
    assert!(d.link_icons(1.0).is_empty(), "and the icon is not drawn");
}

#[test]
fn an_icon_covered_by_an_element_above_is_still_found_but_not_one_below_the_hit() {
    // b, above a, covers a's icon; b has no link. Excalidraw only looks at the hit element and
    // the ones above it, so a's icon under b is not hit.
    let cover = rect_json("b", 90.0, -30.0, 60.0, 60.0, "")
        .replace(r#""backgroundColor":"transparent""#, r##""backgroundColor":"#000000""##);
    let d = doc(&[filled("a", 0.0, r#","link":"https://x.com""#), cover]);
    assert_eq!(d.link_at(p(108.0, -8.0), 1.0), None);
    // Nothing on top: found.
    let d = doc(&[filled("a", 0.0, r#","link":"https://x.com""#)]);
    assert_eq!(d.link_at(p(108.0, -8.0), 1.0).as_deref(), Some("a"));
}

#[test]
fn the_link_subject_is_the_one_selected_element() {
    let mut d = doc(&[filled("a", 0.0, ""), filled("b", 200.0, "")]);
    assert_eq!(d.link_subject(), None);
    d.set_selection(&["a".into()]);
    assert_eq!(d.link_subject().as_deref(), Some("a"));
    d.set_selection(&["a".into(), "b".into()]);
    assert_eq!(d.link_subject(), None);
}

#[test]
fn right_click_finds_locked_elements_too() {
    let d = doc(&[filled("a", 0.0, "").replace(r#""locked":false"#, r#""locked":true"#)]);
    assert!(d.element("a").unwrap().locked);
    assert_eq!(d.element_at(p(50.0, 50.0), 1.0, false), None, "clicks pass through locked elements");
    assert_eq!(d.context_menu_target(p(50.0, 50.0), 1.0).as_deref(), Some("a"));
}

#[test]
fn lock_unlock_and_unlock_all() {
    let mut d = doc(&[filled("a", 0.0, ""), filled("b", 200.0, "")]);
    d.set_selection(&["a".into()]);
    assert!(d.can_toggle_lock());
    assert_eq!(d.lock_label(), LockLabel::Lock);
    assert!(d.toggle_lock_selection());
    assert!(d.element("a").unwrap().locked);
    assert_eq!(d.lock_label(), LockLabel::Unlock);
    assert!(d.serialize().unwrap().contains(r#""locked":true"#));
    // Clicks don't reach it any more; right-click does.
    assert_eq!(d.element_at(p(50.0, 50.0), 1.0, false), None);
    assert!(d.toggle_lock_selection());
    assert!(!d.element("a").unwrap().locked);

    // Several: Lock all, unless all are locked.
    d.set_selection(&["a".into(), "b".into()]);
    assert_eq!(d.lock_label(), LockLabel::LockAll);
    d.toggle_lock_selection();
    assert_eq!(d.lock_label(), LockLabel::UnlockAll);

    // Unlock all elements: from the canvas menu, with nothing selected; selects what it unlocked.
    assert!(!d.can_unlock_all(), "something is selected");
    d.clear_selection();
    assert!(d.can_unlock_all());
    assert!(d.unlock_all());
    assert!(d.elements().iter().all(|e| !e.locked));
    let mut selected = d.selection().to_vec();
    selected.sort();
    assert_eq!(selected, ["a", "b"]);
    assert!(!d.can_unlock_all());
    assert!(d.undo());
    assert!(d.elements().iter().all(|e| e.locked), "one undo step");
}
