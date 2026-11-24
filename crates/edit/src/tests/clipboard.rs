//! Copy, cut and paste: the clipboard JSON, fresh ids, remapped references, placement and undo.

use serde_json::Value;

use super::editing::{doc, rect_json};
use crate::{Document, Point};

fn ids(d: &Document) -> Vec<String> {
    d.elements().iter().filter(|e| !e.is_deleted).map(|e| e.id.clone()).collect()
}

fn select(d: &mut Document, ids: &[&str]) {
    d.set_selection(&ids.iter().map(|s| s.to_string()).collect::<Vec<_>>());
}

/// A rectangle with bound text and an arrow from it to a second rectangle.
fn bound_scene() -> Document {
    let text = r##"{"id":"t","type":"text","x":110,"y":110,"width":40,"height":25,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":["g1"],"frameId":null,"roundness":null,"seed":1,"version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false,"text":"hi","fontSize":20,"fontFamily":5,"textAlign":"center","verticalAlign":"middle","containerId":"a","originalText":"hi","autoResize":true,"lineHeight":1.25}"##;
    let arrow = r##"{"id":"w","type":"arrow","x":300,"y":150,"width":100,"height":0,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"roundness":null,"seed":1,"version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false,"points":[[0,0],[100,0]],"lastCommittedPoint":null,"startBinding":{"elementId":"a","focus":0,"gap":1},"endBinding":{"elementId":"b","focus":0,"gap":1},"startArrowhead":null,"endArrowhead":"arrow","elbowed":false}"##;
    doc(&[
        rect_json("a", 100.0, 100.0, 200.0, 100.0, "").replace(r#""groupIds":[],"#, r#""groupIds":["g1"],"#).replace(
            r#""boundElements":null"#,
            r#""boundElements":[{"id":"t","type":"text"},{"id":"w","type":"arrow"}]"#,
        ),
        text.to_string(),
        rect_json("b", 400.0, 100.0, 200.0, 100.0, "")
            .replace(r#""boundElements":null"#, r#""boundElements":[{"id":"w","type":"arrow"}]"#),
        arrow.to_string(),
    ])
}

#[test]
fn copy_writes_excalidraw_clipboard_json_with_bound_text() {
    let mut d = bound_scene();
    assert_eq!(d.copy_selection(), None, "nothing selected, nothing copied");
    select(&mut d, &["a"]);
    let before = d.revision();
    let v: Value = serde_json::from_str(&d.copy_selection().unwrap()).unwrap();
    assert_eq!(v["type"], "excalidraw/clipboard");
    let copied: Vec<&str> = v["elements"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(copied, ["a", "t"], "the container and its text, in z-order");
    assert_eq!(d.revision(), before, "copying changes nothing");
}

#[test]
fn paste_gives_fresh_ids_and_remaps_or_drops_references() {
    let mut d = bound_scene();
    select(&mut d, &["a", "w"]);
    let clip = d.copy_selection().unwrap();
    assert!(d.paste(&clip, Point::new(1000.0, 1000.0), 2000.0));
    let all = ids(&d);
    assert_eq!(all.len(), 7, "a, its text and the arrow were added on top");
    let new: Vec<_> = all[4..].iter().map(|id| d.element(id).unwrap().clone()).collect();
    let (a2, t2, w2) = (&new[0], &new[1], &new[2]);
    assert!(new.iter().all(|e| !["a", "t", "b", "w"].contains(&e.id.as_str())));
    // Selected: what stands alone, not the bound text.
    assert_eq!(d.selection(), [a2.id.clone(), w2.id.clone()]);
    // The text follows its new container, the arrow its new start; the end pointed at `b`, which
    // was not copied, so that binding is gone.
    assert_eq!(t2.container_id.as_deref(), Some(a2.id.as_str()));
    let bound: Vec<&str> = a2.bound_elements.as_ref().unwrap().iter().map(|b| b.id.as_str()).collect();
    assert_eq!(bound, [t2.id.as_str(), w2.id.as_str()]);
    assert_eq!(w2.start_binding.as_ref().unwrap().element_id, a2.id);
    assert!(w2.end_binding.is_none());
    assert_eq!(d.raw_element(&w2.id).unwrap()["endBinding"], Value::Null);
    // One new group for the old one, shared by the copies.
    assert_eq!(a2.group_ids, t2.group_ids);
    assert_ne!(a2.group_ids, ["g1"]);
    assert_ne!(a2.seed, 1.0, "a new seed, like Excalidraw's paste");
    // The originals are untouched.
    assert_eq!(d.element("w").unwrap().end_binding.as_ref().unwrap().element_id, "b");
    assert_eq!(d.element("b").unwrap().bound_elements.as_ref().unwrap().len(), 1);
    // Centred on the paste point, keeping the layout: a spans 100..300 and the arrow 300..400.
    let b = d.common_bounds(&[a2.id.clone(), t2.id.clone(), w2.id.clone()]).unwrap();
    assert!((b.x + b.width / 2.0 - 1000.0).abs() < 1.0 && (b.y + b.height / 2.0 - 1000.0).abs() < 1.0, "{b:?}");
    assert!((w2.x - a2.x - 200.0).abs() < 1e-9);

    // One undo entry for the whole paste.
    assert!(d.undo());
    assert_eq!(ids(&d), ["a", "t", "b", "w"]);
    assert!(d.redo());
    assert_eq!(ids(&d).len(), 7);
}

#[test]
fn cut_is_copy_then_delete_in_one_undo_step() {
    let mut d = bound_scene();
    select(&mut d, &["b"]);
    let clip = d.cut_selection().unwrap();
    assert_eq!(ids(&d), ["a", "t", "w"]);
    assert!(d.element("w").unwrap().end_binding.is_none(), "the arrow lets go of the cut shape");
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0));
    assert_eq!(ids(&d).len(), 4);
    assert!(d.undo() && d.undo());
    assert_eq!(ids(&d), ["a", "t", "b", "w"]);
    assert_eq!(d.element("w").unwrap().end_binding.as_ref().unwrap().element_id, "b");
}

#[test]
fn paste_accepts_a_whole_file_and_carries_image_files_along() {
    let image = rect_json("i", 0.0, 0.0, 10.0, 10.0, r#","fileId":"f1","status":"saved","scale":[1,1]"#)
        .replace(r#""type":"rectangle""#, r#""type":"image""#);
    let file = format!(
        r##"{{"type":"excalidraw","version":2,"elements":[{image},{}],"files":{{"f1":{{"mimeType":"image/png","id":"f1","dataURL":"data:image/png;base64,AAAA","created":1}},"unused":{{"mimeType":"image/png","id":"unused","dataURL":"data:image/png;base64,BBBB"}}}}}}"##,
        rect_json("gone", 0.0, 0.0, 10.0, 10.0, "").replace(r#""isDeleted":false"#, r#""isDeleted":true"#),
    );
    let mut d = doc(&[]);
    assert!(d.paste(&file, Point::new(50.0, 50.0), 1000.0));
    assert_eq!(ids(&d).len(), 1, "the deleted element stays behind");
    let saved: Value = serde_json::from_str(&d.serialize().unwrap()).unwrap();
    assert_eq!(saved["files"]["f1"]["dataURL"], "data:image/png;base64,AAAA");
    assert!(d.snapshot().files.contains_key("f1"), "the renderer has the image");

    // Copying the image again takes only the file it uses.
    let v: Value = serde_json::from_str(&d.copy_selection().unwrap()).unwrap();
    let files: Vec<&String> = v["files"].as_object().unwrap().keys().collect();
    assert_eq!(files, ["f1"]);
}

#[test]
fn other_text_becomes_one_text_element_per_line() {
    let mut d = doc(&[]);
    assert!(!d.paste("  \n\n", Point::new(0.0, 0.0), 1000.0), "blank text pastes nothing");
    assert!(!d.is_dirty());
    assert!(d.paste("first\r\nsecond line\n\n{\"type\":\"other\"}", Point::new(500.0, 300.0), 1000.0));
    let els: Vec<_> = d.elements().to_vec();
    let texts: Vec<&str> = els.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["first", "second line", "{\"type\":\"other\"}"]);
    assert_eq!(d.selection().len(), 3);
    for e in &els {
        assert!((e.x + e.width / 2.0 - 500.0).abs() < 1e-6, "centred on the paste point");
        assert!(e.auto_resize);
    }
    assert!((els[0].y + els[0].height / 2.0 - 300.0).abs() < 1e-6);
    // 10 between lines, and a line's worth more for the blank one.
    assert!((els[1].y - (els[0].y + els[0].height + 10.0)).abs() < 1e-6);
    assert!((els[2].y - (els[1].y + els[1].height + 10.0 + els[1].height + 10.0)).abs() < 1e-6);
    assert!(d.undo());
    assert!(ids(&d).is_empty());
}

#[test]
fn long_pasted_text_wraps_at_half_the_visible_width() {
    let mut d = doc(&[]);
    let long = "word ".repeat(60);
    assert!(d.paste(&long, Point::new(0.0, 0.0), 600.0));
    let e = &d.elements()[0];
    assert!(e.text.contains('\n'), "wrapped");
    assert!(e.width <= 300.0 + 1e-6, "no wider than half of what is visible: {}", e.width);
    assert!(!e.auto_resize);
    assert_eq!(e.original_text.as_deref(), Some(long.trim()));
}

#[test]
fn pasting_into_another_document_uses_that_document_s_id_style() {
    let mut src = doc(&[rect_json("a", 0.0, 0.0, 10.0, 10.0, "")]);
    select(&mut src, &["a"]);
    let clip = src.copy_selection().unwrap();
    let mut plain = Document::load(&super::fixtures()[0]).unwrap();
    let before = ids(&plain).len();
    assert!(plain.paste(&clip, Point::new(0.0, 0.0), 1000.0));
    assert_eq!(ids(&plain).len(), before + 1);
    let [id] = plain.selection() else { panic!("one element pasted") };
    assert_eq!(id.len(), 21, "a nanoid in a plain file");
}
