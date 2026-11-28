//! Bringing pasted elements up to date before they join the document.
//!
//! Ported from `data/transform.ts` (`convertToExcalidrawElements`, which `pasteFromClipboard`
//! runs on `excalidraw-api/clipboard` payloads of element skeletons) and `data/restore.ts`
//! (`restoreElements` / `restoreElement` without `repairBindings`, which
//! `addElementsFromPasteOrLibrary` runs on every paste).
//!
//! Skeletons: rectangles, diamonds, ellipses, text (measured), lines, arrows, freedraw, images and
//! frames (with `children`) get ids and Excalidraw's defaults. Not ported: `label` (a bound text
//! made from a skeleton) and an arrow's `start`/`end` shorthand (bindings made from a skeleton);
//! those keys are dropped.
//!
//! Restoring: the legacy `boundElementIds`, `strokeSharpness`, `draw` and text `font` fields are
//! migrated, missing or null fields get their defaults, linear points are normalised, and elements
//! that are invisibly small, of unknown type or empty text are left out. Not ported: link
//! normalisation, elbow-arrow `fixedPoint` repair and version bumps against local elements (a
//! paste has none). Fields this program does not know are kept, as `restoreElement` keeps them.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::{
    document::number,
    elements::{NewText, base, new_freedraw, new_text},
    random::{now_ms, random_id},
    text_edit::{measure_text, normalize_text},
};

/// `DEFAULT_DIMENSION` of `transform.ts`.
const DEFAULT_DIMENSION: f64 = 100.0;
/// `DEFAULT_LINEAR_ELEMENT_PROPS.width` (its height is 0).
const DEFAULT_LINEAR_WIDTH: f64 = 100.0;
/// `DEFAULT_FONT_FAMILY` (Excalifont) and `DEFAULT_FONT_SIZE`.
const DEFAULT_FONT_FAMILY: i64 = 5;
const DEFAULT_FONT_SIZE: f64 = 20.0;
/// The padding around a skeleton frame's children when the frame gives no bounds of its own.
const FRAME_PADDING: f64 = 10.0;
/// `ROUNDNESS.LEGACY`, `ROUNDNESS.PROPORTIONAL_RADIUS`.
const ROUNDNESS_LEGACY: i64 = 1;
const ROUNDNESS_PROPORTIONAL: i64 = crate::elements::ROUNDNESS_PROPORTIONAL;
/// Skeleton keys that are not element fields.
const SKELETON_ONLY: [&str; 4] = ["label", "start", "end", "children"];
/// The element types `restoreElement` knows (`draw` is migrated to `line` first).
const KNOWN_TYPES: [&str; 12] = [
    "rectangle",
    "diamond",
    "ellipse",
    "text",
    "line",
    "arrow",
    "freedraw",
    "image",
    "frame",
    "magicframe",
    "iframe",
    "embeddable",
];
/// `FONT_FAMILY`, for the legacy `font` field.
const FONT_FAMILY: [(&str, i64); 8] = [
    ("Virgil", 1),
    ("Helvetica", 2),
    ("Cascadia", 3),
    ("Excalifont", 5),
    ("Nunito", 6),
    ("Lilita One", 7),
    ("Comic Shanns", 8),
    ("Liberation Sans", 9),
];

/// JavaScript truthiness of a field (`undefined` is a missing key).
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn num(raw: &Map<String, Value>, key: &str) -> Option<f64> {
    raw.get(key).and_then(Value::as_f64)
}

/// The number if it is truthy (`raw.key || fallback`).
fn truthy_num(raw: &Map<String, Value>, key: &str) -> Option<f64> {
    num(raw, key).filter(|n| *n != 0.0 && !n.is_nan())
}

fn str_of<'a>(raw: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    raw.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// `raw.key || default`.
fn or_falsy(raw: &mut Map<String, Value>, key: &str, default: Value) {
    if !truthy(raw.get(key)) {
        raw.insert(key.into(), default);
    }
}

/// `raw.key ?? default`.
fn or_nullish(raw: &mut Map<String, Value>, key: &str, default: Value) {
    if raw.get(key).is_none_or(Value::is_null) {
        raw.insert(key.into(), default);
    }
}

fn points_of(raw: &Map<String, Value>) -> Option<Vec<[f64; 2]>> {
    raw.get("points")?.as_array()?.iter().map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?])).collect()
}

/// `getSizeFromPoints`.
fn size_from_points(points: &[[f64; 2]]) -> (f64, f64) {
    let span = |i: usize| {
        let (lo, hi) =
            points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
        if points.is_empty() { 0.0 } else { hi - lo }
    };
    (span(0), span(1))
}

/// `convertToExcalidrawElements` for the skeletons this program supports. Other types pass
/// through as they are (restoring then keeps what it knows and drops the rest).
pub(crate) fn convert_skeletons(list: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Map<String, Value>> = Vec::with_capacity(list.len());
    let mut frames: Vec<(usize, Vec<String>)> = Vec::new();
    for v in list {
        let Value::Object(mut sk) = v else { continue };
        let children: Vec<String> = match sk.get("children") {
            Some(Value::Array(c)) => c.iter().filter_map(|c| c.as_str().map(String::from)).collect(),
            _ => Vec::new(),
        };
        for key in SKELETON_ONLY {
            sk.remove(key);
        }
        let kind = sk.get("type").and_then(Value::as_str).unwrap_or_default().to_string();
        let id = str_of(&sk, "id").map_or_else(random_id, String::from);
        let (x, y) = (num(&sk, "x").unwrap_or(0.0), num(&sk, "y").unwrap_or(0.0));
        // The defaults, then the skeleton's own fields over them, then what is computed.
        let (mut el, forced): (Map<String, Value>, Map<String, Value>) = match kind.as_str() {
            "rectangle" | "diamond" | "ellipse" => {
                let w = truthy_num(&sk, "width").unwrap_or(DEFAULT_DIMENSION);
                let h = truthy_num(&sk, "height").unwrap_or(DEFAULT_DIMENSION);
                let forced = json_map(json!({ "width": number(w), "height": number(h) }));
                (base(id.clone(), &kind, x, y, w, h, None), forced)
            }
            "line" | "arrow" => {
                let w = truthy_num(&sk, "width").unwrap_or(DEFAULT_LINEAR_WIDTH);
                let h = truthy_num(&sk, "height").unwrap_or(0.0);
                let mut el = base(id.clone(), &kind, x, y, w, h, None);
                el.insert("points".into(), json!([[0, 0], [number(w), number(h)]]));
                el.insert("lastCommittedPoint".into(), Value::Null);
                el.insert("startBinding".into(), Value::Null);
                el.insert("endBinding".into(), Value::Null);
                el.insert("startArrowhead".into(), Value::Null);
                let arrow = kind == "arrow";
                el.insert("endArrowhead".into(), if arrow { json!("arrow") } else { Value::Null });
                if arrow {
                    el.insert("elbowed".into(), json!(false));
                }
                let mut forced =
                    json_map(json!({ "lastCommittedPoint": null, "startBinding": null, "endBinding": null }));
                if !arrow {
                    // `newLinearElement` takes no arrowheads.
                    forced.insert("startArrowhead".into(), Value::Null);
                    forced.insert("endArrowhead".into(), Value::Null);
                }
                (el, forced)
            }
            "text" => {
                let family = sk.get("fontFamily").and_then(Value::as_f64).filter(|f| *f != 0.0);
                let family = family.map_or(DEFAULT_FONT_FAMILY, |f| f as i64);
                let size = truthy_num(&sk, "fontSize").unwrap_or(DEFAULT_FONT_SIZE);
                let line_height = truthy_num(&sk, "lineHeight")
                    .unwrap_or_else(|| excalidraw_render::text::metrics(family).line_height);
                let text = normalize_text(sk.get("text").and_then(Value::as_str).unwrap_or_default());
                let (w, h) = measure_text(&text, family, size, line_height);
                let align = str_of(&sk, "textAlign").unwrap_or("left").to_string();
                let valign = str_of(&sk, "verticalAlign").unwrap_or("top").to_string();
                // `getTextElementPositionOffsets`: x and y name the alignment point.
                let dx = match align.as_str() {
                    "center" => w / 2.0,
                    "right" => w,
                    _ => 0.0,
                };
                let dy = if valign == "middle" { h / 2.0 } else { 0.0 };
                let el = new_text(NewText {
                    id: id.clone(),
                    x: x - dx,
                    y: y - dy,
                    width: w,
                    height: h,
                    text: text.clone(),
                    font_size: size,
                    font_family: family,
                    text_align: "left",
                    vertical_align: "top",
                    container_id: None,
                    line_height,
                    angle: 0.0,
                    group_ids: Vec::new(),
                });
                let original = sk.get("originalText").filter(|v| !v.is_null()).cloned().unwrap_or(json!(text));
                let auto_resize = sk.get("autoResize").filter(|v| !v.is_null()).cloned().unwrap_or(json!(true));
                let container = sk.get("containerId").filter(|v| truthy(Some(v))).cloned().unwrap_or(Value::Null);
                let forced = json_map(json!({
                    "x": number(x - dx), "y": number(y - dy), "width": number(w), "height": number(h),
                    "text": text, "fontSize": number(size), "fontFamily": family, "textAlign": align,
                    "verticalAlign": valign, "containerId": container, "originalText": original,
                    "autoResize": auto_resize, "lineHeight": number(line_height),
                }));
                (el, forced)
            }
            "image" => {
                let w = truthy_num(&sk, "width").unwrap_or(DEFAULT_DIMENSION);
                let h = truthy_num(&sk, "height").unwrap_or(DEFAULT_DIMENSION);
                let mut el = base(id.clone(), "image", x, y, w, h, None);
                el.insert("status".into(), json!("pending"));
                el.insert("fileId".into(), Value::Null);
                el.insert("scale".into(), json!([1, 1]));
                el.insert("crop".into(), Value::Null);
                let forced = json_map(json!({ "width": number(w), "height": number(h), "strokeColor": "transparent" }));
                (el, forced)
            }
            "frame" | "magicframe" => {
                let mut el = base(id.clone(), &kind, x, y, 0.0, 0.0, None);
                el.insert("name".into(), Value::Null);
                (el, Map::new())
            }
            // `convertToExcalidrawElements` passes freedraw skeletons through for
            // `restoreElement` to complete; these are its fields.
            "freedraw" => (new_freedraw(id.clone(), x, y, false), Map::new()),
            _ => {
                out.push(sk);
                continue;
            }
        };
        for (key, value) in sk {
            el.insert(key, value);
        }
        el.extend(forced);
        el.insert("id".into(), json!(id));
        el.insert("isDeleted".into(), json!(false));
        if !truthy(el.get("version")) {
            el.insert("version".into(), json!(1));
        }
        if kind == "arrow"
            && let Some(points) = points_of(&el)
        {
            let (w, h) = size_from_points(&points);
            el.insert("width".into(), number(w));
            el.insert("height".into(), number(h));
        }
        if matches!(kind.as_str(), "frame" | "magicframe") {
            frames.push((out.len(), children));
        }
        out.push(el);
    }
    for (frame, children) in frames {
        adopt_children(&mut out, frame, &children);
    }
    out.into_iter().map(Value::Object).collect()
}

fn json_map(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// The frame part of `convertToExcalidrawElements`: the children (and what is bound to them) join
/// the frame, and a frame without a position or size of its own wraps them with some padding.
fn adopt_children(elements: &mut [Map<String, Value>], frame: usize, children: &[String]) {
    let frame_id = elements[frame].get("id").cloned().unwrap_or(Value::Null);
    let position =
        |els: &[Map<String, Value>], id: &str| els.iter().position(|e| e.get("id").and_then(Value::as_str) == Some(id));
    let mut members: Vec<usize> = Vec::new();
    for child in children {
        let Some(i) = position(elements, child) else { continue };
        elements[i].insert("frameId".into(), frame_id.clone());
        members.push(i);
        let bound: Vec<String> = match elements[i].get("boundElements") {
            Some(Value::Array(b)) => b.iter().filter_map(|b| b.get("id")?.as_str().map(String::from)).collect(),
            _ => Vec::new(),
        };
        for id in bound {
            if let Some(j) = position(elements, &id) {
                elements[j].insert("frameId".into(), frame_id.clone());
                members.push(j);
            }
        }
    }
    if members.is_empty() {
        return;
    }
    let Some(b) = crate::clipboard::raw_bounds(members.iter().map(|&i| &elements[i])) else { return };
    let f = &mut elements[frame];
    let (min_x, min_y) = (b.x - FRAME_PADDING, b.y - FRAME_PADDING);
    let (w, h) = (b.width + 2.0 * FRAME_PADDING, b.height + 2.0 * FRAME_PADDING);
    for (key, value) in [("x", min_x), ("y", min_y), ("width", w), ("height", h)] {
        if truthy_num(f, key).is_none() {
            f.insert(key.into(), number(value));
        }
    }
}

/// `restoreElements(elements, null)`: each element restored, invisibly small ones and those
/// `restoreElement` does not know left out, and a fresh id for an id seen before.
pub(crate) fn restore_elements(list: Vec<Value>) -> Vec<Map<String, Value>> {
    // `boundElementIds` name elements of the payload; their types say what kind of binding it is.
    let kinds: HashMap<String, String> = list
        .iter()
        .filter_map(|v| Some((v.get("id")?.as_str()?.to_string(), v.get("type")?.as_str()?.to_string())))
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(list.len());
    for v in list {
        let Value::Object(raw) = v else { continue };
        if invisibly_small(&raw) {
            continue;
        }
        let Some(mut el) = restore_element(raw, &kinds) else { continue };
        let mut id = el.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
        if seen.contains(&id) {
            id = random_id();
            el.insert("id".into(), json!(id));
        }
        seen.insert(id);
        out.push(el);
    }
    out
}

/// `isInvisiblySmallElement`, on the element as it came.
fn invisibly_small(raw: &Map<String, Value>) -> bool {
    match raw.get("type").and_then(Value::as_str) {
        Some("line" | "arrow" | "freedraw") => raw.get("points").and_then(Value::as_array).is_none_or(|p| p.len() < 2),
        _ => num(raw, "width") == Some(0.0) && num(raw, "height") == Some(0.0),
    }
}

/// `restoreElement`, or `None` for a type it does not know.
fn restore_element(mut raw: Map<String, Value>, kinds: &HashMap<String, String>) -> Option<Map<String, Value>> {
    let kind = match raw.get("type").and_then(Value::as_str)? {
        "draw" => "line",
        k => KNOWN_TYPES.into_iter().find(|t| *t == k)?,
    };
    raw.insert("type".into(), json!(kind));
    match kind {
        "text" => {
            raw.remove("rawText");
            if let Some(font) = raw.get("font").and_then(Value::as_str).map(String::from) {
                let mut parts = font.split(' ');
                let px = parts.next().unwrap_or_default();
                let digits = px.find(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(px, |end| &px[..end]);
                if let Ok(size) = digits.parse::<f64>() {
                    raw.insert("fontSize".into(), number(size));
                }
                let name = parts.next().unwrap_or_default();
                let family = FONT_FAMILY.iter().find(|(n, _)| *n == name).map_or(DEFAULT_FONT_FAMILY, |f| f.1);
                raw.insert("fontFamily".into(), json!(family));
            }
            let text = str_of(&raw, "text").unwrap_or_default().to_string();
            if !truthy(raw.get("lineHeight")) {
                let line_height = match truthy_num(&raw, "height") {
                    // `detectLineHeight`.
                    Some(height) => {
                        let lines = normalize_text(&text).split('\n').count() as f64;
                        height / lines / num(&raw, "fontSize").unwrap_or(DEFAULT_FONT_SIZE)
                    }
                    None => {
                        let family = num(&raw, "fontFamily").map_or(DEFAULT_FONT_FAMILY, |f| f as i64);
                        excalidraw_render::text::metrics(family).line_height
                    }
                };
                raw.insert("lineHeight".into(), number(line_height));
            }
            raw.insert("text".into(), json!(text));
            or_falsy(&mut raw, "textAlign", json!("left"));
            or_falsy(&mut raw, "verticalAlign", json!("top"));
            or_nullish(&mut raw, "containerId", Value::Null);
            or_falsy(&mut raw, "originalText", json!(text));
            or_nullish(&mut raw, "autoResize", json!(true));
            restore_common(&mut raw, kind, kinds);
            if text.is_empty() {
                raw.insert("isDeleted".into(), json!(true));
            }
        }
        "freedraw" => {
            raw.insert("lastCommittedPoint".into(), Value::Null);
            restore_common(&mut raw, kind, kinds);
        }
        "image" => {
            or_falsy(&mut raw, "status", json!("pending"));
            or_falsy(&mut raw, "scale", json!([1, 1]));
            or_nullish(&mut raw, "crop", Value::Null);
            restore_common(&mut raw, kind, kinds);
        }
        "line" | "arrow" => {
            if !raw.contains_key("startArrowhead") {
                raw.insert("startArrowhead".into(), Value::Null);
            }
            if !raw.contains_key("endArrowhead") {
                raw.insert("endArrowhead".into(), if kind == "arrow" { json!("arrow") } else { Value::Null });
            }
            for key in ["startBinding", "endBinding"] {
                let repaired = match raw.get(key) {
                    // `repairBinding`; a binding without a target is no binding here.
                    Some(Value::Object(b)) if b.get("elementId").is_some_and(Value::is_string) => {
                        let mut b = b.clone();
                        or_falsy(&mut b, "focus", json!(0));
                        Value::Object(b)
                    }
                    _ => Value::Null,
                };
                raw.insert(key.into(), repaired);
            }
            raw.insert("lastCommittedPoint".into(), Value::Null);
            // Position and size come from the points, not from `getNormalizedDimensions`.
            let (x, y) = (num(&raw, "x").unwrap_or(0.0), num(&raw, "y").unwrap_or(0.0));
            let (w, h) = (num(&raw, "width").unwrap_or(0.0), num(&raw, "height").unwrap_or(0.0));
            let mut points = points_of(&raw).filter(|p| p.len() >= 2).unwrap_or_else(|| vec![[0.0, 0.0], [w, h]]);
            restore_common(&mut raw, kind, kinds);
            let [ox, oy] = points[0];
            for p in &mut points {
                *p = [p[0] - ox, p[1] - oy];
            }
            let (w, h) = size_from_points(&points);
            let points: Vec<Value> = points.iter().map(|p| json!([number(p[0]), number(p[1])])).collect();
            raw.insert("points".into(), Value::Array(points));
            raw.insert("x".into(), number(x + ox));
            raw.insert("y".into(), number(y + oy));
            raw.insert("width".into(), number(w));
            raw.insert("height".into(), number(h));
        }
        "frame" | "magicframe" => {
            or_nullish(&mut raw, "name", Value::Null);
            restore_common(&mut raw, kind, kinds);
        }
        _ => restore_common(&mut raw, kind, kinds),
    }
    Some(raw)
}

/// `restoreElementWithProperties`: the fields every element has.
fn restore_common(raw: &mut Map<String, Value>, kind: &str, kinds: &HashMap<String, String>) {
    or_falsy(raw, "version", json!(1));
    or_nullish(raw, "versionNonce", json!(0));
    or_nullish(raw, "index", Value::Null);
    or_nullish(raw, "isDeleted", json!(false));
    if !raw.get("id").and_then(Value::as_str).is_some_and(|id| !id.is_empty()) {
        raw.insert("id".into(), json!(random_id()));
    }
    or_falsy(raw, "fillStyle", json!("solid"));
    or_falsy(raw, "strokeWidth", json!(2));
    or_nullish(raw, "strokeStyle", json!("solid"));
    or_nullish(raw, "roughness", json!(1));
    or_nullish(raw, "opacity", json!(100));
    or_falsy(raw, "angle", json!(0));
    or_nullish(raw, "x", json!(0));
    or_nullish(raw, "y", json!(0));
    or_falsy(raw, "strokeColor", json!("#1e1e1e"));
    or_falsy(raw, "backgroundColor", json!("transparent"));
    or_falsy(raw, "width", json!(0));
    or_falsy(raw, "height", json!(0));
    or_nullish(raw, "seed", json!(1));
    or_nullish(raw, "groupIds", json!([]));
    or_nullish(raw, "frameId", Value::Null);
    if !truthy(raw.get("roundness")) {
        let roundness = if raw.get("strokeSharpness").and_then(Value::as_str) == Some("round") {
            // Old elements that would now use the adaptive radius keep the legacy one.
            let adaptive = matches!(kind, "rectangle" | "embeddable" | "iframe" | "image");
            json!({ "type": if adaptive { ROUNDNESS_LEGACY } else { ROUNDNESS_PROPORTIONAL } })
        } else {
            Value::Null
        };
        raw.insert("roundness".into(), roundness);
    }
    // Legacy `boundElementIds`. Upstream calls every entry an arrow, which makes a container's
    // bound text an arrow; the type of the element it names is what it is.
    if let Some(ids) = raw.remove("boundElementIds").filter(|v| truthy(Some(v))) {
        let bound: Vec<Value> = ids
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|id| {
                let kind = if kinds.get(id).is_some_and(|k| k == "text") { "text" } else { "arrow" };
                json!({ "type": kind, "id": id })
            })
            .collect();
        raw.insert("boundElements".into(), Value::Array(bound));
    } else {
        or_nullish(raw, "boundElements", json!([]));
    }
    or_nullish(raw, "updated", number(now_ms()));
    or_falsy(raw, "link", Value::Null);
    or_nullish(raw, "locked", json!(false));
    // `getNormalizedDimensions`.
    for (size, pos) in [("width", "x"), ("height", "y")] {
        if let (Some(s), Some(p)) = (num(raw, size), num(raw, pos))
            && s < 0.0
        {
            raw.insert(size.into(), number(-s));
            raw.insert(pos.into(), number(p + s));
        }
    }
}
