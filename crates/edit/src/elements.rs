//! Constructors for new elements with Excalidraw's defaults.
//!
//! Ported from `newElement.ts` (`_newElementBase`, `newElement`, `newTextElement`,
//! `newLinearElement`, `newArrowElement`, `newFreeDrawElement`) and the default
//! `appState.currentItem*` values: stroke `#1e1e1e`, transparent background, solid fill, stroke
//! width 2, roughness 1, opacity 100, "round" roundness. Key order matches what Excalidraw writes.

use serde_json::{Map, Value, json};

use crate::{
    Document,
    random::{now_ms, random_id, random_integer, random_short_id},
};

/// `ROUNDNESS`.
pub(crate) const ROUNDNESS_PROPORTIONAL: i64 = 2;
pub(crate) const ROUNDNESS_ADAPTIVE: i64 = 3;

fn as_map(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

impl Document {
    /// A fresh element id: a nanoid, or the 8 character form Obsidian needs for block references.
    pub(crate) fn new_id(&self) -> String {
        if self.format == crate::Format::Excalidraw { random_id() } else { random_short_id() }
    }
}

/// `_newElementBase`: the fields every element has, in Excalidraw's order.
pub(crate) fn base(
    id: String,
    kind: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    roundness: Option<i64>,
) -> Map<String, Value> {
    as_map(json!({
        "id": id,
        "type": kind,
        // Integral values as JavaScript writes them (`100`, not `100.0`), like edited elements.
        "x": crate::document::number(x),
        "y": crate::document::number(y),
        "width": crate::document::number(width),
        "height": crate::document::number(height),
        "angle": 0,
        "strokeColor": "#1e1e1e",
        "backgroundColor": "transparent",
        "fillStyle": "solid",
        "strokeWidth": 2,
        "strokeStyle": "solid",
        "roughness": 1,
        "opacity": 100,
        "groupIds": [],
        "frameId": null,
        "index": null,
        "roundness": roundness.map_or(Value::Null, |t| json!({ "type": t })),
        "seed": random_integer() as i64,
        "version": 1,
        "versionNonce": 0,
        "isDeleted": false,
        "boundElements": null,
        "updated": now_ms() as i64,
        "link": null,
        "locked": false,
    }))
}

/// `newElement` for rectangles, diamonds and ellipses at `(x, y)` with no size yet.
pub(crate) fn new_shape(id: String, kind: &str, x: f64, y: f64) -> Map<String, Value> {
    let roundness = if kind == "rectangle" { ROUNDNESS_ADAPTIVE } else { ROUNDNESS_PROPORTIONAL };
    base(id, kind, x, y, 0.0, 0.0, Some(roundness))
}

/// `newArrowElement` / `newLinearElement` as `App.tsx` calls them: arrows get the default end
/// arrowhead, both get the proportional roundness. The first point is added by the caller.
pub(crate) fn new_linear(id: String, kind: &str, x: f64, y: f64) -> Map<String, Value> {
    let mut m = base(id, kind, x, y, 0.0, 0.0, Some(ROUNDNESS_PROPORTIONAL));
    m.insert("points".into(), json!([]));
    m.insert("lastCommittedPoint".into(), Value::Null);
    m.insert("startBinding".into(), Value::Null);
    m.insert("endBinding".into(), Value::Null);
    m.insert("startArrowhead".into(), Value::Null);
    m.insert("endArrowhead".into(), if kind == "arrow" { json!("arrow") } else { Value::Null });
    if kind == "arrow" {
        m.insert("elbowed".into(), json!(false));
    }
    m
}

/// `newFreeDrawElement`.
pub(crate) fn new_freedraw(id: String, x: f64, y: f64, simulate_pressure: bool) -> Map<String, Value> {
    let mut m = base(id, "freedraw", x, y, 0.0, 0.0, None);
    m.insert("points".into(), json!([]));
    m.insert("pressures".into(), json!([]));
    m.insert("simulatePressure".into(), json!(simulate_pressure));
    m.insert("lastCommittedPoint".into(), Value::Null);
    m
}

/// `newTextElement` fields that are not size or position. The caller computes the size.
pub(crate) struct NewText {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: String,
    pub font_size: f64,
    pub font_family: i64,
    pub text_align: &'static str,
    pub vertical_align: &'static str,
    pub container_id: Option<String>,
    pub line_height: f64,
    pub angle: f64,
    pub group_ids: Vec<String>,
}

pub(crate) fn new_text(t: NewText) -> Map<String, Value> {
    let mut m = base(t.id, "text", t.x, t.y, t.width, t.height, None);
    m.insert("angle".into(), crate::document::number(t.angle));
    m.insert("groupIds".into(), json!(t.group_ids));
    m.insert("text".into(), json!(t.text));
    m.insert("fontSize".into(), crate::document::number(t.font_size));
    m.insert("fontFamily".into(), json!(t.font_family));
    m.insert("textAlign".into(), json!(t.text_align));
    m.insert("verticalAlign".into(), json!(t.vertical_align));
    m.insert("containerId".into(), t.container_id.map_or(Value::Null, Value::String));
    m.insert("originalText".into(), json!(t.text));
    m.insert("autoResize".into(), json!(true));
    m.insert("lineHeight".into(), crate::document::number(t.line_height));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_excalidraw() {
        let r = new_shape("a".into(), "rectangle", 1.0, 2.0);
        assert_eq!(r["strokeColor"], "#1e1e1e");
        assert_eq!(r["backgroundColor"], "transparent");
        assert_eq!(r["roundness"], json!({"type": 3}));
        assert_eq!(new_shape("a".into(), "ellipse", 0.0, 0.0)["roundness"], json!({"type": 2}));
        let keys: Vec<&String> = r.keys().collect();
        assert_eq!(&keys[..6], ["id", "type", "x", "y", "width", "height"]);
        let arrow = new_linear("b".into(), "arrow", 0.0, 0.0);
        assert_eq!(arrow["endArrowhead"], "arrow");
        assert_eq!(new_linear("b".into(), "line", 0.0, 0.0)["endArrowhead"], Value::Null);
        assert_eq!(new_freedraw("c".into(), 0.0, 0.0, true)["simulatePressure"], true);
    }
}
