//! Renders every fixture at scale 2 and compares it with Excalidraw's reference export
//! (`tests/reference/<fixture>.png`): the size must match exactly (a mismatch means wrong bounds or
//! padding), and the pixels must stay within the fixture's reviewed tolerance in
//! `tests/reference/tolerances.json`, which `tools/reference/src/compare.mjs --strict` enforces too.

use std::path::{Path, PathBuf};

use excalidraw_render::{ExportOptions, load, render_to_pixmap, render_to_svg, tiny_skia::Pixmap};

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

/// Mean colour of each `block` x `block` tile (partial tiles at the right and bottom edges average
/// the pixels they have), composited over white. Returned row-major, RGB in 0-255.
fn block_means(pixmap: &Pixmap, block: usize) -> Vec<[f32; 3]> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let bw = w.div_ceil(block);
    let mut sums = vec![[0u32; 4]; bw * h.div_ceil(block)];
    for (y, row) in pixmap.pixels().chunks_exact(w).enumerate() {
        let tiles = &mut sums[(y / block) * bw..(y / block + 1) * bw];
        for (x, p) in row.iter().enumerate() {
            // Premultiplied, so over white is `c + (255 - a)`.
            let white = 255 - u32::from(p.alpha());
            let s = &mut tiles[x / block];
            s[0] += u32::from(p.red()) + white;
            s[1] += u32::from(p.green()) + white;
            s[2] += u32::from(p.blue()) + white;
            s[3] += 1;
        }
    }
    sums.iter().map(|s| [0, 1, 2].map(|c| s[c] as f32 / s[3] as f32)).collect()
}

/// The difference metric shared with `compare.mjs` (`blockDiff`): the number of `block` x `block`
/// tiles whose mean colour differs from the reference's by more than `threshold` levels (mean of
/// the per-channel absolute differences). Averaging tiles washes out antialiasing and sub-pixel
/// wobble; a moved, missing or extra element shows up as tiles past the threshold.
fn block_diff(reference: &Pixmap, ours: &Pixmap, block: usize, threshold: f32) -> usize {
    let (a, b) = (block_means(reference, block), block_means(ours, block));
    a.iter().zip(&b).filter(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs()).sum::<f32>() / 3.0 > threshold).count()
}

#[test]
fn output_matches_excalidraw_reference() {
    let root = repo_root();
    let fixture_dir = root.join("tests/fixtures");
    let reference_dir = root.join("tests/reference");
    let tolerances_file = reference_dir.join("tolerances.json");
    let tolerances: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tolerances_file).unwrap()).unwrap();
    let block = tolerances["block"].as_u64().expect("tolerances.json: block") as usize;
    let threshold = tolerances["threshold"].as_f64().expect("tolerances.json: threshold") as f32;
    let limits = tolerances["fixtures"].as_object().expect("tolerances.json: fixtures");

    let mut all = Vec::new();
    fixtures(&fixture_dir, &mut all);
    all.sort();
    let names: Vec<String> = all
        .iter()
        .map(|p| p.strip_prefix(&fixture_dir).unwrap().with_extension("").to_string_lossy().replace('\\', "/"))
        .collect();
    let mut failures: Vec<String> = limits
        .keys()
        .filter(|k| !names.contains(k))
        .map(|k| format!("{k}: listed in tolerances.json but there is no tests/fixtures/{k}.excalidraw"))
        .collect();

    // Fixtures render in parallel: the largest takes about a second in a debug build.
    let results: Vec<Result<String, String>> = std::thread::scope(|s| {
        let handles: Vec<_> = all
            .iter()
            .zip(&names)
            .map(|(path, name)| {
                let reference = reference_dir.join(format!("{name}.png"));
                let limit = limits.get(name).map(|l| l["max"].as_u64().expect("tolerances.json: max") as usize);
                s.spawn(move || {
                    let Some(max) = limit else {
                        return Err(format!("{name}: no entry in tests/reference/tolerances.json"));
                    };
                    if !reference.exists() {
                        return Err(format!("{name}: no reference {}", reference.display()));
                    }
                    let reference = Pixmap::load_png(&reference).map_err(|e| format!("{name}: {e}"))?;
                    let scene = load(path).map_err(|e| format!("{name}: {e}"))?;
                    let ours = render_to_pixmap(&scene, &ExportOptions { scale: 2.0, ..ExportOptions::default() })
                        .map_err(|e| format!("{name}: {e}"))?;
                    let (ref_size, our_size) = ((reference.width(), reference.height()), (ours.width(), ours.height()));
                    if ref_size != our_size {
                        return Err(format!("{name}: size {our_size:?}, reference {ref_size:?}"));
                    }
                    let diff = block_diff(&reference, &ours, block, threshold);
                    let line = format!("{name}: {diff} tiles differ (max {max})");
                    if diff > max { Err(line) } else { Ok(line) }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for result in results {
        match result {
            Ok(line) => println!("{line}"),
            Err(line) => failures.push(line),
        }
    }
    assert!(
        failures.is_empty(),
        "{}\n(if a change is meant to move pixels, re-measure and update {} after looking at \
         tools/reference's compare output)",
        failures.join("\n"),
        tolerances_file.display()
    );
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

#[test]
fn svg_export_wraps_linked_elements_in_anchors() {
    // `renderElementToSvg`: an element with a link is put in `<a href="normalizeLink(link)">`.
    let el = |id: &str, x: u32, link: &str| {
        format!(
            r##"{{"id":"{id}","type":"rectangle","x":{x},"y":0,"width":50,"height":50,"angle":0,"strokeColor":"#000",
            "backgroundColor":"transparent","fillStyle":"solid","strokeWidth":1,"strokeStyle":"solid","roughness":0,
            "opacity":100,"seed":1,"link":{link}}}"##
        )
    };
    let elements = [
        el("a", 0, r#""https://excalidraw.com/?a=1&b=2""#),
        el("b", 100, "null"),
        el("c", 200, r#""javascript:alert(1)""#),
    ];
    let json = format!(r#"{{"type":"excalidraw","elements":[{}],"appState":{{}}}}"#, elements.join(","));
    let scene = excalidraw_render::load_str(&json).unwrap();
    let svg = render_to_svg(&scene, &ExportOptions::default());
    assert_eq!(svg.matches("<a href=").count(), 2, "{svg}");
    assert_eq!(svg.matches("</a>").count(), 2);
    assert!(svg.contains(r#"<a href="https://excalidraw.com/?a=1&amp;b=2">"#), "escaped");
    assert!(svg.contains(r#"<a href="about:blank">"#), "sanitised like Excalidraw");
}
