//! Edit every fixture with the public API (move, resize, rotate, duplicate, delete, new shapes,
//! arrows, bound text) and save it to `out/edit-check/`, for `scripts/edit-check.sh` to open with
//! the real Excalidraw. Also writes Obsidian markdown versions of one fixture in both encodings.
//!
//! `cargo run --release --example save_samples [out_dir]`

use std::path::{Path, PathBuf};

use excalidraw_edit::{Document, HandleKind, Modifiers, Point, ShapeTool, TextTarget};

const NO: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };

fn fixtures(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "excalidraw"))
        .collect();
    out.sort();
    out
}

/// A batch of every kind of edit, on whatever the drawing contains.
fn edit(doc: &mut Document) {
    let live: Vec<String> =
        doc.elements().iter().filter(|e| !e.is_deleted && e.container_id.is_none()).map(|e| e.id.clone()).collect();
    if let Some(first) = live.first() {
        // move
        doc.set_selection(std::slice::from_ref(first));
        doc.nudge(7.0, 3.0);
        // resize + rotate the second one
        if let Some(second) = live.get(1) {
            doc.set_selection(std::slice::from_ref(second));
            let b = doc.common_bounds(std::slice::from_ref(second)).unwrap();
            let corner = Point::new(b.x + b.width, b.y + b.height);
            if let Some(g) = doc.begin_resize(HandleKind::SE, corner) {
                doc.resize(&g, Point::new(corner.x + 15.0, corner.y + 9.0), NO);
                doc.finish_resize(g, 1.0);
            }
            if let Some(g) = doc.begin_rotate(corner) {
                doc.rotate(&g, Point::new(corner.x + 40.0, corner.y), Modifiers { shift: true, ..NO });
                doc.finish_rotate(g, 1.0);
            }
        }
        // duplicate and delete
        if let Some(third) = live.get(2) {
            doc.set_selection(std::slice::from_ref(third));
            doc.duplicate_selection();
        }
        if let Some(fourth) = live.get(3) {
            doc.set_selection(std::slice::from_ref(fourth));
            doc.delete_selection();
        }
    }
    // new shapes
    let mut x = -200.0;
    for tool in [ShapeTool::Rectangle, ShapeTool::Diamond, ShapeTool::Ellipse] {
        let g = doc.begin_create(tool, Point::new(x, -300.0), 1.0, NO);
        doc.update_create(&g, Point::new(x + 90.0, -240.0), None, 1.0, NO);
        let id = doc.finish_create(g, 1.0, NO);
        if tool == ShapeTool::Rectangle
            && let Some(id) = id
            && let Some(edit) = doc.begin_text_edit(TextTarget::InContainer(id))
        {
            doc.finish_text_edit(edit, "A bound label that is long enough to wrap onto lines");
        }
        x += 120.0;
    }
    // an arrow between the first two new shapes
    let g = doc.begin_create(ShapeTool::Arrow, Point::new(-110.0, -270.0), 1.0, NO);
    doc.update_create(&g, Point::new(-80.0, -270.0), None, 1.0, NO);
    doc.finish_create(g, 1.0, NO);
    let g = doc.begin_create(ShapeTool::Line, Point::new(-200.0, -200.0), 1.0, NO);
    doc.update_create(&g, Point::new(-100.0, -150.0), None, 1.0, NO);
    doc.finish_create(g, 1.0, NO);
    let g = doc.begin_create(ShapeTool::Freedraw, Point::new(0.0, -200.0), 1.0, NO);
    for i in 1..30 {
        doc.update_create(&g, Point::new(f64::from(i) * 4.0, -200.0 + f64::from(i % 5) * 3.0), Some(0.6), 1.0, NO);
    }
    doc.finish_create(g, 1.0, NO);
    if let Some(t) = doc.begin_text_edit(TextTarget::New { at: Point::new(150.0, -300.0) }) {
        doc.finish_text_edit(t, "Standalone\ntext");
    }
    // A few style edits, so Excalidraw's restore sees colours, dashes, fonts and z-order we wrote.
    let live: Vec<String> =
        doc.elements().iter().filter(|e| !e.is_deleted && e.container_id.is_none()).map(|e| e.id.clone()).collect();
    if let Some(id) = live.iter().find(|id| doc.element(id).is_some_and(|e| e.kind == "rectangle")) {
        doc.set_selection(std::slice::from_ref(id));
        doc.apply_style(std::slice::from_ref(id), excalidraw_edit::StyleChange::StrokeColor("#e03131".into()));
        doc.apply_style(std::slice::from_ref(id), excalidraw_edit::StyleChange::BackgroundColor("#ffc9c9".into()));
        doc.apply_style(std::slice::from_ref(id), excalidraw_edit::StyleChange::FillStyle("hachure".into()));
        doc.apply_style(std::slice::from_ref(id), excalidraw_edit::StyleChange::StrokeStyle("dashed".into()));
        doc.apply_style(std::slice::from_ref(id), excalidraw_edit::StyleChange::FontSize(28.0));
        doc.change_z_order(excalidraw_edit::ZOrder::BringToFront);
    }
    if let Some(id) = live.iter().find(|id| doc.element(id).is_some_and(|e| e.kind == "arrow")) {
        doc.set_selection(std::slice::from_ref(id));
        doc.apply_style(std::slice::from_ref(id), excalidraw_edit::StyleChange::EndArrowhead(Some("triangle".into())));
        doc.apply_style(
            std::slice::from_ref(id),
            excalidraw_edit::StyleChange::ArrowType(excalidraw_edit::ArrowType::Sharp),
        );
    }
    doc.set_view_background("#fffce8");
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "out/edit-check".into()));
    std::fs::create_dir_all(&out).unwrap();
    for path in fixtures(Path::new("tests/fixtures")).into_iter().chain(fixtures(Path::new("tests/fixtures/synthetic")))
    {
        let mut doc = Document::load(&path).expect("load");
        let before = doc.elements().len();
        edit(&mut doc);
        let name = path.file_name().unwrap();
        doc.save(&out.join(name)).expect("save");
        println!("{}: {before} -> {} elements, saved", path.display(), doc.elements().len());
    }
    // A drawing made from nothing: every element is ours, so Excalidraw must accept its indices too.
    let mut doc = Document::new();
    edit(&mut doc);
    doc.save(&out.join("from-scratch.excalidraw")).expect("save");
    println!("from-scratch.excalidraw: {} elements, saved", doc.elements().len());
    // Obsidian markdown in both encodings.
    let json = std::fs::read_to_string("tests/fixtures/synthetic/text.excalidraw").unwrap();
    for (compressed, name) in [(true, "obsidian-compressed.excalidraw.md"), (false, "obsidian-plain.excalidraw.md")] {
        let body = if compressed {
            format!("```compressed-json\n{}\n```", lz_str::compress_to_base64(&json))
        } else {
            format!("```json\n{json}\n```")
        };
        let md = format!(
            "---\nexcalidraw-plugin: parsed\n---\n\n# Excalidraw Data\n\n## Text Elements\n\n%%\n## Drawing\n{body}\n%%\n"
        );
        let mut doc = Document::load_str(&md).expect("md");
        edit(&mut doc);
        let saved = doc.save(&out.join(name)).expect("save md");
        // The drawing inside the saved markdown, as plain JSON, for Excalidraw's restore.
        let text = String::from_utf8(saved).unwrap();
        let body = text.split("```").nth(1).unwrap().split_once('\n').unwrap().1;
        let drawing = if compressed {
            let b64: String = body.chars().filter(|c| !c.is_whitespace()).collect();
            String::from_utf16(&lz_str::decompress_from_base64(&b64).expect("decompress")).unwrap()
        } else {
            body.to_string()
        };
        std::fs::write(out.join(format!("{name}.json")), drawing).unwrap();
        let reloaded = Document::load(&out.join(name)).expect("reload md");
        assert_eq!(reloaded.elements().len(), doc.elements().len());
        println!("{name}: saved, drawing extracted to {name}.json");
    }
}
