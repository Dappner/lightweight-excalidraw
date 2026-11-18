//! Serde model of the `.excalidraw` file format. Unknown fields are ignored; fields the
//! renderer does not need yet are not modelled.

use serde::Deserialize;

use crate::Bounds;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub app_state: AppState,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub view_background_color: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub width: f32,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub angle: f32,
    #[serde(default = "default_stroke")]
    pub stroke_color: String,
    #[serde(default)]
    pub is_deleted: bool,
    /// Line/arrow/freedraw points, relative to (x, y).
    #[serde(default)]
    pub points: Vec<[f32; 2]>,
}

fn default_stroke() -> String {
    "#1e1e1e".into()
}

impl Element {
    /// Unrotated bounding box. Point-based elements use their points.
    pub fn bounds(&self) -> Bounds {
        if !self.points.is_empty() {
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for [px, py] in &self.points {
                min_x = min_x.min(*px);
                min_y = min_y.min(*py);
                max_x = max_x.max(*px);
                max_y = max_y.max(*py);
            }
            return Bounds {
                min_x: self.x + min_x,
                min_y: self.y + min_y,
                max_x: self.x + max_x,
                max_y: self.y + max_y,
            };
        }
        Bounds { min_x: self.x, min_y: self.y, max_x: self.x + self.width, max_y: self.y + self.height }
    }
}

/// Parse `#rgb`, `#rrggbb`, `#rrggbbaa` or `transparent`.
pub fn parse_color(s: &str) -> Option<tiny_skia::Color> {
    if s == "transparent" {
        return Some(tiny_skia::Color::TRANSPARENT);
    }
    let hex = s.strip_prefix('#')?;
    let digit = |i: usize, n: usize| u8::from_str_radix(hex.get(i..i + n)?, 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 => (digit(0, 1)? * 17, digit(1, 1)? * 17, digit(2, 1)? * 17, 255),
        6 => (digit(0, 2)?, digit(2, 2)?, digit(4, 2)?, 255),
        8 => (digit(0, 2)?, digit(2, 2)?, digit(4, 2)?, digit(6, 2)?),
        _ => return None,
    };
    Some(tiny_skia::Color::from_rgba8(r, g, b, a))
}
