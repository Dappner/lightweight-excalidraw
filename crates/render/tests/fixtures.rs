//! Renders every fixture and checks the output size against Excalidraw's reference export
//! (`tests/reference/*.png`, scale 2). Size mismatches mean wrong bounds or padding.

use std::path::{Path, PathBuf};

use excalidraw_render::{ExportOptions, load, render_to_pixmap, render_to_svg};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            fixtures(&path, out);
        } else if path.extension().is_some_and(|e| e == "excalidraw") {
            out.push(path);
        }
    }
}

/// Width and height from a PNG's IHDR chunk.
fn png_size(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[1..4], b"PNG", "{}", path.display());
    let be = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    (be(16), be(20))
}

#[test]
fn output_size_matches_excalidraw_reference() {
    let root = repo_root();
    let fixture_dir = root.join("tests/fixtures");
    let mut all = Vec::new();
    fixtures(&fixture_dir, &mut all);
    assert!(all.len() >= 6, "fixtures missing");
    let mut checked = 0;
    for path in all {
        let rel = path.strip_prefix(&fixture_dir).unwrap().with_extension("png");
        let reference = root.join("tests/reference").join(&rel);
        if !reference.exists() {
            continue;
        }
        let scene = load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let pixmap = render_to_pixmap(&scene, &ExportOptions { scale: 2.0, ..ExportOptions::default() })
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!((pixmap.width(), pixmap.height()), png_size(&reference), "{}", path.display());
        checked += 1;
    }
    assert!(checked >= 6, "only {checked} fixtures had references");
}

#[test]
fn fixtures_render_something_and_export_svg() {
    let root = repo_root();
    for name in ["synthetic/diagram", "synthetic/lines-arrows", "synthetic/text", "synthetic/freedraw"] {
        let scene = load(&root.join(format!("tests/fixtures/{name}.excalidraw"))).unwrap();
        let pixmap = render_to_pixmap(&scene, &ExportOptions::default()).unwrap();
        let dark = pixmap.pixels().iter().filter(|p| p.red() < 128 && p.green() < 128 && p.blue() < 128).count();
        assert!(dark > 500, "{name}: expected visible ink, got {dark} dark pixels");

        let svg = render_to_svg(&scene, &ExportOptions::default());
        assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"), "{name}");
        assert!(svg.contains("<path"), "{name}");
    }
}

#[test]
fn same_seed_gives_identical_pixels() {
    let root = repo_root();
    let scene = load(&root.join("tests/fixtures/synthetic/shapes.excalidraw")).unwrap();
    let a = render_to_pixmap(&scene, &ExportOptions::default()).unwrap();
    let b = render_to_pixmap(
        &load(&root.join("tests/fixtures/synthetic/shapes.excalidraw")).unwrap(),
        &ExportOptions::default(),
    )
    .unwrap();
    assert_eq!(a.data(), b.data());
}

#[test]
fn degenerate_elements_do_not_panic() {
    let base = r##"{"id":"ID","type":"TYPE","x":10,"y":10,"width":W,"height":H,"angle":0,"strokeColor":"#000","backgroundColor":"#f00",
        "fillStyle":"FILL","strokeWidth":SW,"strokeStyle":"solid","roughness":R,"opacity":100,"seed":7,"roundness":{"type":3},
        "points":PTS,"text":"TEXT","fontSize":FS,"fontFamily":FF,"textAlign":"center","containerId":null}"##;
    let make = |id: &str,
                kind: &str,
                w: &str,
                h: &str,
                fill: &str,
                sw: &str,
                r: &str,
                pts: &str,
                text: &str,
                fs: &str,
                ff: &str| {
        base.replace("ID", id)
            .replace("TYPE", kind)
            .replace("\"width\":W", &format!("\"width\":{w}"))
            .replace("\"height\":H", &format!("\"height\":{h}"))
            .replace("FILL", fill)
            .replace("SW", sw)
            .replace("\"roughness\":R", &format!("\"roughness\":{r}"))
            .replace("PTS", pts)
            .replace("TEXT", text)
            .replace("FS", fs)
            .replace("FF", ff)
    };
    let elements = [
        make("a", "rectangle", "0", "100", "solid", "2", "1", "[]", "", "20", "5"),
        make("b", "rectangle", "0.001", "0.001", "hachure", "0", "100", "[]", "", "20", "5"),
        make("c", "ellipse", "1", "1", "cross-hatch", "2", "1", "[]", "", "20", "5"),
        make("d", "diamond", "1", "1", "zigzag", "2", "1", "[]", "", "20", "5"),
        make("e", "arrow", "0", "0", "solid", "2", "1", "[[0,0],[0,0]]", "", "20", "5"),
        make("f", "line", "5", "5", "hachure", "2", "1", "[[0,0],[5,0],[5,5],[0,5],[0,0]]", "", "20", "5"),
        make("g", "freedraw", "0", "0", "solid", "2", "1", "[[0,0],[0,0],[0,0]]", "", "20", "5"),
        make("h", "text", "10", "10", "solid", "2", "1", "[]", "", "20", "5"),
        make("i", "text", "10", "10", "solid", "2", "1", "[]", "zero size", "0", "5"),
        make(
            "j",
            "text",
            "10",
            "10",
            "solid",
            "2",
            "1",
            "[]",
            "unknown font \\ud83d\\ude00 \\u4e2d\\u6587",
            "20",
            "99",
        ),
        make("k", "mystery", "10", "10", "solid", "2", "1", "[]", "", "20", "5"),
        make("l", "rectangle", "100", "100", "hachure", "2", "1", "[]", "", "20", "5"),
    ];
    let json = format!(r#"{{"type":"excalidraw","elements":[{}],"appState":{{}}}}"#, elements.join(","));
    let scene = excalidraw_render::load_str(&json).unwrap();
    let pixmap = render_to_pixmap(&scene, &ExportOptions::default()).expect("something to draw");
    assert!(pixmap.width() > 0);
    let _ = render_to_svg(&scene, &ExportOptions::default());
}

#[test]
fn absurd_sizes_build_quickly_and_refuse_to_export() {
    // Huge ellipses (step count / non-advancing angle), a tall hachured rounded rectangle (scan
    // lines, Bezier splitting), an infinite width and a huge roughness: each used to loop or
    // allocate without end.
    let el = |id: &str, kind: &str, w: &str, h: &str, roughness: &str| {
        format!(
            r##"{{"id":"{id}","type":"{kind}","x":0,"y":0,"width":{w},"height":{h},"angle":0,"strokeColor":"#000",
            "backgroundColor":"#f00","fillStyle":"hachure","strokeWidth":1,"strokeStyle":"solid","roughness":{roughness},
            "opacity":100,"seed":7,"roundness":{{"type":3}}}}"##
        )
    };
    let elements = [
        el("a", "ellipse", "1e15", "1e15", "1"),
        el("b", "ellipse", "1e150", "1e150", "1"),
        el("c", "rectangle", "100", "1e15", "1"),
        el("d", "rectangle", "1e300", "1e300", "1"),
        el("e", "ellipse", "100", "100", "2e16"),
    ];
    let json = format!(r#"{{"type":"excalidraw","elements":[{}],"appState":{{}}}}"#, elements.join(","));
    let scene = excalidraw_render::load_str(&json).unwrap();
    let mut viewport = excalidraw_render::tiny_skia::Pixmap::new(64, 64).unwrap();
    excalidraw_render::render(&scene, &mut viewport.as_mut(), excalidraw_render::tiny_skia::Transform::identity());
    let err = render_to_pixmap(&scene, &ExportOptions::default()).unwrap_err();
    assert!(matches!(err, excalidraw_render::Error::TooLarge { .. }), "{err}");
}
