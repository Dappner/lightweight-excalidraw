//! Behaviour of move, resize, rotate, creation, deletion, duplication, undo and hit testing.

use crate::{Document, HandleKind, Modifiers, Point, Rect, ShapeTool, TextTarget};

pub(super) fn rect_json(id: &str, x: f64, y: f64, w: f64, h: f64, extra: &str) -> String {
    format!(
        r##"{{"id":"{id}","type":"rectangle","x":{x},"y":{y},"width":{w},"height":{h},"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"roundness":null,"seed":1,"version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false{extra}}}"##
    )
}

pub(super) fn doc(elements: &[String]) -> Document {
    Document::load_str(&format!(
        r##"{{"type":"excalidraw","version":2,"source":"x","elements":[{}],"appState":{{"viewBackgroundColor":"#ffffff"}},"files":{{}}}}"##,
        elements.join(",")
    ))
    .unwrap()
}

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

const NO: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };
const SHIFT: Modifiers = Modifiers { shift: true, alt: false, ctrl: false };
const ALT: Modifiers = Modifiers { shift: false, alt: true, ctrl: false };

fn geometry(d: &Document, id: &str) -> (f64, f64, f64, f64, f64) {
    let e = d.element(id).unwrap();
    (e.x, e.y, e.width, e.height, e.angle)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn assert_geometry(d: &Document, id: &str, expected: (f64, f64, f64, f64, f64)) {
    let got = geometry(d, id);
    assert!(
        close(got.0, expected.0)
            && close(got.1, expected.1)
            && close(got.2, expected.2)
            && close(got.3, expected.3)
            && close(got.4, expected.4),
        "{id}: got {got:?}, expected {expected:?}"
    );
}

fn selected(extra: &str) -> Document {
    let mut d = doc(&[rect_json("a", 100.0, 100.0, 200.0, 100.0, extra)]);
    d.set_selection(&["a".to_string()]);
    d
}

fn resize_by(d: &mut Document, handle: HandleKind, from: Point, to: Point, mods: Modifiers) {
    let g = d.begin_resize(handle, from).unwrap();
    d.resize(&g, to, mods);
    d.finish_resize(g, 1.0);
}

// ------------------------------------------------------------------------------ move / undo

#[test]
fn move_undo_redo() {
    let mut d = selected("");
    let g = d.begin_move(p(150.0, 150.0), 1.0).unwrap();
    d.move_selection(&g, p(170.0, 130.0), NO);
    d.move_selection(&g, p(160.0, 140.0), NO);
    assert!(d.finish_move(g));
    assert_geometry(&d, "a", (110.0, 90.0, 200.0, 100.0, 0.0));
    assert!(d.element("a").unwrap().version > 1.0);
    assert!(d.can_undo());
    d.undo();
    assert_geometry(&d, "a", (100.0, 100.0, 200.0, 100.0, 0.0));
    assert_eq!(d.selection(), ["a"]);
    d.redo();
    assert_geometry(&d, "a", (110.0, 90.0, 200.0, 100.0, 0.0));
    // The raw JSON follows the typed element.
    assert_eq!(d.raw_element("a").unwrap()["x"], 110);
    // A new action clears redo.
    d.undo();
    d.nudge(1.0, 0.0);
    assert!(!d.can_redo());
}

#[test]
fn one_gesture_is_one_undo_entry_and_a_click_is_none() {
    let mut d = selected("");
    let g = d.begin_move(p(0.0, 0.0), 1.0).unwrap();
    for i in 1..=20 {
        d.move_selection(&g, p(f64::from(i), 0.0), NO);
    }
    d.finish_move(g);
    d.undo();
    assert_geometry(&d, "a", (100.0, 100.0, 200.0, 100.0, 0.0));
    assert!(!d.can_undo());
    // A move that goes nowhere commits nothing.
    let g = d.begin_move(p(0.0, 0.0), 1.0).unwrap();
    d.move_selection(&g, p(5.0, 5.0), NO);
    d.move_selection(&g, p(0.0, 0.0), NO);
    assert!(!d.finish_move(g));
    assert!(!d.can_undo());
}

#[test]
fn shift_locks_the_movement_axis_and_cancel_rolls_back() {
    let mut d = selected("");
    let g = d.begin_move(p(0.0, 0.0), 1.0).unwrap();
    d.move_selection(&g, p(30.0, 10.0), SHIFT);
    assert_geometry(&d, "a", (130.0, 100.0, 200.0, 100.0, 0.0));
    d.cancel_gesture();
    assert_geometry(&d, "a", (100.0, 100.0, 200.0, 100.0, 0.0));
    assert!(!d.is_dirty() || d.element("a").unwrap().x == 100.0);
}

// ----------------------------------------------------------------------------------- resize

#[test]
fn resize_every_handle_of_an_unrotated_rectangle() {
    use HandleKind::*;
    // (handle, grab point on the box, drag target, expected x, y, w, h)
    let cases = [
        (SE, p(300.0, 200.0), p(350.0, 230.0), (100.0, 100.0, 250.0, 130.0)),
        (NW, p(100.0, 100.0), p(80.0, 90.0), (80.0, 90.0, 220.0, 110.0)),
        (NE, p(300.0, 100.0), p(320.0, 80.0), (100.0, 80.0, 220.0, 120.0)),
        (SW, p(100.0, 200.0), p(90.0, 230.0), (90.0, 100.0, 210.0, 130.0)),
        (E, p(300.0, 150.0), p(340.0, 999.0), (100.0, 100.0, 240.0, 100.0)),
        (W, p(100.0, 150.0), p(60.0, 999.0), (60.0, 100.0, 240.0, 100.0)),
        (N, p(200.0, 100.0), p(999.0, 70.0), (100.0, 70.0, 200.0, 130.0)),
        (S, p(200.0, 200.0), p(999.0, 260.0), (100.0, 100.0, 200.0, 160.0)),
    ];
    for (handle, from, to, (x, y, w, h)) in cases {
        let mut d = selected("");
        resize_by(&mut d, handle, from, to, NO);
        assert_geometry(&d, "a", (x, y, w, h, 0.0));
    }
}

#[test]
fn resize_keeps_the_grab_offset() {
    // Grabbing the handle 4 units away from the corner must not make the box jump.
    let mut d = selected("");
    let g = d.begin_resize(HandleKind::SE, p(304.0, 204.0)).unwrap();
    d.resize(&g, p(304.0, 204.0), NO);
    assert_geometry(&d, "a", (100.0, 100.0, 200.0, 100.0, 0.0));
    d.resize(&g, p(354.0, 234.0), NO);
    assert_geometry(&d, "a", (100.0, 100.0, 250.0, 130.0, 0.0));
}

#[test]
fn shift_keeps_the_aspect_ratio_and_alt_resizes_from_the_centre() {
    let mut d = selected("");
    resize_by(&mut d, HandleKind::SE, p(300.0, 200.0), p(350.0, 230.0), SHIFT);
    // ratio 1.3 (the larger of 1.25 and 1.3) applied to both sides
    assert_geometry(&d, "a", (100.0, 100.0, 260.0, 130.0, 0.0));

    let mut d = selected("");
    resize_by(&mut d, HandleKind::SE, p(300.0, 200.0), p(350.0, 230.0), ALT);
    assert_geometry(&d, "a", (50.0, 70.0, 300.0, 160.0, 0.0));

    // Shift on a side handle scales both dimensions around the opposite side.
    let mut d = selected("");
    resize_by(&mut d, HandleKind::E, p(300.0, 150.0), p(400.0, 150.0), SHIFT);
    assert_geometry(&d, "a", (100.0, 75.0, 300.0, 150.0, 0.0));
}

#[test]
fn resizing_a_rotated_rectangle_keeps_the_opposite_side_in_place() {
    // Rotated by 90 degrees about (200, 150): the east side faces down, at (200, 250).
    let mut d = selected(r#","angle":1.5707963267948966"#);
    resize_by(&mut d, HandleKind::E, p(200.0, 250.0), p(200.0, 300.0), NO);
    let (x, y, w, h, a) = geometry(&d, "a");
    assert!(close(w, 250.0) && close(h, 100.0) && close(a, std::f64::consts::FRAC_PI_2));
    // the west side's middle (rotated) stays at (200, 50): centre = (x + w/2, y + h/2)
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    assert!(close(cx, 200.0) && close(cy, 175.0), "centre {cx},{cy}");
}

#[test]
fn flipping_a_rectangle_by_dragging_past_the_opposite_side() {
    let mut d = selected("");
    resize_by(&mut d, HandleKind::E, p(300.0, 150.0), p(60.0, 150.0), NO);
    let (x, _, w, _, _) = geometry(&d, "a");
    assert!(close(x, 60.0) && close(w, 40.0), "{x} {w}");
}

#[test]
fn multi_selection_scales_everything_about_the_opposite_corner() {
    let mut d = doc(&[rect_json("a", 0.0, 0.0, 100.0, 100.0, ""), rect_json("b", 200.0, 0.0, 100.0, 100.0, "")]);
    d.set_selection(&["a".into(), "b".into()]);
    // common box 0,0 - 300,100; drag SE from (300,100) to (600,200): scale 2 about the top-left
    resize_by(&mut d, HandleKind::SE, p(300.0, 100.0), p(600.0, 200.0), NO);
    assert_geometry(&d, "a", (0.0, 0.0, 200.0, 200.0, 0.0));
    assert_geometry(&d, "b", (400.0, 0.0, 200.0, 200.0, 0.0));
    d.undo();
    assert_geometry(&d, "b", (200.0, 0.0, 100.0, 100.0, 0.0));
}

// ------------------------------------------------------------------------------------ rotate

#[test]
fn rotating_one_element_follows_the_pointer_and_snaps_with_shift() {
    let mut d = selected("");
    let g = d.begin_rotate(p(200.0, 0.0)).unwrap();
    d.rotate(&g, p(400.0, 150.0), NO); // pointer to the right of the centre: 90 degrees
    assert!(close(d.element("a").unwrap().angle, std::f64::consts::FRAC_PI_2));
    d.rotate(&g, p(400.0, 160.0), SHIFT); // 2.9 degrees snaps back to the 90 degree step
    assert!(close(d.element("a").unwrap().angle, std::f64::consts::FRAC_PI_2));
    d.rotate(&g, p(400.0, 190.0), SHIFT); // 11.3 degrees past 90: snaps to 105
    assert!(close(d.element("a").unwrap().angle, 105.0_f64.to_radians()), "{}", d.element("a").unwrap().angle);
    d.finish_rotate(g, 1.0);
    d.undo();
    assert_eq!(d.element("a").unwrap().angle, 0.0);
}

#[test]
fn rotating_several_elements_turns_them_about_the_common_centre() {
    let mut d = doc(&[rect_json("a", 0.0, 0.0, 100.0, 100.0, ""), rect_json("b", 200.0, 0.0, 100.0, 100.0, "")]);
    d.set_selection(&["a".into(), "b".into()]);
    // common centre (150, 50); pointer to the right: 90 degrees clockwise
    let g = d.begin_rotate(p(150.0, -50.0)).unwrap();
    d.rotate(&g, p(350.0, 50.0), NO);
    for id in ["a", "b"] {
        assert!(close(d.element(id).unwrap().angle, std::f64::consts::FRAC_PI_2));
    }
    // a's centre (50, 50) turned about (150, 50) by 90 degrees clockwise ends up at (150, -50)
    let a = d.element("a").unwrap();
    assert!(close(a.x + a.width / 2.0, 150.0) && close(a.y + a.height / 2.0, -50.0), "{} {}", a.x, a.y);
}

// ---------------------------------------------------------------------------- hit testing

#[test]
fn filled_shapes_hit_inside_transparent_ones_only_near_the_stroke() {
    let transparent = doc(&[rect_json("t", 100.0, 100.0, 200.0, 100.0, "")]);
    assert_eq!(transparent.element_at(p(200.0, 150.0), 1.0, false), None, "inside a transparent rectangle");
    assert_eq!(transparent.element_at(p(100.0, 150.0), 1.0, false), Some("t".into()), "on the stroke");
    assert_eq!(transparent.element_at(p(104.0, 150.0), 1.0, false), Some("t".into()), "within the threshold");
    assert_eq!(transparent.element_at(p(120.0, 150.0), 1.0, false), None);
    let filled = doc(&[rect_json("f", 100.0, 100.0, 200.0, 100.0, "")
        .replace(r##""backgroundColor":"transparent""##, r##""backgroundColor":"#ffc9c9""##)]);
    assert_eq!(filled.element_at(p(200.0, 150.0), 1.0, false), Some("f".into()));
    assert_eq!(filled.element_at(p(50.0, 150.0), 1.0, false), None);
}

#[test]
fn the_hit_threshold_shrinks_with_zoom_and_follows_rotation() {
    let d = doc(&[rect_json("t", 100.0, 100.0, 200.0, 100.0, "")]);
    // 6 units from the left edge: a hit at zoom 1 (threshold ~8), a miss at zoom 2 (~4)
    assert!(d.element_at(p(94.0, 150.0), 1.0, false).is_some());
    assert!(d.element_at(p(94.0, 150.0), 2.0, false).is_none());
    // rotated by 90 degrees about (200, 150): the left edge is now the top edge at y = 50
    let r = doc(&[rect_json("t", 100.0, 100.0, 200.0, 100.0, r#","angle":1.5707963267948966"#)]);
    assert!(r.element_at(p(200.0, 50.0), 1.0, false).is_some());
    assert!(r.element_at(p(105.0, 100.0), 1.0, false).is_none(), "the unrotated corner is no longer there");
}

#[test]
fn the_topmost_element_wins_and_selected_ones_are_preferred_when_asked() {
    let filled = |id: &str, x: f64| {
        rect_json(id, x, 0.0, 100.0, 100.0, "")
            .replace(r##""backgroundColor":"transparent""##, r##""backgroundColor":"#a5d8ff""##)
    };
    let mut d = doc(&[filled("below", 0.0), filled("above", 50.0)]);
    assert_eq!(d.element_at(p(75.0, 50.0), 1.0, false), Some("above".into()));
    d.set_selection(&["below".into()]);
    assert_eq!(d.element_at(p(75.0, 50.0), 1.0, true), Some("below".into()));
    assert_eq!(d.element_at(p(75.0, 50.0), 1.0, false), Some("above".into()));
}

#[test]
fn box_selection_needs_full_containment() {
    let d = doc(&[
        rect_json("in", 10.0, 10.0, 50.0, 50.0, ""),
        rect_json("half", 80.0, 10.0, 50.0, 50.0, ""),
        rect_json("out", 500.0, 500.0, 5.0, 5.0, ""),
    ]);
    assert_eq!(d.elements_in_box(Rect::new(0.0, 0.0, 100.0, 100.0)), ["in"]);
    assert_eq!(d.elements_in_box(Rect::new(0.0, 0.0, 200.0, 200.0)), ["in", "half"]);
}

#[test]
fn handles_are_hit_tested_where_they_are_drawn() {
    let mut d = selected("");
    let overlay = d.selection_overlay(1.0);
    let ids: Vec<HandleKind> = overlay.handles.handles.iter().map(|h| h.kind).collect();
    assert_eq!(ids, [HandleKind::NW, HandleKind::NE, HandleKind::SW, HandleKind::SE, HandleKind::Rotation]);
    for h in &overlay.handles.handles {
        let c = p(h.x + h.width / 2.0, h.y + h.height / 2.0);
        assert_eq!(d.handle_at(c, 1.0), Some(h.kind));
    }
    // side resizing along the border, not at the middle of the box
    assert_eq!(d.handle_at(p(100.0 - 2.0, 150.0), 1.0), Some(HandleKind::W));
    assert_eq!(d.handle_at(p(200.0, 150.0), 1.0), None);
    d.clear_selection();
    assert!(d.selection_overlay(1.0).handles.handles.is_empty());
}

#[test]
fn handle_size_and_rotation_offset_scale_with_zoom() {
    let d = selected("");
    let h1 = d.selection_overlay(1.0).handles;
    let h2 = d.selection_overlay(2.0).handles;
    assert!(close(h1.handles[0].width, 8.0) && close(h2.handles[0].width, 4.0));
    let rot =
        |hs: &crate::TransformHandles| hs.handles.iter().find(|h| h.kind == HandleKind::Rotation).copied().unwrap();
    // rotation handle: above the box by margin + handle + gap
    assert!(
        close(100.0 - rot(&h1).y - rot(&h1).height / 2.0, 100.0 - (100.0 - 2.0 - 8.0 + 2.0 - 16.0 + 4.0)),
        "{:?}",
        rot(&h1)
    );
}

// ----------------------------------------------------------------------- create / delete

#[test]
fn creating_every_shape_uses_excalidraws_defaults() {
    let mut d = Document::new();
    for tool in [ShapeTool::Rectangle, ShapeTool::Diamond, ShapeTool::Ellipse] {
        let g = d.begin_create(tool, p(10.0, 20.0), 1.0, NO);
        d.update_create(&g, p(110.0, 70.0), None, 1.0, NO);
        let id = d.finish_create(g, 1.0, NO).unwrap();
        let e = d.element(&id).unwrap();
        assert_eq!((e.x, e.y, e.width, e.height), (10.0, 20.0, 100.0, 50.0));
        assert_eq!(e.stroke_color, "#1e1e1e");
        assert_eq!(e.background_color, "transparent");
        assert_eq!(e.version, 2.0, "created at version 1, committed once");
        assert!((0.0..2147483648.0).contains(&e.seed));
        assert_eq!(d.selection(), [id.as_str()]);
    }
    assert_eq!(d.element(&d.elements()[0].id.clone()).unwrap().roundness.map(|r| r.kind), Some(3));
    let indices: Vec<_> = d.elements().iter().map(|e| e.index.clone().unwrap()).collect();
    assert!(indices.windows(2).all(|w| w[0] < w[1]), "{indices:?}");
}

#[test]
fn creating_arrows_lines_and_strokes() {
    let mut d = Document::new();
    let g = d.begin_create(ShapeTool::Arrow, p(0.0, 0.0), 1.0, NO);
    d.update_create(&g, p(100.0, 40.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    let e = d.element(&id).unwrap();
    assert_eq!(e.points, [[0.0, 0.0], [100.0, 40.0]]);
    assert_eq!((e.width, e.height), (100.0, 40.0));
    assert_eq!(e.end_arrowhead, Some(Some("arrow".into())));

    // Shift snaps a line to 15 degree steps (here: horizontal).
    let g = d.begin_create(ShapeTool::Line, p(0.0, 100.0), 1.0, NO);
    d.update_create(&g, p(100.0, 105.0), None, 1.0, SHIFT);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_eq!(d.element(&id).unwrap().points[1][1], 0.0);

    let g = d.begin_create(ShapeTool::Freedraw, p(0.0, 200.0), 1.0, NO);
    for i in 1..10 {
        d.update_create(&g, p(f64::from(i) * 3.0, 200.0 + f64::from(i % 3)), Some(0.5), 1.0, NO);
    }
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert!(d.element(&id).unwrap().points.len() >= 10);

    // A plain click with a shape tool leaves nothing behind, not even an undo entry.
    let before = d.elements().len();
    let g = d.begin_create(ShapeTool::Rectangle, p(300.0, 300.0), 1.0, NO);
    assert_eq!(d.finish_create(g, 1.0, NO), None);
    assert_eq!(d.elements().len(), before);
}

#[test]
fn shift_makes_squares_and_alt_draws_from_the_centre() {
    let mut d = Document::new();
    let g = d.begin_create(ShapeTool::Rectangle, p(100.0, 100.0), 1.0, NO);
    d.update_create(&g, p(160.0, 140.0), None, 1.0, SHIFT);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_geometry(&d, &id, (100.0, 100.0, 60.0, 60.0, 0.0));
    let g = d.begin_create(ShapeTool::Ellipse, p(100.0, 100.0), 1.0, NO);
    d.update_create(&g, p(130.0, 120.0), None, 1.0, ALT);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_geometry(&d, &id, (70.0, 80.0, 60.0, 40.0, 0.0));
    // dragging up and left
    let g = d.begin_create(ShapeTool::Rectangle, p(100.0, 100.0), 1.0, NO);
    d.update_create(&g, p(60.0, 90.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_geometry(&d, &id, (60.0, 90.0, 40.0, 10.0, 0.0));
}

#[test]
fn undoing_a_creation_marks_it_deleted_and_the_file_keeps_it() {
    let mut d = Document::new();
    let g = d.begin_create(ShapeTool::Rectangle, p(0.0, 0.0), 1.0, NO);
    d.update_create(&g, p(50.0, 50.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    d.undo();
    assert!(d.element(&id).unwrap().is_deleted);
    assert!(d.selection().is_empty());
    let saved: serde_json::Value = serde_json::from_str(&d.serialize().unwrap()).unwrap();
    assert_eq!(saved["elements"][0]["isDeleted"], true);
    d.redo();
    assert!(!d.element(&id).unwrap().is_deleted);
    assert_eq!(d.selection(), [id.as_str()]);
}

#[test]
fn undoing_a_reorder_after_undoing_a_later_creation() {
    let mut d = doc(&[
        rect_json("a", 0.0, 0.0, 10.0, 10.0, ""),
        rect_json("b", 5.0, 0.0, 10.0, 10.0, ""),
        rect_json("c", 10.0, 0.0, 10.0, 10.0, ""),
    ]);
    d.set_selection(&["a".into()]);
    assert!(d.change_z_order(crate::ZOrder::BringToFront));
    let g = d.begin_create(ShapeTool::Rectangle, p(100.0, 100.0), 1.0, NO);
    d.update_create(&g, p(150.0, 150.0), None, 1.0, NO);
    let new = d.finish_create(g, 1.0, NO).unwrap();
    // The undone creation stays as a deleted element; the reorder is still undone around it.
    assert!(d.undo() && d.undo());
    assert_eq!(d.element_ids(), ["a", "b", "c", new.as_str()]);
    assert!(d.element(&new).unwrap().is_deleted);
    assert!(d.redo() && d.redo());
    assert_eq!(d.element_ids(), ["b", "c", "a", new.as_str()]);
    assert!(!d.element(&new).unwrap().is_deleted);
}

#[test]
fn a_freehand_stroke_writes_its_raw_json_like_a_full_update() {
    // The same stroke drawn sample by sample (`append_point`) and with whole-element updates.
    for simulate in [true, false] {
        let mut fast = Document::new();
        let g = fast.begin_create(ShapeTool::Freedraw, p(10.0, 10.0), 1.0, NO);
        let mut full = Document::new();
        let h = full.begin_create(ShapeTool::Freedraw, p(10.0, 10.0), 1.0, NO);
        fast.update(g.id(), |e| e.simulate_pressure = simulate);
        full.update(h.id(), |e| e.simulate_pressure = simulate);
        for i in 1..50 {
            let f = f64::from(i);
            let q = p(10.0 - f * 1.5, 10.0 + (f * 0.7).sin() * 20.0);
            fast.update_create(&g, q, Some(0.3), 1.0, NO);
            full.update(h.id(), |e| {
                let mut points = std::mem::take(&mut e.points);
                points.push([q.x - e.x, q.y - e.y]);
                if !simulate {
                    e.pressures.push(0.3);
                }
                crate::linear::set_points(e, points);
            });
        }
        assert_eq!(fast.element(g.id()).unwrap().points.len(), 50);
        // Everything but what is random or a timestamp, in the same key order.
        let stable = |d: &Document, id: &str| -> Vec<(String, serde_json::Value)> {
            let skip = ["id", "seed", "versionNonce", "updated"];
            let raw = d.raw_element(id).unwrap();
            raw.iter().filter(|(k, _)| !skip.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        assert_eq!(stable(&fast, g.id()), stable(&full, h.id()), "simulated pressure: {simulate}");
        let typed = |d: &Document, id: &str| {
            let e = d.element(id).unwrap();
            (e.points.clone(), e.pressures.clone(), e.width, e.height, e.version)
        };
        assert_eq!(typed(&fast, g.id()), typed(&full, h.id()));
    }
}

#[test]
fn delete_and_duplicate() {
    let mut d = doc(&[rect_json("a", 0.0, 0.0, 10.0, 10.0, ""), rect_json("b", 50.0, 0.0, 10.0, 10.0, "")]);
    d.set_selection(&["a".into()]);
    let copies = d.duplicate_selection();
    assert_eq!(copies.len(), 1);
    let c = d.element(&copies[0]).unwrap();
    assert_eq!((c.x, c.y), (10.0, 10.0));
    assert_eq!(d.selection(), [copies[0].as_str()]);
    // placed right after its original in z-order
    assert_eq!(d.elements()[1].id, copies[0]);
    d.undo();
    assert!(d.element(&copies[0]).unwrap().is_deleted);
    d.redo();
    assert!(d.delete_selection());
    assert!(d.element(&copies[0]).unwrap().is_deleted);
    assert!(d.selection().is_empty());
    d.undo();
    assert!(!d.element(&copies[0]).unwrap().is_deleted);
    assert_eq!(d.selection(), [copies[0].as_str()]);
}

// ---------------------------------------------------------------------------------- bindings

fn two_boxes_and_an_arrow() -> (Document, String) {
    let mut d = doc(&[rect_json("a", 0.0, 0.0, 100.0, 100.0, ""), rect_json("b", 300.0, 0.0, 100.0, 100.0, "")]);
    // From the left box's border to the right box's border.
    let g = d.begin_create(ShapeTool::Arrow, p(100.0, 50.0), 1.0, NO);
    d.update_create(&g, p(300.0, 50.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    (d, id)
}

#[test]
fn an_arrow_dropped_on_shapes_binds_to_both() {
    let (d, id) = two_boxes_and_an_arrow();
    let arrow = d.element(&id).unwrap();
    assert_eq!(arrow.start_binding.as_ref().unwrap().element_id, "a");
    assert_eq!(arrow.end_binding.as_ref().unwrap().element_id, "b");
    for shape in ["a", "b"] {
        let bound = d.element(shape).unwrap().bound_elements.as_ref().unwrap();
        assert!(bound.iter().any(|b| b.id == id && b.kind == "arrow"));
    }
}

#[test]
fn bound_arrows_follow_a_moved_shape_and_unbinding_works() {
    let (mut d, id) = two_boxes_and_an_arrow();
    d.set_selection(&["b".into()]);
    let g = d.begin_move(p(350.0, 50.0), 1.0).unwrap();
    d.move_selection(&g, p(350.0, 250.0), NO);
    d.finish_move(g);
    let arrow = d.element(&id).unwrap().clone();
    let end = d.linear_point_global(&arrow, -1);
    // b is now at y 200..300; the arrow end sits on its border (within the binding gap)
    assert!(end.y > 150.0 && end.y < 350.0, "end {end:?}");
    assert!(end.x > 290.0 && end.x < 310.0, "end {end:?}");
    // the start still sits on a's border
    let start = d.linear_point_global(&arrow, 0);
    assert!(start.x >= 95.0 && start.x <= 120.0, "start {start:?}");
    // undo restores both the shape and the arrow in one step
    d.undo();
    let arrow = d.element(&id).unwrap().clone();
    assert!(close(d.linear_point_global(&arrow, -1).y, 50.0));
}

#[test]
fn dragging_an_end_point_away_unbinds_it_and_deleting_a_shape_unbinds_the_arrow() {
    let (mut d, id) = two_boxes_and_an_arrow();
    d.set_selection(std::slice::from_ref(&id));
    let (_, index) = d.linear_point_at(p(300.0, 50.0), 1.0).unwrap();
    let g = d.begin_point_drag(&id, index, p(300.0, 50.0)).unwrap();
    d.drag_point(&g, p(600.0, 500.0), 1.0, NO);
    d.finish_point_drag(g, 1.0, NO);
    let arrow = d.element(&id).unwrap();
    assert!(arrow.end_binding.is_none());
    assert!(arrow.start_binding.is_some());
    assert!(d.element("b").unwrap().bound_elements.as_ref().is_none_or(|b| b.iter().all(|b| b.id != id)));

    let (mut d, id) = two_boxes_and_an_arrow();
    d.set_selection(&["a".into()]);
    d.delete_selection();
    assert!(d.element(&id).unwrap().start_binding.is_none());
    assert!(d.element(&id).unwrap().end_binding.is_some());
}

#[test]
fn ctrl_disables_binding_while_dragging_an_end_point() {
    let (mut d, id) = two_boxes_and_an_arrow();
    d.set_selection(std::slice::from_ref(&id));
    let g = d.begin_point_drag(&id, 1, p(300.0, 50.0)).unwrap();
    let ctrl = Modifiers { ctrl: true, ..NO };
    assert_eq!(d.drag_point(&g, p(305.0, 50.0), 1.0, ctrl), None);
    assert_eq!(d.drag_point(&g, p(305.0, 50.0), 1.0, NO), Some("b".into()));
}

// ------------------------------------------------------------------------------------- text

fn container_with_text(d: &mut Document, w: f64, text: &str) -> (String, String) {
    let g = d.begin_create(ShapeTool::Rectangle, p(0.0, 0.0), 1.0, NO);
    d.update_create(&g, p(w, 60.0), None, 1.0, NO);
    let rect = d.finish_create(g, 1.0, NO).unwrap();
    let edit = d.begin_text_edit(TextTarget::InContainer(rect.clone())).unwrap();
    d.update_text_edit(&edit, text);
    let text_id = edit.id().to_string();
    d.finish_text_edit(edit, text);
    (rect, text_id)
}

#[test]
fn bound_text_wraps_to_the_container_and_grows_it() {
    let mut d = Document::new();
    let (rect, text_id) = container_with_text(&mut d, 140.0, "one two three four five six seven eight nine ten");
    let t = d.element(&text_id).unwrap().clone();
    let r = d.element(&rect).unwrap().clone();
    assert_eq!(t.container_id.as_deref(), Some(rect.as_str()));
    assert_eq!(t.original_text.as_deref(), Some("one two three four five six seven eight nine ten"));
    assert!(t.text.contains('\n'), "wrapped: {:?}", t.text);
    let max_width = r.width - 10.0;
    for line in t.text.lines() {
        assert!(excalidraw_render::text::text_width(line, t.font_family, t.font_size) <= max_width + 1e-6, "{line:?}");
    }
    assert!(r.height > 60.0, "container grew to {}", r.height);
    // centred inside the container
    assert!(close(t.x + t.width / 2.0, r.x + r.width / 2.0));
    assert!(close(t.y + t.height / 2.0, r.y + r.height / 2.0));
    assert!(
        d.element(&rect).unwrap().bound_elements.as_ref().unwrap().iter().any(|b| b.id == text_id && b.kind == "text")
    );
    assert_eq!(d.bound_text(&rect).unwrap().id, text_id);
    // the whole thing (rectangle + text) is a single undo step
    d.undo();
    assert!(d.element(&text_id).unwrap().is_deleted);
    d.undo();
    assert!(d.element(&rect).unwrap().is_deleted);
}

#[test]
fn resizing_the_container_rewraps_and_recentres_its_text() {
    let mut d = Document::new();
    let (rect, text_id) = container_with_text(&mut d, 140.0, "alpha beta gamma delta epsilon");
    d.set_selection(std::slice::from_ref(&rect));
    let before = d.element(&text_id).unwrap().text.clone();
    let r = d.element(&rect).unwrap().clone();
    resize_by(&mut d, HandleKind::SE, p(r.x + r.width, r.y + r.height), p(r.x + 400.0, r.y + r.height), NO);
    let r = d.element(&rect).unwrap().clone();
    let t = d.element(&text_id).unwrap().clone();
    assert!(r.width > 300.0);
    assert!(t.text.lines().count() < before.lines().count(), "{:?} -> {:?}", before, t.text);
    assert!(close(t.x + t.width / 2.0, r.x + r.width / 2.0));
    // moving the container moves the text with it
    let (tx, ty) = (t.x, t.y);
    d.nudge(10.0, 5.0);
    let t = d.element(&text_id).unwrap();
    assert!(close(t.x, tx + 10.0) && close(t.y, ty + 5.0));
}

#[test]
fn empty_text_leaves_nothing_behind_and_standalone_text_autosizes() {
    let mut d = Document::new();
    let edit = d.begin_text_edit(TextTarget::New { at: p(40.0, 50.0) }).unwrap();
    assert!(d.scene().hidden.contains(edit.id()));
    d.update_text_edit(&edit, "Hello\nworld!");
    let t = d.element(edit.id()).unwrap();
    assert_eq!((t.x, t.y), (40.0, 50.0));
    let (w, h) = crate::text_edit::measure_text("Hello\nworld!", 5, 20.0, 1.25);
    assert!(close(t.width, w) && close(t.height, h) && close(h, 50.0));
    let id = d.finish_text_edit(edit, "Hello\nworld!").unwrap();
    assert!(d.scene().hidden.is_empty());
    assert_eq!(d.selection(), [id.as_str()]);

    let edit = d.begin_text_edit(TextTarget::New { at: p(0.0, 0.0) }).unwrap();
    let count = d.elements().len();
    assert_eq!(d.finish_text_edit(edit, "  \n"), None);
    assert_eq!(d.elements().len(), count - 1, "an empty new text element is removed");
    // Existing text emptied: deleted, and the edit is undoable.
    let edit = d.begin_text_edit(TextTarget::Existing(id.clone())).unwrap();
    assert_eq!(d.finish_text_edit(edit, ""), None);
    assert!(d.element(&id).unwrap().is_deleted);
    d.undo();
    assert!(!d.element(&id).unwrap().is_deleted);
}

#[test]
fn opening_and_closing_the_text_editor_without_typing_changes_nothing() {
    // Text from a file: no originalText, and a width the browser measured, not us.
    let json = r#"{"elements":[{"id":"t","type":"text","x":10,"y":20,"width":123.4,"height":25,"text":"Hello","fontSize":20,"fontFamily":5,"version":7}]}"#;
    let mut d = Document::load_str(json).unwrap();
    let before = d.to_bytes().unwrap();
    let edit = d.begin_text_edit(TextTarget::Existing("t".into())).unwrap();
    assert_eq!(d.finish_text_edit(edit, "Hello").as_deref(), Some("t"));
    assert!(!d.is_dirty() && !d.can_undo(), "no save, no undo entry");
    assert_eq!(d.to_bytes().unwrap(), before);
    assert!(d.scene().hidden.is_empty());
}

#[test]
fn measure_and_wrap_match_excalidraws_rules() {
    let (w1, h1) = crate::text_edit::measure_text("a", 5, 20.0, 1.25);
    assert!(close(h1, 25.0));
    let (w3, h3) = crate::text_edit::measure_text("a\n\na", 5, 20.0, 1.25);
    assert!(close(w3, w1) && close(h3, 75.0));
    let wrapped = crate::text_edit::wrap_text("aaa bbb ccc", 5, 20.0, 1000.0);
    assert_eq!(wrapped, "aaa bbb ccc");
    let narrow = crate::text_edit::wrap_text("aaa bbb ccc", 5, 20.0, 60.0);
    assert_eq!(narrow.lines().count(), 3, "{narrow:?}");
    // a long word is broken by character
    let word = crate::text_edit::wrap_text("abcdefghijklmnopqrstuvwxyz", 5, 20.0, 50.0);
    assert!(word.lines().count() > 3 && word.replace('\n', "") == "abcdefghijklmnopqrstuvwxyz");
    // existing newlines are kept
    assert_eq!(crate::text_edit::wrap_text("a\n\nb", 5, 20.0, 1000.0), "a\n\nb");
}

// ------------------------------------------------------------------ frames, eraser, labels

#[test]
fn moving_a_frame_moves_its_children() {
    let frame =
        rect_json("f", 0.0, 0.0, 300.0, 200.0, "").replace(r#""type":"rectangle""#, r#""type":"frame","name":"F""#);
    let child = rect_json("c", 20.0, 30.0, 50.0, 40.0, r#","frameId":"f""#);
    let other = rect_json("o", 500.0, 0.0, 10.0, 10.0, "");
    let mut d = doc(&[frame, child, other]);
    d.set_selection(&["f".into()]);
    d.nudge(15.0, 25.0);
    assert_geometry(&d, "f", (15.0, 25.0, 300.0, 200.0, 0.0));
    assert_geometry(&d, "c", (35.0, 55.0, 50.0, 40.0, 0.0));
    assert_geometry(&d, "o", (500.0, 0.0, 10.0, 10.0, 0.0));
    d.undo();
    assert_geometry(&d, "c", (20.0, 30.0, 50.0, 40.0, 0.0));
}

#[test]
fn the_eraser_finds_everything_along_its_path() {
    let d = doc(&[
        rect_json("a", 0.0, 0.0, 100.0, 100.0, ""),
        rect_json("b", 300.0, 0.0, 100.0, 100.0, ""),
        rect_json("far", 0.0, 500.0, 50.0, 50.0, ""),
    ]);
    // From the left edge of a to the right edge of b along y = 50: touches both outlines.
    let hit = d.elements_hit_by_segment(p(-5.0, 50.0), p(405.0, 50.0), 1.0);
    assert_eq!(hit, ["a", "b"]);
    assert!(d.elements_hit_by_segment(p(150.0, 300.0), p(160.0, 310.0), 1.0).is_empty());
    let mut d = d;
    assert!(d.delete(&hit));
    assert!(
        d.element("a").unwrap().is_deleted
            && d.element("b").unwrap().is_deleted
            && !d.element("far").unwrap().is_deleted
    );
    d.undo();
    assert!(!d.element("a").unwrap().is_deleted);
}

#[test]
fn labels_on_arrows_follow_the_arrow() {
    let mut d = Document::new();
    let g = d.begin_create(ShapeTool::Arrow, p(0.0, 0.0), 1.0, NO);
    d.update_create(&g, p(300.0, 0.0), None, 1.0, NO);
    let arrow = d.finish_create(g, 1.0, NO).unwrap();
    let edit = d.begin_text_edit(TextTarget::InContainer(arrow.clone())).unwrap();
    d.update_text_edit(&edit, "label");
    let text_id = edit.id().to_string();
    assert_eq!(d.finish_text_edit(edit, "label"), Some(arrow.clone()));
    // The label sits at the middle of the arrow (the editor layout reports where).
    let label_centre = |d: &mut Document| {
        let e = d.begin_text_edit(TextTarget::Existing(text_id.clone())).unwrap();
        let l = d.text_editor_layout(&e).unwrap();
        d.finish_text_edit(e, "label");
        (l.x + l.width / 2.0, l.y + l.height / 2.0)
    };
    let (cx, cy) = label_centre(&mut d);
    assert!(close(cx, 150.0) && close(cy, 0.0), "label centre {cx},{cy}");
    // Drag the arrow's end point: the label stays at the middle.
    d.set_selection(std::slice::from_ref(&arrow));
    let g = d.begin_point_drag(&arrow, 1, p(300.0, 0.0)).unwrap();
    d.drag_point(&g, p(300.0, 200.0), 1.0, NO);
    d.finish_point_drag(g, 1.0, NO);
    let (cx, cy) = label_centre(&mut d);
    assert!(close(cx, 150.0) && close(cy, 100.0), "label centre {cx},{cy}");
}

#[test]
fn ids_in_obsidian_files_are_block_reference_safe() {
    let text = "---\nexcalidraw-plugin: parsed\n---\n\n## Text Elements\n\n%%\n## Drawing\n```json\n{\"type\":\"excalidraw\",\"version\":2,\"elements\":[],\"appState\":{},\"files\":{}}\n```\n%%\n";
    let mut d = Document::load_str(text).unwrap();
    let g = d.begin_create(ShapeTool::Rectangle, p(0.0, 0.0), 1.0, NO);
    d.update_create(&g, p(10.0, 10.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_eq!(id.len(), 8);
    assert!(id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
    let edit = d.begin_text_edit(TextTarget::New { at: p(50.0, 50.0) }).unwrap();
    let tid = edit.id().to_string();
    d.finish_text_edit(edit, "Note");
    let saved = String::from_utf8(d.to_bytes().unwrap()).unwrap();
    assert!(saved.contains(&format!("## Text Elements\nNote ^{tid}\n\n")), "{saved}");
}

#[test]
fn the_erase_preview_fades_without_dirtying_the_document() {
    let mut d = doc(&[rect_json("a", 0.0, 0.0, 100.0, 100.0, "")]);
    let revision = d.revision();
    d.set_erase_preview(&["a".to_string()]);
    assert!(d.revision() > revision, "the scene must be redrawn");
    assert!(!d.is_dirty(), "a preview is not a change to the file");
    let render = |d: &Document| {
        let mut pm = excalidraw_render::tiny_skia::Pixmap::new(120, 120).unwrap();
        pm.fill(excalidraw_render::tiny_skia::Color::WHITE);
        excalidraw_render::render(&d.snapshot(), &mut pm.as_mut(), excalidraw_render::tiny_skia::Transform::identity());
        pm.pixel(0, 50).unwrap().red()
    };
    let faded = render(&d);
    d.set_erase_preview(&[]);
    let solid = render(&d);
    assert!(faded > solid, "faded stroke is lighter: {faded} vs {solid}");
    assert!(d.raw_element("a").unwrap().get("faded").is_none());
}
