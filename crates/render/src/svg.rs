//! The SVG backend: a self-contained document (text is glyph outlines, so no fonts are needed).

use std::fmt::Write;

use tiny_skia::{FillRule, Path, PathSegment};

use crate::{
    color::Rgba,
    display::{DisplayList, ImagePaint, StyledPath},
    raster::{image_transform, rounded_rect_path},
    theme::{FRAME_NAME_DARK, Theme},
};

/// `THEME_FILTER`, on the root of a dark export.
const THEME_FILTER: &str = "invert(93%) hue-rotate(180deg)";
/// `IMAGE_INVERT_FILTER`, on each raster image of a dark export.
const IMAGE_INVERT_FILTER: &str = "invert(100%) hue-rotate(180deg) saturate(1.25)";

fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.into() }
}

/// Escape `s` for an XML attribute value or text node. Every string the writer emits that is not
/// a number, a hex colour or a generated id goes through this.
fn escape(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains(['&', '<', '>', '"', '\'']) {
        return s.into();
    }
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out.into()
}

fn path_data(path: &Path) -> String {
    let mut d = String::new();
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => write!(d, "M{} {}", num(p.x), num(p.y)),
            PathSegment::LineTo(p) => write!(d, "L{} {}", num(p.x), num(p.y)),
            PathSegment::QuadTo(c, p) => write!(d, "Q{} {} {} {}", num(c.x), num(c.y), num(p.x), num(p.y)),
            PathSegment::CubicTo(a, b, p) => {
                write!(d, "C{} {} {} {} {} {}", num(a.x), num(a.y), num(b.x), num(b.y), num(p.x), num(p.y))
            }
            PathSegment::Close => write!(d, "Z"),
        }
        .unwrap();
    }
    d
}

fn paint_attrs(color: Rgba, opacity: f32) -> (String, Option<String>) {
    let a = color.alpha() * opacity;
    (color.svg_hex(), (a < 0.999).then(|| format!("{:.3}", a)))
}

/// `recolor` replaces the path's colours (keeping their alpha).
fn write_path(out: &mut String, sp: &StyledPath, opacity: f32, recolor: Option<Rgba>) {
    let color_of = |c: Rgba| recolor.map_or(c, |r| Rgba { a: c.a, ..r });
    let _ = write!(out, "<path d=\"{}\"", path_data(&sp.path));
    match sp.fill {
        Some((color, rule)) => {
            let color = color_of(color);
            let (hex, alpha) = paint_attrs(color, opacity);
            let _ = write!(out, " fill=\"{hex}\"");
            if let Some(a) = alpha {
                let _ = write!(out, " fill-opacity=\"{a}\"");
            }
            if rule == FillRule::EvenOdd {
                out.push_str(" fill-rule=\"evenodd\"");
            }
        }
        None => out.push_str(" fill=\"none\""),
    }
    if let Some(stroke) = &sp.stroke {
        let (hex, alpha) = paint_attrs(color_of(stroke.color), opacity);
        let _ = write!(out, " stroke=\"{hex}\" stroke-width=\"{}\"", num(stroke.width));
        if let Some(a) = alpha {
            let _ = write!(out, " stroke-opacity=\"{a}\"");
        }
        if let Some(dash) = &stroke.dash {
            let dash: Vec<String> = dash.iter().map(|v| num(*v)).collect();
            let _ = write!(out, " stroke-dasharray=\"{}\"", dash.join(" "));
        }
    }
    out.push_str("/>\n");
}

/// Render `list` into an SVG document of `width` x `height` scene units, with the scene origin
/// at `(offset_x, offset_y)`.
#[allow(clippy::too_many_arguments)]
pub fn write_svg(
    list: &DisplayList,
    width: f32,
    height: f32,
    scale: f32,
    offset: (f32, f32),
    background: Option<Rgba>,
    links: &std::collections::HashMap<&str, String>,
    theme: Theme,
) -> String {
    let mut out = String::new();
    let dark = theme.is_dark();
    let filter = if dark { format!(" filter=\"{THEME_FILTER}\"") } else { String::new() };
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\"{filter}>",
        num(width),
        num(height),
        num(width * scale),
        num(height * scale)
    );
    if let Some(bg) = background {
        let (hex, alpha) = paint_attrs(bg, 1.0);
        let _ = write!(out, "<rect width=\"100%\" height=\"100%\" fill=\"{hex}\"");
        if let Some(a) = alpha {
            let _ = write!(out, " fill-opacity=\"{a}\"");
        }
        out.push_str("/>\n");
    }
    let _ = writeln!(
        out,
        "<g transform=\"translate({} {})\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        num(offset.0),
        num(offset.1)
    );
    let mut mask_id = 0;
    let mut clip_id = 0;
    for item in &list.items {
        if let Some(clip) = item.clip {
            clip_id += 1;
            let _ = writeln!(
                out,
                "<clipPath id=\"frame-clip-{clip_id}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>\n<g clip-path=\"url(#frame-clip-{clip_id})\">",
                num(clip.left()),
                num(clip.top()),
                num(clip.width()),
                num(clip.height())
            );
        }
        let link = links.get(&*item.id);
        if let Some(href) = link {
            let _ = writeln!(out, "<a href=\"{}\">", escape(href));
        }
        let t = item.transform;
        let _ = write!(
            out,
            "<g transform=\"matrix({} {} {} {} {} {})\"",
            num(t.sx),
            num(t.ky),
            num(t.kx),
            num(t.sy),
            num(t.tx),
            num(t.ty)
        );
        if item.knockout.is_some() {
            mask_id += 1;
            let _ = write!(out, " mask=\"url(#knockout-{mask_id})\"");
        }
        out.push_str(">\n");
        if let Some(image) = &item.image {
            write_image(&mut out, image, item.opacity, &mut clip_id, dark);
        }
        // `addFrameLabelsAsTextElements`: a dark export's frame names are `nameColorDarkTheme`.
        let recolor = (dark && item.frame_label).then_some(FRAME_NAME_DARK);
        for path in item.paths.iter() {
            write_path(&mut out, path, item.opacity, recolor);
        }
        out.push_str("</g>\n");
        if let Some(hole) = item.knockout {
            // Defined after use is valid SVG; the mask lives in the item's local space.
            let _ = writeln!(
                out,
                "<mask id=\"knockout-{mask_id}\" maskUnits=\"userSpaceOnUse\" x=\"-100000\" y=\"-100000\" width=\"200000\" height=\"200000\">\
                 <rect x=\"-100000\" y=\"-100000\" width=\"200000\" height=\"200000\" fill=\"#fff\"/>\
                 <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#000\"/></mask>",
                num(hole.left()),
                num(hole.top()),
                num(hole.width()),
                num(hole.height())
            );
        }
        if link.is_some() {
            out.push_str("</a>\n");
        }
        if item.clip.is_some() {
            out.push_str("</g>\n");
        }
    }
    out.push_str("</g>\n</svg>\n");
    out
}

fn write_image(out: &mut String, image: &ImagePaint, opacity: f32, clip_id: &mut u32, dark: bool) {
    let (w, h) = (image.width, image.height);
    let clip = if image.radius > 0.0 || image.crop.is_some() {
        *clip_id += 1;
        let id = *clip_id;
        let rect = rounded_rect_path(w, h, image.radius).map(|p| path_data(&p)).unwrap_or_default();
        let _ = writeln!(out, "<clipPath id=\"image-clip-{id}\"><path d=\"{rect}\"/></clipPath>");
        Some(id)
    } else {
        None
    };
    let mut op = if opacity < 0.999 { format!(" opacity=\"{opacity:.3}\"") } else { String::new() };
    // Only a file that decodes is embedded, and as its bytes, never as the text the file had.
    let embedded =
        image.source.as_ref().filter(|s| s.decodes()).and_then(|s| Some((s.natural, s.canonical_data_url()?)));
    match embedded {
        Some(((width, height), data_url)) => {
            if dark {
                let _ = write!(op, " filter=\"{IMAGE_INVERT_FILTER}\"");
            }
            let t = image_transform(image, (width, height));
            let _ = write!(out, "<g");
            if let Some(id) = clip {
                let _ = write!(out, " clip-path=\"url(#image-clip-{id})\"");
            }
            let _ = writeln!(
                out,
                "><image href=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" transform=\"matrix({} {} {} {} {} {})\"{op}/></g>",
                escape(&data_url),
                width,
                height,
                num(t.sx),
                num(t.ky),
                num(t.kx),
                num(t.sy),
                num(t.tx),
                num(t.ty)
            );
        }
        _ => {
            let rect = rounded_rect_path(w, h, image.radius).map(|p| path_data(&p)).unwrap_or_default();
            let _ = writeln!(out, "<path d=\"{rect}\" fill=\"#e7e7e7\"{op}/>");
        }
    }
}
