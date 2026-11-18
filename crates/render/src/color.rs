//! CSS colours as they appear in Excalidraw files.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const BLACK: Rgba = Rgba { r: 0, g: 0, b: 0, a: 255 };
    pub const WHITE: Rgba = Rgba { r: 255, g: 255, b: 255, a: 255 };
    pub const TRANSPARENT: Rgba = Rgba { r: 0, g: 0, b: 0, a: 0 };

    /// `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()/rgba()`, `transparent` and the handful of
    /// named colours Excalidraw's palette and older files use.
    pub fn parse(s: &str) -> Option<Rgba> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("transparent") {
            return Some(Rgba::TRANSPARENT);
        }
        if let Some(hex) = s.strip_prefix('#') {
            let digit = |i: usize, n: usize| u8::from_str_radix(hex.get(i..i + n)?, 16).ok();
            let (r, g, b, a) = match hex.len() {
                3 => (digit(0, 1)? * 17, digit(1, 1)? * 17, digit(2, 1)? * 17, 255),
                4 => (digit(0, 1)? * 17, digit(1, 1)? * 17, digit(2, 1)? * 17, digit(3, 1)? * 17),
                6 => (digit(0, 2)?, digit(2, 2)?, digit(4, 2)?, 255),
                8 => (digit(0, 2)?, digit(2, 2)?, digit(4, 2)?, digit(6, 2)?),
                _ => return None,
            };
            return Some(Rgba { r, g, b, a });
        }
        let lower = s.to_ascii_lowercase();
        if let Some(inner) = lower.strip_prefix("rgba(").or_else(|| lower.strip_prefix("rgb(")) {
            let inner = inner.strip_suffix(')')?;
            let parts: Vec<&str> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
            if parts.len() < 3 {
                return None;
            }
            let chan = |p: &str| -> Option<u8> {
                if let Some(pct) = p.strip_suffix('%') {
                    Some((pct.parse::<f32>().ok()? * 2.55).round().clamp(0.0, 255.0) as u8)
                } else {
                    Some(p.parse::<f32>().ok()?.round().clamp(0.0, 255.0) as u8)
                }
            };
            let a = match parts.get(3) {
                Some(p) => {
                    if let Some(pct) = p.strip_suffix('%') {
                        (pct.parse::<f32>().ok()? * 2.55).round().clamp(0.0, 255.0) as u8
                    } else {
                        (p.parse::<f32>().ok()? * 255.0).round().clamp(0.0, 255.0) as u8
                    }
                }
                None => 255,
            };
            return Some(Rgba { r: chan(parts[0])?, g: chan(parts[1])?, b: chan(parts[2])?, a });
        }
        named(&lower)
    }

    pub fn is_transparent(self) -> bool {
        self.a == 0
    }

    pub fn to_skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }

    /// The colour as an SVG paint, alpha folded into a separate opacity by the caller.
    pub fn svg_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn alpha(self) -> f32 {
        f32::from(self.a) / 255.0
    }
}

fn named(name: &str) -> Option<Rgba> {
    let (r, g, b) = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "pink" => (255, 192, 203),
        "brown" => (165, 42, 42),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        _ => return None,
    };
    Some(Rgba { r, g, b, a: 255 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        assert_eq!(Rgba::parse("#fff"), Some(Rgba::WHITE));
        assert_eq!(Rgba::parse("#1e1e1e"), Some(Rgba { r: 30, g: 30, b: 30, a: 255 }));
        assert_eq!(Rgba::parse("#ff000080"), Some(Rgba { r: 255, g: 0, b: 0, a: 128 }));
        assert_eq!(Rgba::parse("transparent"), Some(Rgba::TRANSPARENT));
        assert_eq!(Rgba::parse("rgb(1, 2, 3)"), Some(Rgba { r: 1, g: 2, b: 3, a: 255 }));
        assert_eq!(Rgba::parse("nonsense"), None);
    }
}
