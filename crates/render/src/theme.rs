//! Excalidraw's dark theme. excalidraw.com draws the light scene and lets CSS turn it dark:
//! `.excalidraw.theme--dark canvas { filter: var(--theme-filter) }` with
//! `--theme-filter: invert(93%) hue-rotate(180deg)` (`css/theme.scss`, `THEME_FILTER` in
//! `constants.ts`). Embedded raster images are drawn through `IMAGE_INVERT_FILTER`
//! (`invert(100%) hue-rotate(180deg) saturate(1.25)`, `renderer/renderElement.ts`) first, so the
//! page filter turns them back to roughly their own colours.
//!
//! Both are colour matrices (Filter Effects 1, "Filter Functions"), applied here to each colour
//! as it is painted instead of to the finished pixels. The two agree: every step is affine, and
//! an affine map commutes with source-over blending (`f(a*s + (1-a)*d) = a*f(s) + (1-a)*f(d)`),
//! so filtering the paint and the background gives the pixels filtering the composite gives. The
//! only difference is where `hue-rotate` leaves the 0..1 range and is clamped (very saturated
//! colours), and then only on anti-aliased edges and translucent overlaps. Filtering per colour
//! keeps the anti-aliasing exact and costs nothing per frame.

use crate::color::Rgba;

/// The canvas theme: Excalidraw's `appState.theme`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

/// `FRAME_STYLE.nameColorDarkTheme`: a frame's name in the dark theme. On excalidraw.com's canvas
/// the name is an HTML label over the canvas, so the theme filter doesn't touch it; an export
/// with dark mode draws it as text and filters it with the rest.
pub const FRAME_NAME_DARK: Rgba = Rgba { r: 0x7a, g: 0x7a, b: 0x7a, a: 255 };

impl Theme {
    pub fn is_dark(self) -> bool {
        self == Theme::Dark
    }

    /// How a colour of the scene (or of anything else drawn on Excalidraw's canvases) looks in
    /// this theme.
    pub fn canvas(self, c: Rgba) -> Rgba {
        match self {
            Theme::Light => c,
            Theme::Dark => theme_filter(c),
        }
    }

    /// How a pixel of an embedded raster image looks in this theme.
    pub fn image(self, c: Rgba) -> Rgba {
        match self {
            Theme::Light => c,
            Theme::Dark => image_filter(c),
        }
    }
}

type Rgb = [f64; 3];

/// `invert(amount)`: `feComponentTransfer` with the table `[amount, 1 - amount]`.
fn invert(c: Rgb, amount: f64) -> Rgb {
    c.map(|v| amount + v * (1.0 - 2.0 * amount))
}

/// `hue-rotate(deg)`: the `feColorMatrix type="hueRotate"` matrix, clamped like every filter
/// primitive's result.
fn hue_rotate(c: Rgb, deg: f64) -> Rgb {
    let (sin, cos) = deg.to_radians().sin_cos();
    let m = [
        [0.213 + cos * 0.787 - sin * 0.213, 0.715 - cos * 0.715 - sin * 0.715, 0.072 - cos * 0.072 + sin * 0.928],
        [0.213 - cos * 0.213 + sin * 0.143, 0.715 + cos * 0.285 + sin * 0.140, 0.072 - cos * 0.072 - sin * 0.283],
        [0.213 - cos * 0.213 - sin * 0.787, 0.715 - cos * 0.715 + sin * 0.715, 0.072 + cos * 0.928 + sin * 0.072],
    ];
    matrix(c, m)
}

/// `saturate(s)`: the `feColorMatrix type="saturate"` matrix.
fn saturate(c: Rgb, s: f64) -> Rgb {
    let m = [
        [0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s],
        [0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s],
        [0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s],
    ];
    matrix(c, m)
}

fn matrix(c: Rgb, m: [[f64; 3]; 3]) -> Rgb {
    m.map(|row| (row[0] * c[0] + row[1] * c[1] + row[2] * c[2]).clamp(0.0, 1.0))
}

fn apply(c: Rgba, f: impl Fn(Rgb) -> Rgb) -> Rgba {
    let rgb = f([c.r, c.g, c.b].map(|v| f64::from(v) / 255.0));
    let [r, g, b] = rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    Rgba { r, g, b, a: c.a }
}

/// `THEME_FILTER`: `invert(93%) hue-rotate(180deg)`. Alpha is kept.
pub fn theme_filter(c: Rgba) -> Rgba {
    apply(c, |rgb| hue_rotate(invert(rgb, 0.93), 180.0))
}

/// What an embedded image's pixel comes out as on the dark canvas: `IMAGE_INVERT_FILTER`
/// (`invert(100%) hue-rotate(180deg) saturate(1.25)`), then the canvas' `THEME_FILTER`.
pub fn image_filter(c: Rgba) -> Rgba {
    apply(c, |rgb| hue_rotate(invert(saturate(hue_rotate(invert(rgb, 1.0), 180.0), 1.25), 0.93), 180.0))
}

/// `pixmap` with `f` applied to each pixel's straight (not premultiplied) colour.
pub(crate) fn filter_pixmap(pixmap: &tiny_skia::Pixmap, f: impl Fn(Rgba) -> Rgba) -> tiny_skia::Pixmap {
    let mut out = pixmap.clone();
    for p in out.pixels_mut() {
        let c = p.demultiply();
        if c.alpha() == 0 {
            continue;
        }
        let Rgba { r, g, b, a } = f(Rgba { r: c.red(), g: c.green(), b: c.blue(), a: c.alpha() });
        *p = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Rgba {
        Rgba::parse(s).unwrap()
    }

    /// Expected values worked out by hand from the CSS matrices, in sRGB like browsers apply
    /// filter functions. `invert(0.93)` maps a channel `v` to `0.93 - 0.86 v`; `hue-rotate(180deg)`
    /// is the matrix `[[-0.574, 1.430, 0.144], [0.426, 0.430, 0.144], [0.426, 1.430, -0.856]]`,
    /// whose rows sum to 1, so greys stay grey.
    #[test]
    fn the_theme_filter_matches_excalidraws_css_filter() {
        // White: 0.93 - 0.86 = 0.07, * 255 = 17.85 -> 18 = 0x12. Excalidraw's dark canvas, #121212.
        assert_eq!(theme_filter(Rgba::WHITE), hex("#121212"));
        // The default stroke #1e1e1e: 30 / 255 = 0.1176; 0.93 - 0.86 * 0.1176 = 0.8288 -> 211.
        assert_eq!(theme_filter(hex("#1e1e1e")), hex("#d3d3d3"));
        // Black: 0.93 -> 237.15 -> 237.
        assert_eq!(theme_filter(Rgba::BLACK), hex("#ededed"));
        // Red stroke #e03131 (224, 49, 49): inverted to (0.1745, 0.7647, 0.7647); rotated:
        // R = -0.574 * 0.1745 + 1.574 * 0.7647 = 1.1035, clamped to 1 -> 255;
        // G = B = 0.426 * 0.1745 + 0.574 * 0.7647 = 0.5133 -> 130.9 -> 131.
        assert_eq!(theme_filter(hex("#e03131")), hex("#ff8383"));
        // The grid's lines, #dddddd and #e5e5e5: 0.93 - 0.86 * 221/255 = 0.1847 -> 47;
        // 0.93 - 0.86 * 229/255 = 0.1577 -> 40.
        assert_eq!(theme_filter(hex("#dddddd")), hex("#2f2f2f"));
        assert_eq!(theme_filter(hex("#e5e5e5")), hex("#282828"));
        // Alpha is untouched.
        assert_eq!(theme_filter(hex("#ffffff80")).a, 0x80);
        assert_eq!(Theme::Light.canvas(hex("#e03131")), hex("#e03131"));
    }

    /// An image pixel goes through `invert(100%) hue-rotate(180deg) saturate(1.25)` and then the
    /// canvas filter, so light stays light: white is 0 after the first invert, stays 0, and the
    /// canvas' invert makes it 0.93 -> 237.
    #[test]
    fn images_are_not_inverted() {
        assert_eq!(image_filter(Rgba::WHITE), hex("#ededed"));
        assert_eq!(image_filter(Rgba::BLACK), hex("#121212"));
        // Red: inverted (0, 1, 1); rotated (1.574 -> 1, 0.574, 0.574); saturated
        // (1.0838 -> 1, 0.5513, 0.5513); inverted at 93% (0.07, 0.4559, 0.4559); rotated:
        // R = -0.574 * 0.07 + 1.574 * 0.4559 = 0.6774 -> 173, G = B = 0.426 * 0.07 + 0.574 * 0.4559
        // = 0.2915 -> 74. Still red, a bit muted: Excalidraw's own comment says as much.
        assert_eq!(image_filter(hex("#ff0000")), hex("#ad4a4a"));
    }
}
