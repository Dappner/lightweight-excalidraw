//! Grid mode: reading and writing `appState`, and snapping each gesture the way `App.tsx` calls
//! `getGridPoint`.

use serde_json::Value;

use super::editing::{doc, rect_json};
use crate::{Document, HandleKind, ImagePlacement, ImageSource, Modifiers, Point, ShapeTool};

const NO: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };
const CTRL: Modifiers = Modifiers { shift: false, alt: false, ctrl: true };
const SHIFT: Modifiers = Modifiers { shift: true, alt: false, ctrl: false };

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn with_grid(elements: &[String]) -> Document {
    let mut d = doc(elements);
    assert!(d.toggle_grid_mode());
    d
}

fn app_state(d: &Document) -> serde_json::Map<String, Value> {
    let v: Value = serde_json::from_str(&d.serialize().unwrap()).unwrap();
    v["appState"].as_object().unwrap().clone()
}

fn xywh(d: &Document, id: &str) -> (f64, f64, f64, f64) {
    let e = d.element(id).unwrap();
    (e.x, e.y, e.width, e.height)
}

#[test]
fn grid_settings_are_read_like_restore_app_state() {
    let load = |app_state: &str| {
        Document::load_str(&format!(r#"{{"type":"excalidraw","elements":[],"appState":{app_state}}}"#)).unwrap().grid()
    };
    let g = load("{}");
    assert_eq!((g.size, g.step, g.enabled), (20.0, 5, false));
    // Older files: `gridSize: null` meant off; it is the default size now.
    let g = load(r#"{"gridSize":null}"#);
    assert_eq!((g.size, g.enabled), (20.0, false));
    let g = load(r#"{"gridSize":12.5,"gridStep":0,"gridModeEnabled":true}"#);
    assert_eq!((g.size, g.step, g.enabled), (13.0, 1, true));
    let g = load(r#"{"gridSize":500,"gridStep":"x","gridModeEnabled":"yes"}"#);
    assert_eq!((g.size, g.step, g.enabled), (100.0, 5, false));
    assert_eq!(Document::new().effective_grid_size(), None);
}

#[test]
fn toggling_writes_app_state_in_place_without_an_undo_step() {
    let mut d = Document::load_str(
        r##"{"type":"excalidraw","version":2,"elements":[],"appState":{"viewBackgroundColor":"#fafafa","gridSize":null,"unknownKey":42},"files":{}}"##,
    )
    .unwrap();
    assert!(!d.is_dirty());
    assert!(d.toggle_grid_mode());
    assert!(d.is_dirty(), "the file changes");
    let state = app_state(&d);
    let keys: Vec<&str> = state.keys().map(String::as_str).collect();
    // `gridSize` keeps its place; what was missing is added at the end.
    assert_eq!(keys, ["viewBackgroundColor", "gridSize", "unknownKey", "gridStep", "gridModeEnabled"]);
    assert_eq!(state["gridSize"], 20);
    assert_eq!(state["gridStep"], 5);
    assert_eq!(state["gridModeEnabled"], true);
    assert_eq!(state["unknownKey"], 42);
    assert_eq!(d.effective_grid_size(), Some(20.0));

    // Not an undo step (`CaptureUpdateAction.EVENTUALLY`, and undo never restores the grid).
    assert!(!d.undo());
    assert!(d.grid().enabled);

    // Off again: only `gridModeEnabled` changes.
    let before = d.serialize().unwrap();
    assert!(!d.toggle_grid_mode());
    assert_eq!(d.serialize().unwrap(), before.replace(r#""gridModeEnabled":true"#, r#""gridModeEnabled":false"#));

    // A file that has all three keys keeps them where they are.
    let mut d = Document::load_str(
        r##"{"type":"excalidraw","elements":[],"appState":{"gridSize":10,"gridStep":4,"gridModeEnabled":false,"viewBackgroundColor":"#ffffff"}}"##,
    )
    .unwrap();
    d.toggle_grid_mode();
    let state = app_state(&d);
    let keys: Vec<&str> = state.keys().map(String::as_str).collect();
    assert_eq!(keys, ["gridSize", "gridStep", "gridModeEnabled", "viewBackgroundColor"]);
    assert_eq!((state["gridSize"].clone(), state["gridStep"].clone()), (10.into(), 4.into()));
}

#[test]
fn obsidian_notes_keep_the_grid_and_their_markdown() {
    let text = "---\nexcalidraw-plugin: parsed\n---\n\n# Notes\n\n## Text Elements\n\n%%\n## Drawing\n```json\n{\"type\":\"excalidraw\",\"version\":2,\"elements\":[],\"appState\":{\"gridSize\":null,\"viewBackgroundColor\":\"#ffffff\"},\"files\":{}}\n```\n%%\n";
    let mut d = Document::load_str(text).unwrap();
    d.toggle_grid_mode();
    let saved = String::from_utf8(d.to_bytes().unwrap()).unwrap();
    assert!(saved.starts_with("---\nexcalidraw-plugin: parsed\n---\n\n# Notes\n"), "{saved}");
    let again = Document::load_str(&saved).unwrap();
    assert!(again.grid().enabled);
    assert_eq!(again.grid().size, 20.0);
}

#[test]
fn drawn_shapes_start_and_end_on_the_grid_unless_cmd_is_held() {
    let mut d = with_grid(&[]);
    let g = d.begin_create(ShapeTool::Rectangle, p(13.0, 27.0), 1.0, NO);
    d.update_create(&g, p(88.0, 61.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_eq!(xywh(&d, &id), (20.0, 20.0, 60.0, 40.0));

    // Cmd/Ctrl: no snapping, at the start or while dragging.
    let g = d.begin_create(ShapeTool::Ellipse, p(13.0, 27.0), 1.0, CTRL);
    d.update_create(&g, p(88.0, 61.0), None, 1.0, CTRL);
    let id = d.finish_create(g, 1.0, CTRL).unwrap();
    assert_eq!(xywh(&d, &id), (13.0, 27.0, 75.0, 34.0));

    // Frames too (`createFrameElementOnPointerDown`).
    let g = d.begin_create(ShapeTool::Frame, p(-9.0, 211.0), 1.0, NO);
    d.update_create(&g, p(395.0, 389.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    assert_eq!(xywh(&d, &id), (0.0, 220.0, 400.0, 160.0));

    // Lines and arrows: the start and the dragged end.
    let g = d.begin_create(ShapeTool::Line, p(13.0, 27.0), 1.0, NO);
    d.update_create(&g, p(88.0, 61.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    let line = d.element(&id).unwrap();
    assert_eq!((line.x, line.y), (20.0, 20.0));
    assert_eq!(line.points, vec![[0.0, 0.0], [60.0, 40.0]]);

    // Freedraw never snaps (`getGridPoint(origin, null)`).
    let g = d.begin_create(ShapeTool::Freedraw, p(13.0, 27.0), 1.0, NO);
    d.update_create(&g, p(31.0, 33.0), None, 1.0, NO);
    let id = d.finish_create(g, 1.0, NO).unwrap();
    let stroke = d.element(&id).unwrap();
    assert_eq!((stroke.x, stroke.y), (13.0, 27.0));
    assert_eq!(stroke.points[1], [18.0, 6.0]);
}

#[test]
fn dragging_snaps_the_selections_corner_and_nudging_moves_by_the_grid() {
    let mut d = with_grid(&[rect_json("a", 3.0, 7.0, 50.0, 50.0, "")]);
    d.set_selection(&["a".into()]);
    let g = d.begin_move(p(10.0, 10.0), 1.0).unwrap();
    // Unsnapped the corner would be at (30, 49); it lands on (40, 40).
    d.move_selection(&g, p(37.0, 52.0), NO);
    assert_eq!(xywh(&d, "a"), (40.0, 40.0, 50.0, 50.0));
    d.move_selection(&g, p(37.0, 52.0), CTRL);
    assert_eq!(xywh(&d, "a"), (30.0, 49.0, 50.0, 50.0));
    d.move_selection(&g, p(37.0, 52.0), NO);
    d.finish_move(g);

    // Arrow keys: the grid size, Shift 1, and no snapping.
    assert_eq!((d.nudge_step(false), d.nudge_step(true)), (20.0, 1.0));
    d.nudge(d.nudge_step(true), 0.0);
    d.nudge(0.0, d.nudge_step(false));
    assert_eq!(xywh(&d, "a"), (41.0, 60.0, 50.0, 50.0));
    d.toggle_grid_mode();
    assert_eq!((d.nudge_step(false), d.nudge_step(true)), (1.0, 5.0));
}

#[test]
fn resizing_snaps_the_dragged_handle_and_rotating_the_pointer() {
    let mut d = with_grid(&[rect_json("a", 0.0, 0.0, 100.0, 100.0, "")]);
    d.set_selection(&["a".into()]);
    let g = d.begin_resize(HandleKind::SE, p(100.0, 100.0)).unwrap();
    d.resize(&g, p(133.0, 147.0), NO);
    assert_eq!(xywh(&d, "a"), (0.0, 0.0, 140.0, 140.0));
    d.resize(&g, p(133.0, 147.0), CTRL);
    assert_eq!(xywh(&d, "a"), (0.0, 0.0, 133.0, 147.0));
    d.resize(&g, p(133.0, 147.0), NO);
    d.finish_resize(g, 1.0);

    // A 140 square centred on (70, 70): the pointer at (143, 4) is taken as (140, 0), 45 degrees.
    let g = d.begin_rotate(p(70.0, -40.0)).unwrap();
    d.rotate(&g, p(143.0, 4.0), NO);
    let angle = d.element("a").unwrap().angle;
    assert!((angle - std::f64::consts::FRAC_PI_4).abs() < 1e-9, "{angle}");
    d.rotate(&g, p(143.0, 4.0), CTRL);
    assert!((d.element("a").unwrap().angle - std::f64::consts::FRAC_PI_4).abs() > 1e-3);
    d.finish_rotate(g, 1.0);
}

#[test]
fn dragged_line_points_snap_to_the_grid() {
    let line = r##"{"id":"l","type":"line","x":0,"y":0,"width":100,"height":0,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":0,"opacity":100,"groupIds":[],"frameId":null,"roundness":null,"seed":1,"version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false,"points":[[0,0],[100,0]],"lastCommittedPoint":null,"startBinding":null,"endBinding":null,"startArrowhead":null,"endArrowhead":null}"##;
    let mut d = with_grid(&[line.to_string()]);
    // Grabbed 3 units right of the point: the point, not the pointer, goes on the grid.
    let g = d.begin_point_drag("l", 1, p(103.0, 0.0)).unwrap();
    d.drag_point(&g, p(136.0, 47.0), 1.0, NO);
    assert_eq!(d.element("l").unwrap().points[1], [140.0, 40.0]);
    d.drag_point(&g, p(136.0, 47.0), 1.0, CTRL);
    assert_eq!(d.element("l").unwrap().points[1], [133.0, 47.0]);
    // Shift: the snapped pointer, then the 15 degree lock (`_getShiftLockedDelta`).
    d.drag_point(&g, p(143.0, 4.0), 1.0, SHIFT);
    assert_eq!(d.element("l").unwrap().points[1], [140.0, 0.0]);
    d.finish_point_drag(g, 1.0, NO);
}

#[test]
fn pasted_elements_and_inserted_images_land_on_the_grid() {
    let mut d = with_grid(&[rect_json("a", 0.0, 0.0, 50.0, 30.0, "")]);
    d.set_selection(&["a".into()]);
    let clip = d.copy_selection().unwrap();
    // The corner would be at (101 - 25, 103 - 15) = (76, 88): snapped to (80, 80).
    assert!(d.paste(&clip, p(101.0, 103.0), 1000.0, false));
    let id = d.selection()[0].clone();
    assert_eq!(xywh(&d, &id), (80.0, 80.0, 50.0, 30.0));

    let png = {
        let mut pm = excalidraw_render::tiny_skia::Pixmap::new(40, 20).unwrap();
        pm.fill(excalidraw_render::tiny_skia::Color::BLACK);
        pm.encode_png().unwrap()
    };
    let place = ImagePlacement { at: p(33.0, 47.0), canvas_height: 1000.0, zoom: 1.0, into_frame: true };
    let id = d.insert_image(ImageSource::File(&png), place).unwrap();
    // Centred on (40, 40).
    assert_eq!(xywh(&d, &id), (20.0, 30.0, 40.0, 20.0));
}
