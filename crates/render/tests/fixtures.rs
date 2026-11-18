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
            .unwrap_or_else(|| panic!("{}: empty render", path.display()));
        assert_eq!((pixmap.width(), pixmap.height()), png_size(&reference), "{}", path.display());
        checked += 1;
    }
    assert!(checked >= 6, "only {checked} fixtures had references");
}

#[test]
fn fixtures_render_something_and_export_svg() {
    let root = repo_root();
    for name in ["02-control", "synthetic/lines-arrows", "synthetic/text", "synthetic/freedraw"] {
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
