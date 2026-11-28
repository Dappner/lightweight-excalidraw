//! Inserting images: the element and file JSON, sizing, scaling down, reuse, undo, and saving in
//! both formats.

use base64::Engine;
use excalidraw_render::tiny_skia::Pixmap;
use serde_json::Value;

use super::{
    editing::{doc, rect_json},
    fixture,
    roundtrip::markdown,
};
use crate::{Document, Format, ImageError, ImagePlacement, ImageSource, Point};

/// The PNG (160x100) and JPEG (120x120) embedded in the `images` fixture.
fn fixture_file(id: &str) -> Vec<u8> {
    let scene = excalidraw_render::load(&fixture("images")).unwrap();
    let url = scene.files[id].data_url.clone().unwrap();
    base64::engine::general_purpose::STANDARD.decode(url.split_once(',').unwrap().1).unwrap()
}

fn place(x: f64, y: f64) -> ImagePlacement {
    ImagePlacement { at: Point::new(x, y), canvas_height: 1000.0, zoom: 1.0, into_frame: true }
}

fn sha1(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

fn files(d: &Document) -> serde_json::Map<String, Value> {
    let v: Value = serde_json::from_str(&d.serialize().unwrap()).unwrap();
    v["files"].as_object().unwrap().clone()
}

/// Pixels that do not compress, so their PNG is about as big as they are.
fn noise(width: u32, height: u32) -> Vec<u8> {
    let mut state = 0x2545_f491_u32;
    (0..width * height * 4)
        .map(|i| {
            if i % 4 == 3 {
                return 255;
            }
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

#[test]
fn a_png_becomes_an_image_element_like_excalidraws() {
    let png = fixture_file("png1");
    let mut d = Document::new();
    let id = d.insert_image(ImageSource::File(&png), place(500.0, 300.0)).unwrap();
    assert_eq!(d.selection(), std::slice::from_ref(&id), "the new image is selected");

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
            "status",
            "fileId",
            "scale",
            "crop"
        ],
        "newImageElement's key order"
    );
    assert_eq!(raw["type"], "image");
    assert_eq!(raw["strokeColor"], "transparent");
    assert_eq!(raw["roundness"], Value::Null);
    assert_eq!(raw["status"], "saved");
    assert_eq!(raw["scale"], serde_json::json!([1, 1]));
    assert_eq!(raw["crop"], Value::Null);
    assert_eq!(raw["fileId"], sha1(&png), "generateIdFromFile: the SHA-1 of the file");
    // Natural size, centred on the point.
    assert_eq!(
        (&raw["x"], &raw["y"], &raw["width"], &raw["height"]),
        (&420.into(), &250.into(), &160.into(), &100.into())
    );

    let files = files(&d);
    let file = files[&sha1(&png)].as_object().unwrap();
    let keys: Vec<&str> = file.keys().map(String::as_str).collect();
    assert_eq!(keys, ["mimeType", "id", "dataURL", "created", "lastRetrieved"]);
    assert_eq!(file["mimeType"], "image/png");
    assert_eq!(file["id"], sha1(&png));
    let expected = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&png));
    assert_eq!(file["dataURL"], expected, "a small image is embedded as it is");
    assert_eq!(file["created"], file["lastRetrieved"]);
    // The typed scene has the file too, so the renderer draws the picture right away.
    assert!(d.scene().files.contains_key(&sha1(&png)));
}

#[test]
fn creation_style_applies_except_stroke_colour_and_roundness() {
    let mut d = Document::new();
    let mut style = d.creation_style().clone();
    style.stroke_color = "#e03131".into();
    style.background_color = "#ffc9c9".into();
    style.opacity = 60.0;
    style.edges_round = true;
    d.set_creation_style(style);
    let id = d.insert_image(ImageSource::File(&fixture_file("jpg1")), place(0.0, 0.0)).unwrap();
    let raw = d.raw_element(&id).unwrap();
    assert_eq!(raw["strokeColor"], "transparent");
    assert_eq!(raw["backgroundColor"], "#ffc9c9");
    assert_eq!(raw["opacity"], 60);
    assert_eq!(raw["roundness"], Value::Null);
    assert_eq!(files(&d)[raw["fileId"].as_str().unwrap()]["mimeType"], "image/jpeg");
}

#[test]
fn an_image_is_at_most_half_the_canvas_high_on_screen() {
    let png = fixture_file("png1");
    let mut d = Document::new();
    // minHeight = max(300 - 120, 160) = 180; maxHeight = min(180, floor(150) / 2) = 75.
    let small = ImagePlacement { at: Point::new(0.0, 0.0), canvas_height: 300.0, zoom: 2.0, into_frame: true };
    let id = d.insert_image(ImageSource::File(&png), small).unwrap();
    let el = d.element(&id).unwrap();
    assert_eq!((el.width, el.height), (120.0, 75.0));
    assert_eq!((el.x, el.y), (-60.0, -37.5));
    // Zoomed out, the cap is in screen points: 100 high fits under floor(500) / 0.25.
    let wide = ImagePlacement { zoom: 0.25, ..place(0.0, 0.0) };
    let id = d.insert_image(ImageSource::File(&png), wide).unwrap();
    assert_eq!(d.element(&id).unwrap().height, 100.0);
}

#[test]
fn large_images_are_scaled_down_in_their_own_format() {
    let mut d = Document::new();
    let png = Pixmap::new(3000, 300).unwrap().encode_png().unwrap();
    let id = d.insert_image(ImageSource::File(&png), place(0.0, 0.0)).unwrap();
    let file_id = d.element(&id).unwrap().file_id.clone().unwrap();
    assert_eq!(file_id, sha1(&png), "the id is that of the file as given");
    let url = files(&d)[&file_id]["dataURL"].as_str().unwrap().to_string();
    assert!(url.starts_with("data:image/png;base64,"));
    let (pixmap, _) = excalidraw_render::decode_data_url(&url).unwrap();
    assert_eq!((pixmap.width(), pixmap.height()), (1440, 144));
    assert_eq!(d.element(&id).unwrap().width, 1440.0);

    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 80)
        .encode(&[200; 2000 * 100 * 3], 2000, 100, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    let id = d.insert_image(ImageSource::File(&jpeg), place(0.0, 0.0)).unwrap();
    let file_id = d.element(&id).unwrap().file_id.clone().unwrap();
    let file = &files(&d)[&file_id];
    assert_eq!(file["mimeType"], "image/jpeg");
    let (pixmap, encoded) = excalidraw_render::decode_data_url(file["dataURL"].as_str().unwrap()).unwrap();
    assert_eq!((pixmap.width(), pixmap.height(), encoded.mime), (1440, 72, "image/jpeg"));
}

#[test]
fn clipboard_pixels_are_embedded_as_png() {
    let mut d = Document::new();
    let pixels: Vec<u8> = (0..40 * 20).flat_map(|i| [(i % 256) as u8, 10, 200, 255]).collect();
    let source = ImageSource::Rgba { width: 40, height: 20, pixels: &pixels };
    let id = d.insert_image(source, place(10.0, 10.0)).unwrap();
    let el = d.element(&id).unwrap();
    assert_eq!((el.width, el.height), (40.0, 20.0));
    let file_id = el.file_id.clone().unwrap();
    let url = files(&d)[&file_id]["dataURL"].as_str().unwrap().to_string();
    let (pixmap, encoded) = excalidraw_render::decode_data_url(&url).unwrap();
    assert_eq!(encoded.mime, "image/png");
    assert_eq!(&pixmap.data()[..8], &pixels[..8], "the pixels survive");
    assert_eq!(file_id, sha1(&encoded.bytes), "the id is that of the PNG embedded");

    // A screenshot of a HiDPI screen is scaled down to 1440 wide.
    let big = vec![255u8; 2880 * 10 * 4];
    let id = d.insert_image(ImageSource::Rgba { width: 2880, height: 10, pixels: &big }, place(0.0, 0.0)).unwrap();
    assert_eq!(d.element(&id).unwrap().width, 1440.0);
}

#[test]
fn the_same_file_twice_shares_one_entry() {
    let png = fixture_file("png1");
    let mut d = Document::new();
    let a = d.insert_image(ImageSource::File(&png), place(0.0, 0.0)).unwrap();
    let created = files(&d)[&sha1(&png)]["created"].clone();
    let b = d.insert_image(ImageSource::File(&png), place(400.0, 0.0)).unwrap();
    assert_ne!(a, b);
    assert_eq!(d.element(&a).unwrap().file_id, d.element(&b).unwrap().file_id);
    assert_eq!(files(&d).len(), 1);
    assert_eq!(files(&d)[&sha1(&png)]["created"], created, "the entry is left as it was");
    assert_eq!(d.element(&b).unwrap().width, 160.0, "sized from the stored file");
}

#[test]
fn inserting_is_one_undo_entry() {
    let mut d = doc(&[rect_json("r", 0.0, 0.0, 10.0, 10.0, "")]);
    let id = d.insert_image(ImageSource::File(&fixture_file("png1")), place(0.0, 0.0)).unwrap();
    assert!(d.undo());
    assert!(d.element(&id).is_none_or(|e| e.is_deleted), "undo takes the image away");
    assert!(!d.elements().iter().find(|e| e.id == "r").unwrap().is_deleted);
    assert!(d.redo());
    assert!(!d.element(&id).unwrap().is_deleted);
    assert!(d.undo());
    assert!(!d.undo(), "nothing else to undo");
}

#[test]
fn refused_images_change_nothing() {
    let mut d = Document::new();
    let gif = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;";
    assert_eq!(d.insert_image(ImageSource::File(gif), place(0.0, 0.0)), Err(ImageError::Unsupported));
    let broken = [&fixture_file("png1")[..40], &[0u8; 40]].concat();
    assert_eq!(d.insert_image(ImageSource::File(&broken), place(0.0, 0.0)), Err(ImageError::Broken));
    let short = ImageSource::Rgba { width: 4, height: 4, pixels: &[0; 10] };
    assert_eq!(d.insert_image(short, place(0.0, 0.0)), Err(ImageError::Broken));
    // Noise does not compress: 1440x800 is about 4.6 MB as PNG.
    let pixels = noise(1440, 800);
    let big = ImageSource::Rgba { width: 1440, height: 800, pixels: &pixels };
    assert_eq!(d.insert_image(big, place(0.0, 0.0)), Err(ImageError::TooBig));
    assert_eq!(ImageError::TooBig.to_string(), "File is too big. Maximum allowed size is 4MB.");
    assert!(d.elements().is_empty());
    assert!(files(&d).is_empty());
    assert!(!d.can_undo());
    assert!(!d.is_dirty());
}

#[test]
fn pasted_and_dropped_images_join_the_frame_under_them_but_the_toolbar_ones_do_not() {
    let frame =
        rect_json("f", 0.0, 0.0, 500.0, 500.0, r#","name":null"#).replace(r#""type":"rectangle""#, r#""type":"frame""#);
    let mut d = doc(&[frame]);
    let png = fixture_file("png1");
    let inside = d.insert_image(ImageSource::File(&png), place(250.0, 250.0)).unwrap();
    assert_eq!(d.element(&inside).unwrap().frame_id.as_deref(), Some("f"));
    let outside = d.insert_image(ImageSource::File(&png), place(900.0, 250.0)).unwrap();
    assert_eq!(d.element(&outside).unwrap().frame_id, None);
    let button = ImagePlacement { into_frame: false, ..place(250.0, 250.0) };
    let id = d.insert_image(ImageSource::File(&png), button).unwrap();
    assert_eq!(d.element(&id).unwrap().frame_id, None);
}

#[test]
fn an_inserted_image_survives_save_and_reload_as_excalidraw_json() {
    let png = fixture_file("png1");
    let mut d = Document::new();
    let id = d.insert_image(ImageSource::File(&png), place(0.0, 0.0)).unwrap();
    let path = std::env::temp_dir().join(format!("lwx-image-{}.excalidraw", std::process::id()));
    d.save(&path).unwrap();
    let reloaded = Document::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let el = reloaded.element(&id).unwrap();
    assert_eq!((el.kind.as_str(), el.scale), ("image", Some([1.0, 1.0])));
    assert_eq!(reloaded.raw_element(&id).unwrap()["status"], "saved");
    let file = &reloaded.scene().files[el.file_id.as_deref().unwrap()];
    assert_eq!(file.mime_type.as_deref(), Some("image/png"));
    let (pixmap, _) = excalidraw_render::decode_data_url(file.data_url.as_deref().unwrap()).unwrap();
    assert_eq!((pixmap.width(), pixmap.height()), (160, 100));
    assert_eq!(reloaded.raw_element(&id), d.raw_element(&id), "saved as built");
}

#[test]
fn an_inserted_image_survives_save_and_reload_in_obsidian_markdown() {
    let json = r##"{"type":"excalidraw","version":2,"source":"https://github.com/zsviczian/obsidian-excalidraw-plugin","elements":[],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##;
    let png = fixture_file("png1");
    for compressed in [true, false] {
        let text = markdown(json, compressed, "");
        let mut d = Document::load_str(&text).unwrap();
        let id = d.insert_image(ImageSource::File(&png), place(0.0, 0.0)).unwrap();
        assert_eq!(id.len(), 8, "Obsidian's short ids");
        let saved = d.serialize().unwrap();
        // The plugin reads the data URL from the drawing's `files` and moves it into the vault the
        // next time it saves; nothing else in the Markdown changes.
        assert!(!saved.contains("## Embedded Files"));
        let reloaded = Document::load_str(&saved).unwrap();
        assert_eq!(reloaded.format(), if compressed { Format::ObsidianCompressed } else { Format::ObsidianPlain });
        let el = reloaded.element(&id).unwrap();
        let file = &reloaded.scene().files[el.file_id.as_deref().unwrap()];
        let (pixmap, _) = excalidraw_render::decode_data_url(file.data_url.as_deref().unwrap()).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (160, 100));
        assert_eq!(reloaded.raw_element(&id), d.raw_element(&id));
    }
}

#[test]
fn a_broken_entry_under_the_file_s_id_is_replaced_by_the_inserted_file() {
    let png = fixture_file("png1");
    let id = sha1(&png);
    for broken in [r#""dataURL":"data:image/png;base64,AAAA""#, r#""note":"no data""#] {
        let mut d = Document::load_str(&format!(
            r#"{{"type":"excalidraw","version":2,"elements":[],"appState":{{}},"files":{{"{id}":{{"mimeType":"image/png","id":"{id}",{broken}}}}}}}"#
        ))
        .unwrap();
        let el = d.insert_image(ImageSource::File(&png), place(0.0, 0.0)).unwrap();
        assert_eq!(d.element(&el).unwrap().file_id.as_deref(), Some(id.as_str()));
        assert_eq!((d.element(&el).unwrap().width, d.element(&el).unwrap().height), (160.0, 100.0));
        let url = files(&d)[&id]["dataURL"].as_str().unwrap().to_string();
        assert!(excalidraw_render::decode_data_url(&url).is_some(), "the stored file now decodes");
        assert_eq!(d.snapshot().files[&id].data_url.as_deref(), Some(url.as_str()), "and the renderer has it");
        // The file is not part of the history: undo takes the element away and leaves the good file.
        assert!(d.undo());
        assert!(d.redo());
        assert!(!d.element(&el).unwrap().is_deleted);
        assert_eq!(files(&d)[&id]["dataURL"], url.as_str());
    }
}
