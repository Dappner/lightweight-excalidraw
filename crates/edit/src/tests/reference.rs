//! Replays 1166 scenarios recorded from Excalidraw 0.18.1's own element code (resize, rotate, drag,
//! binding) and compares the results. Regenerate with
//! `cd crates/edit/tools/reference && pnpm install && pnpm run generate:transforms`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{Document, HandleKind, Modifiers, Point, ShapeTool};

const DATA: &str = include_str!("../../tests/data/transforms_reference.json");
/// Absolute tolerance on positions and sizes (scene units).
const TOLERANCE: f64 = 1e-6;

fn handle(name: &str) -> HandleKind {
    match name {
        "n" => HandleKind::N,
        "s" => HandleKind::S,
        "e" => HandleKind::E,
        "w" => HandleKind::W,
        "ne" => HandleKind::NE,
        "nw" => HandleKind::NW,
        "se" => HandleKind::SE,
        "sw" => HandleKind::SW,
        other => panic!("handle {other}"),
    }
}

fn point(v: &Value) -> Point {
    Point::new(v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
}

fn document(elements: &Value) -> Document {
    let file =
        serde_json::json!({"type": "excalidraw", "version": 2, "elements": elements, "appState": {}, "files": {}});
    Document::load_str(&file.to_string()).unwrap()
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// Compare what we produced with Excalidraw's result; returns a description of each difference.
fn compare(doc: &Document, expected: &Value, only: &[&str]) -> Vec<String> {
    let mut diffs = Vec::new();
    for (id, want) in expected.as_object().unwrap() {
        if !only.is_empty() && !only.contains(&id.as_str()) {
            continue;
        }
        let Some(got) = doc.element(id) else {
            diffs.push(format!("{id}: missing"));
            continue;
        };
        for (key, ours) in
            [("x", got.x), ("y", got.y), ("width", got.width), ("height", got.height), ("angle", got.angle)]
        {
            let theirs = num(&want[key]).unwrap();
            // angles are equal modulo a full turn
            let d = (ours - theirs).abs();
            let d = if key == "angle" { d.min((d - std::f64::consts::TAU).abs()) } else { d };
            if d > TOLERANCE {
                diffs.push(format!("{id}.{key}: ours {ours}, excalidraw {theirs}"));
            }
        }
        if let Some(fs) = num(&want["fontSize"])
            && (got.font_size - fs).abs() > TOLERANCE
        {
            diffs.push(format!("{id}.fontSize: ours {}, excalidraw {fs}", got.font_size));
        }
        if let Some(points) = want["points"].as_array() {
            if points.len() != got.points.len() {
                diffs.push(format!("{id}.points: {} vs {}", got.points.len(), points.len()));
            } else {
                for (i, (p, q)) in points.iter().zip(&got.points).enumerate() {
                    let (px, py) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
                    if (px - q[0]).abs() > TOLERANCE || (py - q[1]).abs() > TOLERANCE {
                        diffs.push(format!("{id}.points[{i}]: ours {q:?}, excalidraw [{px}, {py}]"));
                    }
                }
            }
        }
        for (key, ours) in [("startBinding", &got.start_binding), ("endBinding", &got.end_binding)] {
            let theirs = &want[key];
            match (ours, theirs.is_null()) {
                (None, true) => {}
                (Some(b), false) => {
                    for (field, a, e) in [
                        ("focus", b.focus, theirs["focus"].as_f64().unwrap()),
                        ("gap", b.gap, theirs["gap"].as_f64().unwrap()),
                    ] {
                        if (a - e).abs() > 1e-4 {
                            diffs.push(format!("{id}.{key}.{field}: ours {a}, excalidraw {e}"));
                        }
                    }
                    if theirs["elementId"] != b.element_id {
                        diffs.push(format!("{id}.{key}.elementId differs"));
                    }
                }
                (a, _) => diffs.push(format!("{id}.{key}: ours {a:?}, excalidraw {theirs}")),
            }
        }
    }
    diffs
}

#[test]
fn matches_excalidraws_own_results() {
    let data: Value = serde_json::from_str(DATA).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert!(cases.len() > 1000);
    let mut failures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let kind = case["kind"].as_str().unwrap();
        *by_kind.entry(kind.to_string()).or_default() += 1;
        let mut doc = document(&case["elements"]);
        let selected: Vec<String> = case["selected"]
            .as_array()
            .map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect())
            .unwrap_or_default();
        doc.set_selection(&selected);
        let mut only: Vec<&str> = Vec::new();
        match kind {
            "resize" => {
                let mods = Modifiers {
                    shift: case["mods"]["shift"].as_bool().unwrap(),
                    alt: case["mods"]["alt"].as_bool().unwrap(),
                    ctrl: false,
                };
                let g = doc.begin_resize(handle(case["handle"].as_str().unwrap()), point(&case["from"])).unwrap();
                doc.resize(&g, point(&case["to"]), mods);
            }
            "rotate" => {
                let shift = case["shift"].as_bool().unwrap();
                let g = doc.begin_rotate(point(&case["pointer"])).unwrap();
                doc.rotate(&g, point(&case["pointer"]), Modifiers { shift, ..Modifiers::default() });
            }
            "move" => {
                let g = doc.begin_move(Point::new(0.0, 0.0), 1.0).unwrap();
                let d = point(&case["delta"]);
                doc.move_selection(&g, d, Modifiers::default());
            }
            "bind" => {
                // Draw the arrow the way a user would, and compare the binding Excalidraw computed.
                let from = point(&case["arrowFrom"]);
                let to = point(&case["arrowTo"]);
                let g = doc.begin_create(ShapeTool::Arrow, from, 1.0, Modifiers::default());
                doc.update_create(&g, to, None, 1.0, Modifiers::default());
                let id = doc.finish_create(g, 1.0, Modifiers::default()).unwrap();
                let mut want = case["expected"]["ar"].clone();
                want["elementId"] = Value::Null;
                // Compare the arrow under its new id.
                let expected = serde_json::json!({ id.clone(): want });
                let diffs = bind_diffs(&doc, &id, &expected[&id], &case["expected"]);
                if !diffs.is_empty() {
                    failures.entry(name.to_string()).or_default().extend(diffs);
                }
                continue;
            }
            other => panic!("unknown case kind {other}"),
        }
        if kind == "move" || kind == "resize" || kind == "rotate" {
            only.clear();
        }
        let diffs = compare(&doc, &case["expected"], &only);
        if !diffs.is_empty() {
            failures.insert(name.to_string(), diffs);
        }
    }
    println!("replayed {} cases: {by_kind:?}", cases.len());
    if !failures.is_empty() {
        // Summarise by case family so a systematic difference is easy to see.
        let mut families: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for (name, diffs) in &failures {
            let family: String = name
                .split_whitespace()
                .filter(|w| w.parse::<f64>().is_err() && !["0", "1", "2", "3"].contains(w))
                .take(3)
                .collect::<Vec<_>>()
                .join(" ");
            let e = families.entry(family).or_insert((0, format!("{name}: {}", diffs[0])));
            e.0 += 1;
        }
        let mut report = format!("{} of {} cases differ from Excalidraw:\n", failures.len(), cases.len());
        for (family, (n, example)) in families {
            report += &format!("  {n:4} x {family}: e.g. {example}\n");
        }
        panic!("{report}");
    }
}

/// Compare the binding Excalidraw computed for the arrow `ar` with ours for the drawn arrow `id`.
fn bind_diffs(doc: &Document, id: &str, _want: &Value, expected: &Value) -> Vec<String> {
    let want = &expected["ar"];
    let got = doc.element(id).unwrap();
    let mut diffs = Vec::new();
    for (key, ours) in [("startBinding", &got.start_binding), ("endBinding", &got.end_binding)] {
        let theirs = &want[key];
        match ours {
            Some(b) if !theirs.is_null() => {
                if theirs["elementId"] != b.element_id {
                    diffs.push(format!("{key}.elementId {} vs {}", b.element_id, theirs["elementId"]));
                }
                for (field, a) in [("focus", b.focus), ("gap", b.gap)] {
                    let e = theirs[field].as_f64().unwrap();
                    if (a - e).abs() > 1e-4 {
                        diffs.push(format!("{key}.{field}: ours {a}, excalidraw {e}"));
                    }
                }
            }
            None if theirs.is_null() => {}
            _ => diffs.push(format!("{key}: ours {ours:?}, excalidraw {theirs}")),
        }
    }
    diffs
}

#[test]
fn wrapping_matches_excalidraws_wrap_text() {
    let data: Value = serde_json::from_str(DATA).unwrap();
    let cases = data["wrapCases"].as_array().unwrap();
    assert!(cases.len() > 100);
    // Excalidraw's run used 10 units per character.
    let width = |s: &str| s.chars().count() as f64 * 10.0;
    let mut bad = Vec::new();
    for c in cases {
        let (text, max) = (c["text"].as_str().unwrap(), c["maxWidth"].as_f64().unwrap());
        let ours = crate::text_edit::wrap_text_with(text, max, &width);
        if ours != c["wrapped"].as_str().unwrap() {
            bad.push(format!("{text:?} at {max}: ours {ours:?}, excalidraw {:?}", c["wrapped"]));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} wrap cases differ:\n{}",
        bad.len(),
        cases.len(),
        bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
}
