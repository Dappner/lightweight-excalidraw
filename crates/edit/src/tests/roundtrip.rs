//! The document must load and save without losing anything.

use serde_json::Value;

use super::{fixture, fixtures};
use crate::{Document, Format};

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn every_fixture_round_trips_semantically() {
    for path in fixtures() {
        let original = std::fs::read_to_string(&path).unwrap();
        let doc = Document::load(&path).unwrap();
        assert_eq!(doc.format(), Format::Excalidraw);
        // Untouched: byte for byte.
        assert_eq!(String::from_utf8(doc.to_bytes().unwrap()).unwrap(), original, "{}", path.display());
        // Re-serialised from the parsed pieces: the same JSON, unknown fields included.
        let fresh = doc.serialize().unwrap();
        assert_eq!(parse(&fresh), parse(&original), "{}", path.display());
        // And a second generation is stable.
        let again = Document::load_str(&fresh).unwrap().serialize().unwrap();
        assert_eq!(again, fresh, "{}", path.display());
    }
}

#[test]
fn unknown_fields_keys_and_order_survive_an_edit() {
    let text = r##"{
  "type": "excalidraw",
  "version": 2,
  "source": "https://example.test",
  "weird": {"keep": [1, 2.5, "x"]},
  "elements": [
    {"id": "a", "type": "rectangle", "x": 10, "y": 20, "width": 100, "height": 50, "angle": 0,
     "seed": 1, "version": 3, "versionNonce": 7, "isDeleted": false, "updated": 5,
     "customData": {"mine": true}, "futureField": [null, 1e3]},
    {"id": "b", "type": "ellipse", "x": 0, "y": 0, "width": 10, "height": 10, "angle": 0,
     "seed": 2, "version": 1, "versionNonce": 1, "isDeleted": true, "updated": 1, "extra": "deleted stays"}
  ],
  "appState": {"viewBackgroundColor": "#fafafa", "gridSize": null, "unknownKey": 42},
  "files": {"f1": {"mimeType": "image/png", "id": "f1", "dataURL": "data:image/png;base64,AAAA", "created": 1}}
}"##;
    let mut doc = Document::load_str(text).unwrap();
    assert!(doc.update("a", |e| {
        e.x = 11.5;
        e.width = 120.0;
    }));
    let out = parse(&doc.serialize().unwrap());
    let before = parse(text);
    // Everything outside the edited element is identical.
    for key in ["type", "version", "source", "weird", "appState", "files"] {
        assert_eq!(out[key], before[key], "{key}");
    }
    assert_eq!(out["elements"][1], before["elements"][1]);
    let (a_out, a_before) = (&out["elements"][0], &before["elements"][0]);
    assert_eq!(a_out["x"], 11.5);
    assert_eq!(a_out["width"], 120, "integral numbers stay integers");
    assert_eq!(a_out["customData"], a_before["customData"]);
    assert_eq!(a_out["futureField"], a_before["futureField"]);
    assert_eq!(a_out["version"], 4);
    assert_ne!(a_out["versionNonce"], a_before["versionNonce"]);
    assert!(a_out["updated"].as_f64().unwrap() > 1.0e12, "updated is a ms timestamp");
    // Untouched fields keep their values and the key order of the file.
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(a_out), keys(a_before));
    assert!(doc.is_dirty());
}

#[test]
fn changing_nothing_does_not_bump_the_version() {
    let mut doc = Document::load(&fixture("shapes")).unwrap();
    let id = doc.elements()[0].id.clone();
    let version = doc.elements()[0].version;
    assert!(!doc.update(&id, |_| {}));
    assert_eq!(doc.elements()[0].version, version);
    assert!(!doc.is_dirty());
}

#[test]
fn saving_is_atomic_and_returns_the_bytes() {
    let dir = std::env::temp_dir().join(format!("exedit-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("drawing.excalidraw");
    std::fs::copy(fixture("shapes"), &path).unwrap();
    let mut doc = Document::load(&path).unwrap();
    let id = doc.elements()[0].id.clone();
    doc.update(&id, |e| e.x += 1.0);
    let bytes = doc.save(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(!doc.is_dirty());
    // No temporary files are left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
    assert_eq!(leftovers.len(), 1, "{leftovers:?}");
    // And it loads again.
    let again = Document::load(&path).unwrap();
    assert_eq!(again.elements()[0].x, doc.elements()[0].x);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_malformed_file_entry_hides_only_itself_and_is_saved_as_it_was() {
    let text = r#"{"type":"excalidraw","elements":[],"files":{
        "png1":{"mimeType":"image/png","id":"png1","dataURL":"data:image/png;base64,AAAA"},
        "bad":{"mimeType":5,"dataURL":["not","a","url"]}}}"#;
    let doc = Document::load_str(text).unwrap();
    assert!(doc.scene().files.contains_key("png1") && !doc.scene().files.contains_key("bad"));
    let scene = excalidraw_render::load_str(text).unwrap();
    assert!(scene.files.contains_key("png1") && scene.files.len() == 1);
    assert_eq!(parse(&doc.serialize().unwrap())["files"], parse(text)["files"]);
}

#[test]
fn a_files_data_is_held_once_and_the_files_text_only_if_saving_would_not_reproduce_it() {
    let text = r#"{
  "type": "excalidraw",
  "elements": [],
  "files": {
    "f1": {
      "mimeType": "image/png",
      "id": "f1",
      "dataURL": "data:image/png;base64,AAAA"
    }
  }
}
"#;
    let url = "data:image/png;base64,AAAA";
    let doc = Document::load_str(text).unwrap();
    // The scene's copy is the only one; the raw JSON gets it back when it is asked for or saved.
    assert_eq!(doc.scene().files["f1"].data_url.as_deref(), Some(url));
    assert!(doc.root["files"]["f1"]["dataURL"].is_null());
    assert_eq!(doc.file_json("f1").unwrap()["dataURL"], url);
    assert!(doc.file_has_data_of("f1", &serde_json::json!({ "dataURL": url })));
    assert!(!doc.file_has_data_of("f1", &serde_json::json!({ "dataURL": "data:image/png;base64,BBBB" })));
    // Serialising writes the file as it was read, so its text is not kept for that.
    assert!(!doc.keeps_original());
    assert_eq!(doc.to_bytes().unwrap(), text.as_bytes());

    // Spacing no serialiser writes: the text is kept and an untouched save is still byte for byte.
    for odd in [text.replace("\"elements\": []", "\"elements\":   []"), text.replace("}\n}\n", "}\n}\n\n")] {
        let doc = Document::load_str(&odd).unwrap();
        assert!(doc.keeps_original());
        assert_eq!(doc.to_bytes().unwrap(), odd.as_bytes());
        assert_eq!(parse(&doc.serialize().unwrap()), parse(text));
    }
}

#[test]
fn concurrent_saves_to_one_path_do_not_share_a_temporary_file() {
    let dir = std::env::temp_dir().join(format!("exedit-concurrent-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("drawing.excalidraw");
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut doc = Document::new();
                (0..20).map(|_| doc.save(&path).unwrap()).last().unwrap()
            })
        })
        .collect();
    let written: Vec<Vec<u8>> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(std::fs::read(&path).unwrap(), written[0]);
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
    assert_eq!(leftovers.len(), 1, "{leftovers:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

const MD_HEAD: &str = "---\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n---\n==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠==\n\n\n# Excalidraw Data\n\n## Text Elements\n";
const MD_TAIL: &str = "%%\n## Drawing\n";

pub(super) fn markdown(json: &str, compressed: bool, texts: &str) -> String {
    let body = if compressed {
        let b64 = lz_str::compress_to_base64(json);
        let chunks: Vec<&str> = b64.as_bytes().chunks(256).map(|c| std::str::from_utf8(c).unwrap()).collect();
        format!("```compressed-json\n{}\n```", chunks.join("\n\n"))
    } else {
        format!("```json\n{json}\n```")
    };
    format!("{MD_HEAD}{texts}\n{MD_TAIL}{body}\n%%\n")
}

#[test]
fn obsidian_markdown_round_trips_in_both_encodings() {
    let json = std::fs::read_to_string(fixture("text")).unwrap();
    let compact = serde_json::to_string(&parse(&json)).unwrap();
    for compressed in [true, false] {
        let text = markdown(&compact, compressed, "Hello ^abc12345\n\n");
        let mut doc = Document::load_str(&text).unwrap();
        assert_eq!(doc.format(), if compressed { Format::ObsidianCompressed } else { Format::ObsidianPlain });
        assert_eq!(doc.elements().len(), parse(&json)["elements"].as_array().unwrap().len());
        // Untouched: byte for byte.
        assert_eq!(String::from_utf8(doc.to_bytes().unwrap()).unwrap(), text);
        // Re-encoded: everything outside the block is the same text, and the block decodes to the same drawing.
        let id = doc.elements()[0].id.clone();
        doc.update(&id, |e| e.x += 3.0);
        let saved = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(saved.starts_with(MD_HEAD.split("## Text Elements").next().unwrap()));
        assert!(saved.contains(if compressed { "```compressed-json\n" } else { "```json\n" }));
        assert!(saved.ends_with("\n```\n%%\n"));
        let reloaded = Document::load_str(&saved).unwrap();
        assert_eq!(reloaded.format(), doc.format());
        assert_eq!(reloaded.elements()[0].x, doc.elements()[0].x);
        let mut expected = parse(&compact);
        expected["elements"][0]["x"] = crate::document::number(doc.elements()[0].x);
        let expected_el = &expected["elements"][0];
        let got = Value::Object(reloaded.raw_element(&id).unwrap().clone());
        for (k, v) in expected_el.as_object().unwrap() {
            if !["version", "versionNonce", "updated"].contains(&k.as_str()) {
                assert_eq!(&got[k], v, "{k}");
            }
        }
    }
}

#[test]
fn obsidian_text_elements_section_follows_the_text() {
    let json = r##"{"type":"excalidraw","version":2,"elements":[{"id":"t1xxxxxx","type":"text","x":0,"y":0,"width":50,"height":25,"text":"Hello","originalText":"Hello","fontSize":20,"fontFamily":5,"seed":1,"version":1,"versionNonce":1,"isDeleted":false}],"appState":{},"files":{}}"##;
    let text = markdown(json, true, "Hello ^t1xxxxxx\n\n");
    let mut doc = Document::load_str(&text).unwrap();
    doc.update("t1xxxxxx", |e| {
        e.text = "Hi\nthere".into();
        e.original_text = Some("Hi\nthere".into());
    });
    let saved = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
    assert!(
        saved.contains("## Text Elements\nHi\nthere ^t1xxxxxx\n\n\n%%\n## Drawing")
            || saved.contains("## Text Elements\nHi\nthere ^t1xxxxxx\n\n%%"),
        "{saved}"
    );
    // Deleting the element removes its entry.
    doc.update("t1xxxxxx", |e| e.is_deleted = true);
    let saved = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
    assert!(!saved.contains("^t1xxxxxx"), "{saved}");
}

#[test]
fn malformed_drawings_are_errors_and_repeated_ids_are_renamed_in_memory() {
    // Not a drawing, and an element serde could read from an array: errors, not a panic.
    assert!(Document::load_str(r#"{"type":"excalidraw"}"#).is_err());
    assert!(Document::load_str(r#"{"elements":[["a","rectangle"]]}"#).is_err());
    // A repeated id gets a fresh one, like `restoreElements`; the untouched file is unchanged.
    let text = r#"{"elements":[{"id":"a","type":"rectangle"},{"id":"a","type":"ellipse"}]}"#;
    let mut doc = Document::load_str(text).unwrap();
    let ids = doc.element_ids();
    assert!(ids[0] == "a" && ids[1] != "a" && !doc.is_dirty());
    assert_eq!(doc.raw_element(&ids[1]).unwrap()["id"], ids[1].as_str());
    assert_eq!(doc.to_bytes().unwrap(), text.as_bytes());
    assert!(doc.permute_ids(&[ids[1].clone(), ids[0].clone()]));
    assert!(!doc.permute_ids(&[ids[0].clone(), ids[0].clone()]), "not a permutation");
}
