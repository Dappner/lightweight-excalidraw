//! Copy, cut and paste: the clipboard JSON, fresh ids, remapped references, placement and undo.

use base64::Engine;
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
    assert!(d.paste(&clip, Point::new(1000.0, 1000.0), 2000.0, false));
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
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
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
    assert!(d.paste(&file, Point::new(50.0, 50.0), 1000.0, false));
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
    assert!(!d.paste("  \n\n", Point::new(0.0, 0.0), 1000.0, false), "blank text pastes nothing");
    assert!(!d.is_dirty());
    assert!(d.paste("first\r\nsecond line\n\n{\"type\":\"other\"}", Point::new(500.0, 300.0), 1000.0, false));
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
    assert!(d.paste(&long, Point::new(0.0, 0.0), 600.0, false));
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
    assert!(plain.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    assert_eq!(ids(&plain).len(), before + 1);
    let [id] = plain.selection() else { panic!("one element pasted") };
    assert_eq!(id.len(), 21, "a nanoid in a plain file");
}

#[test]
fn plain_paste_keeps_all_the_text_as_one_element() {
    let mut d = doc(&[]);
    assert!(!d.paste("  \n\n", Point::new(0.0, 0.0), 1000.0, true), "blank text pastes nothing");
    assert!(d.paste("first\r\n\n  second line  \n", Point::new(500.0, 300.0), 1000.0, true));
    let [e] = d.elements() else { panic!("one element for all the text") };
    assert_eq!(e.text, "first\n\n  second line");
    assert_eq!(e.original_text.as_deref(), Some("first\n\n  second line"));
    assert!(e.auto_resize);
    // Three lines tall, centred on the paste point.
    let line = 20.0 * 1.25;
    assert!((e.height - 3.0 * line).abs() < 1e-6, "{}", e.height);
    assert!((e.x + e.width / 2.0 - 500.0).abs() < 1e-6 && (e.y + e.height / 2.0 - 300.0).abs() < 1e-6);
    assert_eq!(d.selection(), std::slice::from_ref(&e.id));
    assert!(d.undo());
    assert!(ids(&d).is_empty());

    // Wrapped as a whole at half the visible width, line breaks kept.
    let long = format!("short\n{}", "word ".repeat(60));
    assert!(d.paste(&long, Point::new(0.0, 0.0), 600.0, true));
    let e = d.elements().iter().find(|e| !e.is_deleted).unwrap();
    assert!(e.text.starts_with("short\nword") && e.text.lines().count() > 2);
    assert!(e.width <= 300.0 + 1e-6 && !e.auto_resize);
}

#[test]
fn plain_paste_of_elements_keeps_their_seeds() {
    let mut src = doc(&[rect_json("a", 0.0, 0.0, 10.0, 10.0, "").replace(r#""seed":1"#, r#""seed":777"#)]);
    select(&mut src, &["a"]);
    let clip = src.copy_selection().unwrap();
    let mut d = doc(&[]);
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, true));
    assert_eq!(d.elements()[0].seed, 777.0, "`retainSeed`");
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    assert_ne!(d.elements()[1].seed, 777.0);
}

fn frame_json(id: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    rect_json(id, x, y, w, h, r#","name":null"#).replace(r#""type":"rectangle""#, r#""type":"frame""#)
}

fn clip_of(elements: &[String], ids: &[&str]) -> String {
    let mut src = doc(elements);
    select(&mut src, ids);
    src.copy_selection().unwrap()
}

fn frame_of(d: &Document, id: &str) -> Option<String> {
    d.element(id).unwrap().frame_id.clone()
}

#[test]
fn pasted_elements_join_the_top_layer_frame_under_the_cursor() {
    let mut d = doc(&[
        frame_json("f1", 0.0, 0.0, 500.0, 500.0),
        frame_json("f2", 0.0, 0.0, 300.0, 300.0),
        rect_json("other", 900.0, 900.0, 10.0, 10.0, ""),
    ]);
    let before = ids(&d);
    let clip = clip_of(&[rect_json("a", 0.0, 0.0, 50.0, 50.0, "")], &["a"]);

    // Both frames hold the point; the later one is on top.
    assert!(d.paste(&clip, Point::new(100.0, 100.0), 1000.0, false));
    let [id] = d.selection() else { panic!() };
    assert_eq!(frame_of(&d, id).as_deref(), Some("f2"));
    // Only the frame's edge counts as inside, and only f1 reaches there.
    assert!(d.paste(&clip, Point::new(400.0, 400.0), 1000.0, false));
    let [id] = d.selection() else { panic!() };
    assert_eq!(frame_of(&d, id).as_deref(), Some("f1"));
    // Outside every frame: not adopted, even though it overlaps nothing.
    assert!(d.paste(&clip, Point::new(700.0, 700.0), 1000.0, false));
    let [id] = d.selection() else { panic!() };
    assert_eq!(frame_of(&d, id), None);

    // The paste goes on top; adopting changes no z-order. One undo per paste.
    let after = ids(&d);
    assert_eq!(after[..before.len()], before[..]);
    assert_eq!(after.len(), before.len() + 3);
    assert!(d.undo() && d.undo());
    assert_eq!(ids(&d).len(), before.len() + 1);
    assert!(d.undo());
    assert_eq!(ids(&d), before);
    assert!(d.redo());
    let [pasted] = &ids(&d)[before.len()..] else { panic!() };
    assert_eq!(frame_of(&d, pasted).as_deref(), Some("f2"), "redo brings the membership back");
}

#[test]
fn only_pasted_elements_that_overlap_the_frame_join_it() {
    let frame = frame_json("f", 0.0, 0.0, 500.0, 500.0);
    let plain_row = [
        rect_json("a", 0.0, 0.0, 100.0, 100.0, ""),
        rect_json("b", 1500.0, 0.0, 100.0, 100.0, ""),
        rect_json("c", 3000.0, 0.0, 100.0, 100.0, ""),
    ];
    // Centred on the cursor, `b` lands in the frame and `a` and `c` far to either side.
    let mut d = doc(std::slice::from_ref(&frame));
    assert!(d.paste(&clip_of(&plain_row, &["a", "b", "c"]), Point::new(250.0, 250.0), 1000.0, false));
    let pasted: Vec<String> = ids(&d)[1..].to_vec();
    let members: Vec<bool> = pasted.iter().map(|id| frame_of(&d, id).is_some()).collect();
    assert_eq!(members, [false, true, false]);

    // Grouped, the whole group goes in when any member overlaps.
    let grouped: Vec<String> = plain_row.iter().map(|r| r.replace(r#""groupIds":[]"#, r#""groupIds":["g"]"#)).collect();
    let mut d = doc(std::slice::from_ref(&frame));
    assert!(d.paste(&clip_of(&grouped, &["a", "b", "c"]), Point::new(250.0, 250.0), 1000.0, false));
    assert!(ids(&d)[1..].iter().all(|id| frame_of(&d, id).as_deref() == Some("f")));

    // An element around the whole frame overlaps it too, and its bound text comes along.
    let big = rect_json("big", 0.0, 0.0, 2000.0, 2000.0, "")
        .replace(r#""boundElements":null"#, r#""boundElements":[{"id":"t","type":"text"}]"#);
    let text = r##"{"id":"t","type":"text","x":900,"y":950,"width":40,"height":25,"angle":0,"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"strokeStyle":"solid","roughness":1,"opacity":100,"groupIds":[],"frameId":null,"roundness":null,"seed":1,"version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false,"text":"hi","fontSize":20,"fontFamily":5,"textAlign":"center","verticalAlign":"middle","containerId":"big","originalText":"hi","autoResize":true,"lineHeight":1.25}"##;
    let mut d = doc(std::slice::from_ref(&frame));
    assert!(d.paste(&clip_of(&[big, text.to_string()], &["big"]), Point::new(250.0, 250.0), 1000.0, false));
    let all = ids(&d);
    assert_eq!(frame_of(&d, &all[1]).as_deref(), Some("f"), "the container");
    assert_eq!(frame_of(&d, &all[2]).as_deref(), Some("f"), "its text");
}

#[test]
fn a_pasted_frame_is_not_adopted_and_keeps_its_own_children() {
    let clip = clip_of(
        &[
            frame_json("g", 0.0, 0.0, 100.0, 100.0),
            rect_json("c", 10.0, 10.0, 20.0, 20.0, r#","frameId":"g""#).replace(r#""frameId":null,"#, ""),
        ],
        &["g"],
    );
    let mut d = doc(&[frame_json("f", 0.0, 0.0, 500.0, 500.0)]);
    assert!(d.paste(&clip, Point::new(250.0, 250.0), 1000.0, false));
    let all = ids(&d);
    assert_eq!(all.len(), 3);
    assert_eq!(frame_of(&d, &all[1]), None, "frames do not nest");
    assert_eq!(frame_of(&d, &all[2]).as_deref(), Some(all[1].as_str()), "the child stays in the pasted frame");
}

#[test]
fn pasted_text_lines_each_join_the_frame_at_their_own_position() {
    let mut d = doc(&[frame_json("f", 0.0, 0.0, 400.0, 40.0)]);
    assert!(d.paste("inside\nbelow the frame", Point::new(200.0, 10.0), 1000.0, false));
    let all = ids(&d);
    assert_eq!(frame_of(&d, &all[1]).as_deref(), Some("f"));
    assert_eq!(frame_of(&d, &all[2]), None, "the second line starts at y = 45");
    // One plain element is placed once, at the cursor.
    assert!(d.paste("one\ntwo", Point::new(200.0, 10.0), 1000.0, true));
    assert_eq!(frame_of(&d, ids(&d).last().unwrap()).as_deref(), Some("f"));
}

#[test]
fn a_pasted_binding_keeps_fields_this_program_does_not_know() {
    let mut d = bound_scene();
    let clip =
        d.serialize().unwrap().replace(r#"{"id":"t","type":"text"}"#, r#"{"id":"t","type":"text","note":"keep"}"#);
    let mut target = Document::new();
    assert!(target.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    let all = ids(&target);
    let bound = target.raw_element(&all[0]).unwrap()["boundElements"].as_array().unwrap().clone();
    assert_eq!(bound.len(), 2);
    assert_eq!(bound[0]["id"], all[1].as_str());
    assert_eq!(bound[0]["note"], "keep");
    d.undo();
}

/// A document with these elements and this `files` JSON object.
fn doc_with_files(elements: &[String], files: &str) -> Document {
    Document::load_str(&format!(
        r##"{{"type":"excalidraw","version":2,"source":"x","elements":[{}],"appState":{{}},"files":{files}}}"##,
        elements.join(",")
    ))
    .unwrap()
}

fn image_json(id: &str, file: &str) -> String {
    rect_json(id, 0.0, 0.0, 10.0, 10.0, &format!(r#","fileId":"{file}","status":"saved","scale":[1,1]"#))
        .replace(r#""type":"rectangle""#, r#""type":"image""#)
}

fn png_file(id: &str, data: &str) -> String {
    format!(r#""{id}":{{"mimeType":"image/png","id":"{id}","dataURL":"data:image/png;base64,{data}","created":1}}"#)
}

fn saved_files(d: &Document) -> serde_json::Map<String, Value> {
    let v: Value = serde_json::from_str(&d.serialize().unwrap()).unwrap();
    v["files"].as_object().unwrap().clone()
}

#[test]
fn a_pasted_image_whose_file_id_means_other_data_here_gets_its_own_id() {
    // Two drawings that both call their (different) image `png1`, as Obsidian numbers them.
    let clip = clip_with_files(&[image_json("i", "png1")], &png_file("png1", "BBBB"));
    let mut d = doc_with_files(&[image_json("mine", "png1")], &format!("{{{}}}", png_file("png1", "AAAA")));
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    let pasted = ids(&d)[1].clone();
    let file = d.element(&pasted).unwrap().file_id.clone().unwrap();
    let bytes = base64::engine::general_purpose::STANDARD.decode("BBBB").unwrap();
    assert_eq!(file, sha1_smol::Sha1::from(&bytes).digest().to_string(), "the SHA-1 of its bytes");
    let files = saved_files(&d);
    assert_eq!(files["png1"]["dataURL"], "data:image/png;base64,AAAA", "the drawing's own image is untouched");
    assert_eq!(files[&file]["dataURL"], "data:image/png;base64,BBBB");
    assert_eq!(files[&file]["id"], file.as_str());
    assert_eq!(d.element("mine").unwrap().file_id.as_deref(), Some("png1"));
    assert!(d.snapshot().files.contains_key(&file), "the renderer has the pasted image");

    // Pasting it again reuses the renamed copy.
    assert!(d.paste(&clip, Point::new(100.0, 0.0), 1000.0, false));
    assert_eq!(d.element(&ids(&d)[2]).unwrap().file_id.as_deref(), Some(file.as_str()));
    assert_eq!(saved_files(&d).len(), 2);

    // Undo and redo bring the element back with its file still there.
    assert!(d.undo() && d.undo());
    assert_eq!(ids(&d), ["mine"]);
    assert!(d.redo());
    assert_eq!(d.element(&pasted).unwrap().file_id.as_deref(), Some(file.as_str()));
    assert!(d.snapshot().files.contains_key(&file));
}

#[test]
fn a_pasted_image_with_the_same_id_and_data_shares_the_entry() {
    let clip = clip_with_files(&[image_json("i", "png1")], &png_file("png1", "AAAA"));
    let mut d = doc_with_files(&[image_json("mine", "png1")], &format!("{{{}}}", png_file("png1", "AAAA")));
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    assert_eq!(d.element(&ids(&d)[1]).unwrap().file_id.as_deref(), Some("png1"));
    assert_eq!(saved_files(&d).len(), 1);
}

fn clip_with_files(elements: &[String], files: &str) -> String {
    format!(r#"{{"type":"excalidraw/clipboard","elements":[{}],"files":{{{files}}}}}"#, elements.join(","))
}

fn api_clip(elements: &str) -> String {
    format!(r#"{{"type":"excalidraw-api/clipboard","elements":{elements}}}"#)
}

#[test]
fn api_clipboard_skeletons_get_ids_and_excalidraw_defaults() {
    let clip = api_clip(
        r##"[
        {"type":"rectangle","x":0,"y":0,"backgroundColor":"#ffc9c9","custom":"kept","label":{"text":"not ported"}},
        {"type":"ellipse","x":200,"y":0,"width":50,"height":30},
        {"type":"text","x":0,"y":200,"text":"hello"},
        {"type":"arrow","x":0,"y":300},
        {"type":"line","x":0,"y":400,"points":[[0,0],[40,20],[80,0]]},
        {"type":"freedraw","x":0,"y":500,"points":[[0,0],[5,5],[10,0]]},
        {"type":"image","x":300,"y":300,"fileId":"f"},
        {"type":"diamond","id":"keep-me","x":400,"y":0}
    ]"##,
    );
    let mut d = Document::new();
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    let all = ids(&d);
    assert_eq!(all.len(), 8, "every skeleton is pasted");
    let el = |i: usize| d.element(&all[i]).unwrap().clone();
    let raw = |i: usize| d.raw_element(&all[i]).unwrap().clone();
    assert!(all.iter().all(|id| !id.is_empty() && id != "keep-me"), "fresh ids, as for any paste");

    let (rect, rect_raw) = (el(0), raw(0));
    assert_eq!((rect.width, rect.height), (100.0, 100.0), "DEFAULT_DIMENSION");
    assert_eq!(rect.stroke_color, "#1e1e1e");
    assert_eq!(rect.background_color, "#ffc9c9", "the skeleton's own fields win");
    assert_eq!(rect_raw["roundness"], Value::Null, "newElement gives no roundness");
    assert_eq!(rect_raw["custom"], "kept");
    assert!(!rect_raw.contains_key("label"), "labels are not ported");
    assert_eq!((el(1).width, el(1).height), (50.0, 30.0));

    let text = el(2);
    let line_height = excalidraw_render::text::metrics(5).line_height;
    let (w, h) = crate::text_edit::measure_text("hello", 5, 20.0, line_height);
    assert_eq!((text.width, text.height), (w, h), "measured");
    assert_eq!((text.font_size, text.font_family, text.text.as_str()), (20.0, 5, "hello"));
    assert_eq!(raw(2)["originalText"], "hello");

    let arrow = el(3);
    assert_eq!(arrow.points, [[0.0, 0.0], [100.0, 0.0]]);
    assert_eq!((arrow.width, arrow.height), (100.0, 0.0));
    assert_eq!(arrow.end_arrowhead, Some(Some("arrow".to_string())));
    let line = el(4);
    assert_eq!((line.width, line.height), (80.0, 20.0));
    assert_eq!(line.end_arrowhead, Some(None));
    assert_eq!(el(5).points.len(), 3);
    assert_eq!(el(6).file_id.as_deref(), Some("f"));
    assert_eq!(raw(6)["strokeColor"], "transparent");
    assert_eq!(el(7).kind, "diamond");

    // Laid out relative to each other as given: the ellipse 200 right of the rectangle.
    assert!((el(1).x - rect.x - 200.0).abs() < 1e-9);
    assert!(d.undo());
    assert!(ids(&d).is_empty());
}

#[test]
fn an_api_frame_skeleton_takes_its_children_and_wraps_them() {
    let clip = api_clip(
        r#"[
        {"type":"rectangle","id":"r","x":0,"y":0,"width":50,"height":50},
        {"type":"frame","children":["r"],"name":"F"}
    ]"#,
    );
    let mut d = Document::new();
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    let all = ids(&d);
    let (rect, frame) = (d.element(&all[0]).unwrap(), d.element(&all[1]).unwrap());
    assert_eq!(rect.frame_id.as_deref(), Some(frame.id.as_str()));
    assert_eq!((frame.width, frame.height), (70.0, 70.0), "the children plus 10 on each side");
    assert!((rect.x - frame.x - 10.0).abs() < 1e-9);
    assert!(!d.raw_element(&all[1]).unwrap().contains_key("children"));
    assert_eq!(d.selection(), std::slice::from_ref(&frame.id), "the child stands behind its frame");
}

#[test]
fn legacy_bound_element_ids_become_bound_elements_before_ids_are_remapped() {
    let container = rect_json("a", 0.0, 0.0, 200.0, 100.0, r#","boundElementIds":["t","w"]"#)
        .replace(r#""boundElements":null,"#, "");
    let text = r##"{"id":"t","type":"text","x":10,"y":10,"width":40,"height":25,"text":"hi","fontSize":20,"fontFamily":1,"textAlign":"center","verticalAlign":"middle","containerId":"a"}"##;
    let arrow = r##"{"id":"w","type":"arrow","x":200,"y":50,"width":100,"height":0,"points":[[0,0],[100,0]],"startBinding":{"elementId":"a","gap":1}}"##;
    let clip = format!(r#"{{"type":"excalidraw/clipboard","elements":[{container},{text},{arrow}]}}"#);
    let mut d = Document::new();
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    let all = ids(&d);
    assert_eq!(all.len(), 3);
    let a = d.raw_element(&all[0]).unwrap();
    assert!(!a.contains_key("boundElementIds"));
    assert_eq!(
        a["boundElements"],
        serde_json::json!([{"type":"text","id":all[1]},{"type":"arrow","id":all[2]}]),
        "typed by the element each id names, then remapped"
    );
    assert_eq!(d.bound_text(&all[0]).unwrap().id, all[1]);
    let w = d.raw_element(&all[2]).unwrap();
    assert_eq!(w["startBinding"], serde_json::json!({"elementId":all[0],"gap":1,"focus":0}), "repairBinding");
}

#[test]
fn restoring_fixes_old_and_incomplete_pasted_elements() {
    let elements = [
        // Nulls where this program wants values, and no id.
        r##"{"type":"rectangle","x":null,"y":5,"width":10,"height":10,"strokeColor":null,"opacity":null}"##,
        // Legacy round corners: the legacy radius for a rectangle, proportional for a diamond.
        r##"{"id":"r","type":"rectangle","x":0,"y":0,"width":10,"height":10,"strokeSharpness":"round"}"##,
        r##"{"id":"d","type":"diamond","x":0,"y":0,"width":10,"height":10,"strokeSharpness":"round"}"##,
        // Old line type, points not starting at the origin.
        r##"{"id":"l","type":"draw","x":0,"y":0,"width":20,"height":10,"points":[[10,10],[30,20]]}"##,
        // The old `font` field.
        r##"{"id":"t","type":"text","x":0,"y":0,"width":30,"height":25,"font":"20px Virgil","text":"hi"}"##,
        // A negative size.
        r##"{"id":"n","type":"ellipse","x":100,"y":100,"width":-20,"height":10}"##,
        // Same id twice: the second gets a new one.
        r##"{"id":"r","type":"ellipse","x":0,"y":0,"width":10,"height":10}"##,
        // Left out: a selection box, empty text, an invisibly small shape and line, unknown types.
        r##"{"id":"s","type":"selection","x":0,"y":0,"width":10,"height":10}"##,
        r##"{"id":"e","type":"text","x":0,"y":0,"width":10,"height":10,"text":""}"##,
        r##"{"id":"z","type":"rectangle","x":0,"y":0,"width":0,"height":0}"##,
        r##"{"id":"p","type":"line","x":0,"y":0,"width":0,"height":0,"points":[[0,0]]}"##,
        r##"{"id":"u","type":"sticker","x":0,"y":0,"width":10,"height":10}"##,
    ];
    let clip = format!(r#"{{"type":"excalidraw/clipboard","elements":[{}]}}"#, elements.join(","));
    let mut d = Document::new();
    assert!(d.paste(&clip, Point::new(0.0, 0.0), 1000.0, false));
    let all = ids(&d);
    assert_eq!(all.len(), 7, "{all:?}");
    let el = |i: usize| d.element(&all[i]).unwrap().clone();
    let raw = |i: usize| d.raw_element(&all[i]).unwrap().clone();
    assert_eq!(el(0).stroke_color, "#1e1e1e");
    assert_eq!(el(0).opacity, 100.0);
    assert_eq!(raw(1)["roundness"], serde_json::json!({"type": 1}));
    assert_eq!(raw(2)["roundness"], serde_json::json!({"type": 2}));
    let line = el(3);
    assert_eq!(line.kind, "line");
    assert_eq!(line.points, [[0.0, 0.0], [20.0, 10.0]]);
    assert_eq!((line.width, line.height), (20.0, 10.0));
    assert!((line.x - el(1).x - 10.0).abs() < 1e-9, "moved to where its first point was");
    let text = el(4);
    assert_eq!((text.font_size, text.font_family), (20.0, 1));
    assert_eq!(text.line_height, Some(1.25), "detected from the height");
    let ellipse = el(5);
    assert_eq!((ellipse.width, ellipse.height), (20.0, 10.0));
    assert!((ellipse.x - el(1).x - 80.0).abs() < 1e-9, "x moved to the left edge");
    assert_eq!(el(6).kind, "ellipse", "the duplicate id is pasted too");
}
