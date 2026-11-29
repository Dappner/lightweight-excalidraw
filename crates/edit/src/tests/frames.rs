//! Frames: drawing them, membership when elements are drawn, dragged, grouped or the frame is
//! resized, deleting, duplicating and renaming.

use super::editing::{doc, rect_json};
use crate::{Document, HandleKind, Modifiers, Point, Rect, ShapeTool};

const NO: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn frame_json(id: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    rect_json(id, x, y, w, h, "").replace(r#""type":"rectangle""#, r#""type":"frame","name":null"#)
}

fn frame_of(d: &Document, id: &str) -> Option<String> {
    d.element(id).unwrap().frame_id.clone()
}

fn draw(d: &mut Document, tool: ShapeTool, from: Point, to: Point) -> String {
    let g = d.begin_create(tool, from, 1.0, NO);
    d.update_create(&g, to, None, 1.0, NO);
    d.finish_create(g, 1.0, NO).expect("kept")
}

#[test]
fn a_new_frame_is_what_excalidraw_writes_and_takes_in_what_is_completely_inside() {
    let mut d = doc(&[
        rect_json("in", 50.0, 50.0, 50.0, 50.0, ""),
        rect_json("across", 280.0, 50.0, 50.0, 50.0, ""),
        rect_json("far", 800.0, 800.0, 10.0, 10.0, ""),
        // A group with one member inside and one outside stays out.
        rect_json("g1", 120.0, 120.0, 20.0, 20.0, "").replace(r#""groupIds":[]"#, r#""groupIds":["g"]"#),
        rect_json("g2", 700.0, 120.0, 20.0, 20.0, "").replace(r#""groupIds":[]"#, r#""groupIds":["g"]"#),
    ]);
    let id = draw(&mut d, ShapeTool::Frame, p(0.0, 0.0), p(300.0, 200.0));
    let raw = d.raw_element(&id).unwrap();
    let keys: Vec<&str> = raw.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "id",
            "type",
            "x",
            "y",
            "width",
            "height",
            "angle",
            "strokeColor",
            "backgroundColor",
            "fillStyle",
            "strokeWidth",
            "strokeStyle",
            "roughness",
            "opacity",
            "groupIds",
            "frameId",
            "index",
            "roundness",
            "seed",
            "version",
            "versionNonce",
            "isDeleted",
            "boundElements",
            "updated",
            "link",
            "locked",
            "name"
        ]
    );
    assert_eq!(raw["type"], "frame");
    assert_eq!(raw["strokeColor"], "#bbb");
    assert_eq!(raw["roughness"], 0);
    assert_eq!(raw["roundness"], serde_json::Value::Null);
    assert_eq!(raw["name"], serde_json::Value::Null);
    assert_eq!((raw["width"].as_f64(), raw["height"].as_f64()), (Some(300.0), Some(200.0)));
    assert_eq!(d.selection(), std::slice::from_ref(&id));
    assert_eq!(frame_of(&d, "in").as_deref(), Some(id.as_str()));
    assert_eq!(frame_of(&d, "across"), None);
    assert_eq!(frame_of(&d, "far"), None);
    assert_eq!(frame_of(&d, "g1"), None, "half a group stays out");
    // One undo removes the frame and the membership.
    d.undo();
    assert!(d.element(&id).unwrap().is_deleted);
    assert_eq!(frame_of(&d, "in"), None);
}

#[test]
fn the_frame_being_drawn_highlights_what_it_would_take_in() {
    let mut d = doc(&[rect_json("in", 50.0, 50.0, 50.0, 50.0, ""), rect_json("out", 500.0, 50.0, 50.0, 50.0, "")]);
    let g = d.begin_create(ShapeTool::Frame, p(0.0, 0.0), 1.0, NO);
    d.update_create(&g, p(300.0, 200.0), None, 1.0, NO);
    assert_eq!(d.elements_in_resizing_frame(g.id()), ["in"]);
    assert_eq!(d.highlight_boxes(&["in".into()]), [[50.0, 50.0, 100.0, 100.0]]);
}

#[test]
fn shapes_drawn_in_a_frame_belong_to_it_and_go_below_it() {
    let mut d = doc(&[frame_json("f", 0.0, 0.0, 300.0, 200.0), rect_json("top", 600.0, 0.0, 10.0, 10.0, "")]);
    let id = draw(&mut d, ShapeTool::Rectangle, p(20.0, 20.0), p(80.0, 60.0));
    assert_eq!(frame_of(&d, &id).as_deref(), Some("f"));
    let ids: Vec<&str> = d.elements().iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, [id.as_str(), "f", "top"]);
    // Outside a frame: on top, in no frame.
    let outside = draw(&mut d, ShapeTool::Ellipse, p(400.0, 20.0), p(450.0, 60.0));
    assert_eq!(frame_of(&d, &outside), None);
    assert_eq!(d.elements().last().unwrap().id, outside);
}

#[test]
fn dragging_into_and_out_of_a_frame_changes_membership() {
    let mut d = doc(&[frame_json("f", 0.0, 0.0, 300.0, 200.0), rect_json("r", 500.0, 50.0, 50.0, 50.0, "")]);
    d.set_selection(&["r".into()]);
    let g = d.begin_move(p(525.0, 75.0), 1.0).unwrap();
    d.move_selection(&g, p(125.0, 75.0), NO);
    assert_eq!(d.frame_to_highlight(p(125.0, 75.0)).as_deref(), Some("f"));
    assert!(d.finish_move_at(g, p(125.0, 75.0)));
    assert_eq!(frame_of(&d, "r").as_deref(), Some("f"));
    // And out again.
    let g = d.begin_move(p(125.0, 75.0), 1.0).unwrap();
    d.move_selection(&g, p(625.0, 75.0), NO);
    assert_eq!(d.frame_to_highlight(p(625.0, 75.0)), None);
    d.finish_move_at(g, p(625.0, 75.0));
    assert_eq!(frame_of(&d, "r"), None);
    // Each drag is one undo step, membership included.
    d.undo();
    assert_eq!(frame_of(&d, "r").as_deref(), Some("f"));
    // Dragging the frame itself highlights nothing and moves its children.
    d.set_selection(&["f".into()]);
    assert_eq!(d.frame_to_highlight(p(10.0, 10.0)), None);
}

#[test]
fn deleting_a_frame_lets_go_of_its_children_but_the_eraser_takes_them() {
    let child = rect_json("c", 20.0, 30.0, 50.0, 40.0, r#","frameId":"f""#);
    let mut d = doc(&[child.clone(), frame_json("f", 0.0, 0.0, 300.0, 200.0)]);
    d.set_selection(&["f".into()]);
    assert!(d.delete_selection());
    assert!(d.element("f").unwrap().is_deleted);
    assert!(!d.element("c").unwrap().is_deleted);
    assert_eq!(frame_of(&d, "c"), None);
    assert_eq!(d.selection(), ["c"], "the children are selected instead");
    d.undo();
    assert_eq!(frame_of(&d, "c").as_deref(), Some("f"));

    let mut d = doc(&[child, frame_json("f", 0.0, 0.0, 300.0, 200.0)]);
    assert!(d.delete(&["f".into()]));
    assert!(d.element("c").unwrap().is_deleted);
}

#[test]
fn resizing_a_frame_takes_in_and_lets_go() {
    let child = rect_json("c", 20.0, 30.0, 50.0, 40.0, r#","frameId":"f""#);
    let mut d = doc(&[child, frame_json("f", 0.0, 0.0, 300.0, 200.0), rect_json("o", 400.0, 50.0, 50.0, 50.0, "")]);
    d.set_selection(&["f".into()]);
    // Grow to the right over `o`.
    let se = d.selection_overlay(1.0).handles.handles.iter().find(|h| h.kind == HandleKind::SE).copied().unwrap();
    let grab = p(se.x + se.width / 2.0, se.y + se.height / 2.0);
    let g = d.begin_resize(HandleKind::SE, grab).unwrap();
    d.resize(&g, p(grab.x + 300.0, grab.y), NO);
    assert!(d.finish_resize(g, 1.0));
    assert_eq!(frame_of(&d, "o").as_deref(), Some("f"));
    assert_eq!(frame_of(&d, "c").as_deref(), Some("f"));
    // Shrink from the left past `c`.
    let nw = d.selection_overlay(1.0).handles.handles.iter().find(|h| h.kind == HandleKind::NW).copied().unwrap();
    let grab = p(nw.x + nw.width / 2.0, nw.y + nw.height / 2.0);
    let g = d.begin_resize(HandleKind::NW, grab).unwrap();
    d.resize(&g, p(grab.x + 200.0, grab.y), NO);
    d.finish_resize(g, 1.0);
    assert_eq!(frame_of(&d, "c"), None);
    assert_eq!(frame_of(&d, "o").as_deref(), Some("f"));
}

#[test]
fn duplicating_a_frame_puts_the_copied_children_in_the_copy() {
    let child = rect_json("c", 20.0, 30.0, 50.0, 40.0, r#","frameId":"f""#);
    let mut d = doc(&[child, frame_json("f", 0.0, 0.0, 300.0, 200.0)]);
    d.set_selection(&["f".into()]);
    let copies = d.duplicate_selection();
    assert_eq!(copies.len(), 1, "the frame copy is selected, not its children");
    let new_frame = &copies[0];
    let new_child =
        d.elements().iter().find(|e| e.frame_id.as_deref() == Some(new_frame.as_str())).expect("child copy");
    assert_ne!(new_child.id, "c");
    assert_eq!(frame_of(&d, "c").as_deref(), Some("f"));
}

#[test]
fn grouping_across_frames_takes_the_elements_out() {
    let child = rect_json("c", 20.0, 30.0, 50.0, 40.0, r#","frameId":"f""#);
    let mut d = doc(&[child, frame_json("f", 0.0, 0.0, 300.0, 200.0), rect_json("o", 400.0, 50.0, 50.0, 50.0, "")]);
    d.set_selection(&["c".into(), "o".into()]);
    assert!(d.group_selection());
    assert_eq!(frame_of(&d, "c"), None);
    // A frame together with its children cannot be grouped.
    let child = rect_json("c", 20.0, 30.0, 50.0, 40.0, r#","frameId":"f""#);
    let mut d = doc(&[child, frame_json("f", 0.0, 0.0, 300.0, 200.0)]);
    d.set_selection(&["c".into(), "f".into()]);
    assert!(!d.can_group());
}

/// `a`, `b` (crossing the frame's right edge) and `c` (entirely outside the frame) in frame `f`.
fn frame_with_children() -> Document {
    doc(&[
        rect_json("a", 50.0, 50.0, 50.0, 50.0, r#","frameId":"f""#),
        rect_json("b", 250.0, 50.0, 100.0, 50.0, r#","frameId":"f""#),
        rect_json("c", 400.0, 50.0, 50.0, 50.0, r#","frameId":"f""#),
        frame_json("f", 0.0, 0.0, 300.0, 200.0),
    ])
}

/// `getElementsWithinSelection(elements, selectionElement, elementsMap, false)`: the box takes a
/// frame and its children together, measures children by the part inside their frame, and skips
/// children that do not overlap their frame at all (they are clipped away).
#[test]
fn box_selection_takes_a_frame_with_its_visible_children() {
    let d = frame_with_children();
    assert_eq!(d.elements_in_box(Rect::new(-10.0, -10.0, 520.0, 320.0)), ["a", "b", "f"]);
    // Only the visible part of `b` has to be in the box.
    assert_eq!(d.elements_in_box(Rect::new(240.0, 40.0, 70.0, 70.0)), ["b"]);
    // `c` is not visible anywhere, so no box takes it.
    assert!(d.elements_in_box(Rect::new(390.0, 40.0, 100.0, 100.0)).is_empty());
}

/// With a frame and its children both selected, nothing happens to a child twice
/// (`dragSelectedElements`' `elementsToUpdate` set, `duplicateElements` skipping children of a
/// duplicated frame, `getSelectedElements({ includeElementsInFrames })`), the group action is off
/// (`frameAndChildrenSelectedTogether`), and nothing rotates (`maybeHandleResize`).
#[test]
fn a_frame_selected_with_its_children_acts_once_on_each() {
    let mut d = frame_with_children();
    let boxed = d.elements_in_box(Rect::new(-10.0, -10.0, 520.0, 320.0));
    d.set_selection(&boxed);
    assert_eq!(d.selection(), ["a", "b", "f"]);

    let g = d.begin_move(p(10.0, 10.0), 1.0).unwrap();
    d.move_selection(&g, p(110.0, 10.0), NO);
    assert!(d.finish_move_at(g, p(110.0, 10.0)));
    let xs: Vec<f64> = ["a", "b", "c", "f"].iter().map(|id| d.element(id).unwrap().x).collect();
    assert_eq!(xs, [150.0, 350.0, 500.0, 100.0], "each moved once, `c` with its frame");
    assert!(["a", "b", "c"].iter().all(|id| frame_of(&d, id).as_deref() == Some("f")));

    let json: serde_json::Value = serde_json::from_str(&d.copy_selection().unwrap()).unwrap();
    let copied: Vec<&str> = json["elements"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(copied.len(), 4, "each copied once: {copied:?}");

    assert!(!d.can_group());

    assert!(d.begin_rotate(p(0.0, 0.0)).is_none());
    let handles: Vec<HandleKind> = d.selection_overlay(1.0).handles.handles.iter().map(|h| h.kind).collect();
    assert!(!handles.is_empty() && !handles.contains(&HandleKind::Rotation), "{handles:?}");

    let copies = d.duplicate_selection();
    assert_eq!(copies.len(), 1, "the frame copy is selected");
    assert_eq!(d.elements().len(), 8, "four copies, not six");
    d.undo();

    // `deleteSelectedElements`: the selected children stay (still pointing at the deleted frame,
    // as in Excalidraw), the unselected one is let go; all three end up selected.
    assert!(d.delete_selection());
    assert!(d.element("f").unwrap().is_deleted);
    assert!(["a", "b", "c"].iter().all(|id| !d.element(id).unwrap().is_deleted));
    assert_eq!((frame_of(&d, "a").as_deref(), frame_of(&d, "c")), (Some("f"), None));
    assert_eq!(d.selection(), ["a", "b", "c"]);
}

#[test]
fn the_name_label_selects_and_renames_the_frame() {
    let mut d = doc(&[frame_json("f", 0.0, 100.0, 300.0, 200.0)]);
    let label = d.frame_name_rect("f", 1.0).unwrap();
    assert!((label.y + label.height - 97.0).abs() < 1e-9, "3 above the frame: {label:?}");
    let on_label = p(label.x + 5.0, label.y + label.height / 2.0);
    assert_eq!(d.frame_name_at(on_label, 1.0).as_deref(), Some("f"));
    assert_eq!(d.element_at(on_label, 1.0, false).as_deref(), Some("f"));
    assert!(d.rename_frame("f", "  Login  "));
    assert_eq!(d.element("f").unwrap().name.as_deref(), Some("Login"));
    assert_eq!(d.raw_element("f").unwrap()["name"], "Login");
    assert!(d.rename_frame("f", "   "));
    assert_eq!(d.raw_element("f").unwrap()["name"], serde_json::Value::Null, "empty means the default title");
    d.undo();
    assert_eq!(d.element("f").unwrap().name.as_deref(), Some("Login"));
}

/// `renderFrameNames`: the label is HTML in screen pixels, so in scene units it shrinks as the
/// view zooms in and grows as it zooms out; hit testing follows.
#[test]
fn the_name_label_keeps_its_size_on_screen() {
    let d = doc(&[frame_json("f", 0.0, 100.0, 300.0, 200.0)]);
    let at1 = d.frame_name_rect("f", 1.0).unwrap();
    assert!((at1.height - 17.5).abs() < 1e-9, "14px at a line height of 1.25");
    for zoom in [0.25, 0.5, 2.0, 4.0] {
        let r = d.frame_name_rect("f", zoom).unwrap();
        assert!((r.width * zoom - at1.width).abs() < 1e-9 && (r.height * zoom - 17.5).abs() < 1e-9, "{zoom}: {r:?}");
        assert!((r.y + r.height - (100.0 - 3.0 / zoom)).abs() < 1e-9, "3 screen pixels above the frame");
        assert_eq!(r.x, 0.0);
    }
    // Zoomed out to a quarter, a press 30 scene units above the frame (7.5 pixels) is on the label;
    // at 100% it is not.
    let above = p(5.0, 70.0);
    assert_eq!(d.frame_name_at(above, 0.25).as_deref(), Some("f"));
    assert_eq!(d.element_at(above, 0.25, false).as_deref(), Some("f"));
    assert_eq!(d.frame_name_at(above, 1.0), None);
}

/// `maxWidth: f.width px` and `textOverflow: ellipsis`: a name wider than the frame is cut.
#[test]
fn a_long_name_is_cut_to_the_frame_width() {
    let mut d = doc(&[frame_json("f", 0.0, 0.0, 60.0, 200.0)]);
    assert!(d.rename_frame("f", "A rather long frame name"));
    let name = d.frame_name("f", 2.0).unwrap();
    assert!(name.text.ends_with('\u{2026}') && name.text.len() < "A rather long frame name".len(), "{name:?}");
    assert!((name.rect.width - 30.0).abs() < 1e-9, "60 pixels wide at 200%: {name:?}");
    assert_eq!(d.frame_names(1.0).len(), 1);
    assert_eq!(d.frame_name("f", 1.0).unwrap().text, name.text, "the cut does not depend on the zoom");
}

/// The label is measured in excalidraw.com's UI font, Assistant, not in Helvetica (which only
/// the export uses for frame names).
#[test]
fn the_name_label_is_measured_in_assistant() {
    use excalidraw_render::text::{ASSISTANT, HELVETICA, text_width};
    let mut d = doc(&[frame_json("f", 0.0, 0.0, 300.0, 200.0)]);
    assert!(d.rename_frame("f", "Login screen"));
    let width = d.frame_name_rect("f", 1.0).unwrap().width;
    assert_eq!(width, text_width("Login screen", ASSISTANT, 14.0));
    assert_ne!(width, text_width("Login screen", HELVETICA, 14.0));
}
