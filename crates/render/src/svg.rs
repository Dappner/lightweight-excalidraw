//! The SVG backend: a self-contained document (text is glyph outlines, so no fonts are needed).

use std::fmt::Write;

use tiny_skia::{FillRule, Path, PathSegment};

use crate::{
    color::Rgba,
    display::{DisplayList, StyledPath},
};

fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.into() }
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

fn write_path(out: &mut String, sp: &StyledPath, opacity: f32) {
    let _ = write!(out, "<path d=\"{}\"", path_data(&sp.path));
    match sp.fill {
        Some((color, rule)) => {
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
        let (hex, alpha) = paint_attrs(stroke.color, opacity);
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
pub fn write_svg(
    list: &DisplayList,
    width: f32,
    height: f32,
    scale: f32,
    offset: (f32, f32),
    background: Option<Rgba>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\">",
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
    for item in &list.items {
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
        for path in &item.paths {
            write_path(&mut out, path, item.opacity);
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
    }
    out.push_str("</g>\n</svg>\n");
    out
}
