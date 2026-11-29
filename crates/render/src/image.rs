//! Embedded images (`image` elements with a `fileId` into `files`).

use std::sync::Arc;

use base64::Engine;
use tiny_skia::Pixmap;

use crate::{
    display::{EncodedImage, ImagePaint},
    model::Element,
    shape::{Built, ShapeContext, box_bounds, corner_radius},
};

/// Decode a `data:` URL into pixels plus the verified original bytes (for SVG export). Supports
/// PNG and JPEG; anything else (SVG, WebP, GIF, broken data) returns `None` and the element is
/// drawn as a placeholder.
pub fn decode_data_url(data_url: &str) -> Option<(Pixmap, EncodedImage)> {
    let rest = data_url.strip_prefix("data:")?;
    let (header, payload) = rest.split_once(',')?;
    if !header.contains(";base64") {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()?;
    let (pixmap, mime) = decode_image(&bytes)?;
    Some((pixmap, EncodedImage { mime, bytes: bytes.into() }))
}

/// The most pixels an image may have and still be decoded (400 MB as RGBA). The size is read from
/// the file's header first, so a small file that claims to be enormous costs nothing.
pub const MAX_IMAGE_PIXELS: u64 = 100_000_000;

/// Decode the bytes of a PNG or JPEG file: the pixels (premultiplied, as tiny-skia keeps them) and
/// the MIME type of what the bytes actually are, whatever the file was called. `None` for anything
/// else, broken data, or more than [`MAX_IMAGE_PIXELS`].
pub fn decode_image(bytes: &[u8]) -> Option<(Pixmap, &'static str)> {
    let fits = |w: u32, h: u32| u64::from(w) * u64::from(h) <= MAX_IMAGE_PIXELS;
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        // The IHDR chunk comes first: width and height, big-endian, at bytes 16 and 20.
        let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        if !fits(side(16)?, side(20)?) {
            return None;
        }
        return Some((Pixmap::decode_png(bytes).ok()?, "image/png"));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut decoder = jpeg_decoder::Decoder::new(bytes);
        decoder.read_info().ok()?;
        let info = decoder.info()?;
        let (w, h) = (u32::from(info.width), u32::from(info.height));
        if !fits(w, h) {
            return None;
        }
        let pixels = decoder.decode().ok()?;
        let mut pixmap = Pixmap::new(w, h)?;
        let (dst, _) = pixmap.data_mut().as_chunks_mut::<4>();
        match info.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => {
                let (src, _) = pixels.as_chunks::<3>();
                for (d, s) in dst.iter_mut().zip(src) {
                    *d = [s[0], s[1], s[2], 255];
                }
            }
            jpeg_decoder::PixelFormat::L8 => {
                for (d, s) in dst.iter_mut().zip(pixels.iter()) {
                    *d = [*s, *s, *s, 255];
                }
            }
            jpeg_decoder::PixelFormat::L16 => {
                let (src, _) = pixels.as_chunks::<2>();
                for (d, s) in dst.iter_mut().zip(src) {
                    *d = [s[0], s[0], s[0], 255];
                }
            }
            jpeg_decoder::PixelFormat::CMYK32 => {
                let (src, _) = pixels.as_chunks::<4>();
                for (d, s) in dst.iter_mut().zip(src) {
                    // jpeg-decoder returns Adobe-style inverted CMYK: the channels are already K-scaled.
                    let k = f32::from(s[3]) / 255.0;
                    let c = |v: u8| (f32::from(v) * k).round() as u8;
                    *d = [c(s[0]), c(s[1]), c(s[2]), 255];
                }
            }
        }
        return Some((pixmap, "image/jpeg"));
    }
    None
}

pub fn build_image(el: &Element, ctx: &ShapeContext) -> Option<Built> {
    let file = el.file_id.as_deref().and_then(|id| ctx.scene.files.get(id));
    let data_url = file.and_then(|f| f.data_url.as_deref());
    let (pixmap, encoded) = data_url.and_then(decode_data_url).unzip();
    let natural = pixmap.as_ref().map(|p| (p.width(), p.height()));
    let radius = if el.roundness.is_some() { corner_radius(el.width.min(el.height), el) } else { 0.0 };
    let scale = el.scale.unwrap_or([1.0, 1.0]);
    let paint = ImagePaint {
        pixmap: pixmap.map(Arc::new),
        encoded,
        width: el.width as f32,
        height: el.height as f32,
        natural,
        crop: el.crop.map(|c| [c.x as f32, c.y as f32, c.width as f32, c.height as f32]),
        crop_natural: el.crop.map(|c| (c.natural_width as f32, c.natural_height as f32)),
        radius: radius as f32,
        flip: (scale[0] < 0.0, scale[1] < 0.0),
        dark: Default::default(),
    };
    Some(Built {
        paths: Vec::new(),
        knockout: None,
        image: Some(paint),
        origin: (el.x, el.y),
        angle: el.angle,
        center: (el.width / 2.0, el.height / 2.0),
        opacity: el.opacity_fraction(),
        export_bounds: box_bounds(el),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_png_and_jpeg_data_urls() {
        let text = include_str!("../../../tests/fixtures/synthetic/images.excalidraw");
        let scene = crate::load_str(text).unwrap();
        for (id, (w, h)) in [("png1", (160, 100)), ("jpg1", (120, 120))] {
            let url = scene.files[id].data_url.as_deref().unwrap();
            let (pixmap, encoded) = decode_data_url(url).unwrap_or_else(|| panic!("{id} did not decode"));
            assert_eq!((pixmap.width(), pixmap.height()), (w, h), "{id}");
            assert_eq!(encoded.data_url(), url, "{id}: the canonical URL of a normal data URL is the same");
        }
    }

    #[test]
    fn svg_embeds_a_canonical_url_not_the_files_text() {
        let text = include_str!("../../../tests/fixtures/synthetic/images.excalidraw");
        let url = crate::load_str(text).unwrap().files["png1"].data_url.clone().unwrap();
        let payload = url.split_once(',').unwrap().1;
        // Still a decodable PNG, but the header breaks out of the `href` attribute.
        let evil = format!("data:image/png\\\"/><script>alert(1)</script><x a=\\\";base64,{payload}");
        let scene = crate::load_str(&text.replace(&url, &evil)).unwrap();
        let svg = crate::render_to_svg(&scene, &crate::ExportOptions::default());
        assert!(!svg.contains("<script"), "markup from the file reached the SVG");
        assert!(svg.contains(&format!("href=\"data:image/png;base64,{payload}\"")));
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_data_url("data:image/png;base64,AAAA").is_none());
        assert!(decode_data_url("not a data url").is_none());
    }

    #[test]
    fn an_image_claiming_to_be_enormous_is_not_decoded() {
        // A PNG signature and an IHDR chunk for 20000 x 20000 pixels (1.6 GB as RGBA).
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend(b"IHDR");
        png.extend(20000u32.to_be_bytes());
        png.extend(20000u32.to_be_bytes());
        assert!(decode_image(&png).is_none());
        assert!(decode_image(&png[..18]).is_none(), "cut off inside the header");
    }
}
