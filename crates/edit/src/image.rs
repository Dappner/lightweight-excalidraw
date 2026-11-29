//! Inserting images: a new `image` element and its file, from the bytes of a PNG or JPEG file or
//! from decoded pixels (what a clipboard holds).
//!
//! Ported from `App.tsx` (`createImageElement`, `insertImageElement`, `initializeImage`,
//! `initializeImageDimensions`), `newElement.ts` (`newImageElement`), `data/blob.ts`
//! (`generateIdFromFile`, `getActualMimeTypeFromImage`, `resizeImageFile`, which hands the work to
//! `image-blob-reduce`) and the constants `DEFAULT_MAX_IMAGE_WIDTH_OR_HEIGHT` and
//! `MAX_ALLOWED_FILE_BYTES`.
//!
//! The file id is the SHA-1 of the file's bytes, so the same file inserted twice shares one entry
//! in `files` (and gets the id excalidraw.com would give it). An image larger than 1440 pixels
//! either way is scaled down first and re-encoded in its own format, as Excalidraw does; one
//! within that size is embedded as it is (Excalidraw re-encodes it through a canvas, which only
//! changes the bytes). Only PNG and JPEG are accepted: they are what the renderer decodes.
//!
//! Excalidraw creates the element `pending` and marks it `saved` once its host has stored the
//! file; here the file goes into the document together with the element, so the element is
//! `saved` from the start, as it is in files excalidraw.com writes.

use base64::Engine;
use excalidraw_render::tiny_skia::Pixmap;
use serde_json::{Value, json};

use crate::{Document, Point, document::number, elements::base, random::now_ms};

/// `DEFAULT_MAX_IMAGE_WIDTH_OR_HEIGHT`: larger images are scaled down to this before embedding.
pub const DEFAULT_MAX_IMAGE_WIDTH_OR_HEIGHT: u32 = 1440;
/// `MAX_ALLOWED_FILE_BYTES`: the largest file embedded, after scaling.
pub const MAX_ALLOWED_FILE_BYTES: usize = 4 * 1024 * 1024;
/// What `canvas.toBlob(cb, "image/jpeg")` encodes with when no quality is given (0.92).
const JPEG_QUALITY: u8 = 92;

/// The image to insert.
#[derive(Clone, Copy, Debug)]
pub enum ImageSource<'a> {
    /// The bytes of an image file. What they are is read from the bytes, not the file name.
    File(&'a [u8]),
    /// Decoded pixels: straight (not premultiplied) RGBA, row by row. Embedded as PNG.
    Rgba { width: u32, height: u32, pixels: &'a [u8] },
}

/// Where a new image goes and the view it is inserted into.
#[derive(Clone, Copy, Debug)]
pub struct ImagePlacement {
    /// The image is centred here (the pointer, or the middle of the view).
    pub at: Point,
    /// The canvas height in screen points (`appState.height`) and the zoom: an image is at most
    /// half the canvas high on screen.
    pub canvas_height: f64,
    pub zoom: f64,
    /// Join the frame under `at` (paste and drop do; the toolbar's image button does not).
    pub into_frame: bool,
}

/// Why an image was not inserted. The messages are Excalidraw's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Not a PNG or JPEG file.
    Unsupported,
    /// The data could not be decoded or encoded.
    Broken,
    /// Larger than [`MAX_ALLOWED_FILE_BYTES`] even after scaling down.
    TooBig,
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ImageError::Unsupported => "Unsupported file type.",
            ImageError::Broken => "Couldn't insert the image. It's too large or not a readable PNG or JPEG.",
            ImageError::TooBig => "File is too big. Maximum allowed size is 4MB.",
        })
    }
}

impl std::error::Error for ImageError {}

/// A file ready for `files`: its id, type, natural size, and its data URL unless the document
/// already holds it.
struct Prepared {
    id: String,
    mime: &'static str,
    natural: (u32, u32),
    data_url: Option<String>,
}

impl Document {
    /// Insert an image centred on `place.at`, sized like Excalidraw sizes a pasted or dropped one
    /// (its natural size, at most half the canvas high on screen), in the creation style, and
    /// select it. Adds the file to `files` unless the document has a usable one already (an
    /// unusable one is replaced). One undo entry (the file itself is not part of the history).
    /// Returns the new element's id.
    pub fn insert_image(&mut self, source: ImageSource<'_>, place: ImagePlacement) -> Result<String, ImageError> {
        let file = self.prepare_image(source)?;
        let (natural_w, natural_h) = (f64::from(file.natural.0), f64::from(file.natural.1));

        // `initializeImageDimensions(imageElement, forceNaturalSize = true)`.
        let min_height = (place.canvas_height - 120.0).max(160.0);
        let max_height = min_height.min((place.canvas_height * 0.5).floor() / place.zoom);
        let height = natural_h.min(max_height);
        let width = height * (natural_w / natural_h);

        // `createImageElement`: the creation style, except that images never have a stroke colour
        // or rounded corners when they are made; centred on the grid point in grid mode.
        let place = ImagePlacement { at: crate::grid::grid_point(place.at, self.effective_grid_size()), ..place };
        let frame = if place.into_frame { self.top_layer_frame_at(place.at) } else { None };
        let id = self.new_id();
        let style = &self.creation;
        let mut raw =
            base(id.clone(), "image", place.at.x - width / 2.0, place.at.y - height / 2.0, width, height, None);
        raw.insert("strokeColor".into(), json!("transparent"));
        raw.insert("backgroundColor".into(), json!(style.background_color));
        raw.insert("fillStyle".into(), json!(style.fill_style));
        raw.insert("strokeWidth".into(), number(style.stroke_width));
        raw.insert("strokeStyle".into(), json!(style.stroke_style));
        raw.insert("roughness".into(), number(style.roughness));
        raw.insert("opacity".into(), number(style.opacity));
        raw.insert("frameId".into(), json!(frame));
        raw.insert("status".into(), json!("saved"));
        raw.insert("fileId".into(), json!(file.id));
        raw.insert("scale".into(), json!([1, 1]));
        raw.insert("crop".into(), Value::Null);

        // `prepare_image` only hands back data when the document has no usable entry under this
        // id, so an entry that is there (a missing or undecodable data URL) is replaced: the id is
        // the SHA-1 of these bytes, so they are what it was meant to hold.
        if let Some(data_url) = file.data_url {
            let now = number(now_ms());
            let entry = json!({ "mimeType": file.mime, "id": file.id, "dataURL": data_url, "created": now, "lastRetrieved": now });
            self.put_files([(&file.id, &entry)]);
        }
        let id = self.insert(raw).map_err(|_| ImageError::Broken)?;
        self.selection = vec![id.clone()];
        self.commit();
        Ok(id)
    }

    /// `initializeImage` up to the data URL: the file id, scaling down and the size limit. A file
    /// the document already has is used as it is.
    fn prepare_image(&self, source: ImageSource<'_>) -> Result<Prepared, ImageError> {
        let (id, mime, bytes, natural) = match source {
            ImageSource::File(bytes) => {
                let mime = sniff_mime(bytes).ok_or(ImageError::Unsupported)?;
                let id = file_id(bytes);
                if let Some(natural) = self.existing_file_size(&id) {
                    return Ok(Prepared { id, mime, natural, data_url: None });
                }
                let (pixmap, _) = excalidraw_render::decode_image(bytes).ok_or(ImageError::Broken)?;
                // A camera's JPEG can be stored on its side with the way up in its EXIF data.
                // image-blob-reduce turns the pixels and drops the tag; so does this.
                let orientation = if mime == "image/jpeg" { exif_orientation(bytes) } else { 1 };
                match (reduced_size(pixmap.width(), pixmap.height()), orientation) {
                    (None, 1) => (id, mime, bytes.to_vec(), (pixmap.width(), pixmap.height())),
                    (reduced, _) => {
                        let pixmap = match reduced {
                            Some((w, h)) => downscale(&pixmap, w, h).ok_or(ImageError::Broken)?,
                            None => pixmap,
                        };
                        let upright = oriented(pixmap, orientation).ok_or(ImageError::Broken)?;
                        (id, mime, encode(&upright, mime)?, (upright.width(), upright.height()))
                    }
                }
            }
            ImageSource::Rgba { width, height, pixels } => {
                let pixmap = premultiplied(width, height, pixels).ok_or(ImageError::Broken)?;
                let pixmap = match reduced_size(width, height) {
                    Some((w, h)) => downscale(&pixmap, w, h).ok_or(ImageError::Broken)?,
                    None => pixmap,
                };
                let png = encode(&pixmap, "image/png")?;
                let id = file_id(&png);
                let natural = (pixmap.width(), pixmap.height());
                if let Some(natural) = self.existing_file_size(&id) {
                    return Ok(Prepared { id, mime: "image/png", natural, data_url: None });
                }
                (id, "image/png", png, natural)
            }
        };
        if bytes.len() > MAX_ALLOWED_FILE_BYTES {
            return Err(ImageError::TooBig);
        }
        let data_url = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
        Ok(Prepared { id, mime, natural, data_url: Some(data_url) })
    }

    /// The natural size of a file the document holds, if its data decodes.
    fn existing_file_size(&self, id: &str) -> Option<(u32, u32)> {
        let url = self.raw_file(id)?.get("dataURL")?.as_str()?;
        let (pixmap, _) = excalidraw_render::decode_data_url(url)?;
        Some((pixmap.width(), pixmap.height()))
    }
}

/// `getActualMimeTypeFromImage`, for the types the renderer decodes.
pub fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else {
        None
    }
}

/// `generateIdFromFile`: the SHA-1 of the bytes, in lowercase hex.
pub(crate) fn file_id(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let digest = sha1_smol::Sha1::from(bytes).digest().bytes();
    digest.iter().fold(String::with_capacity(40), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// image-blob-reduce's `_calculate_size` with `max` = [`DEFAULT_MAX_IMAGE_WIDTH_OR_HEIGHT`]: the
/// size to scale down to, or `None` if the image fits already.
fn reduced_size(width: u32, height: u32) -> Option<(u32, u32)> {
    let longest = width.max(height);
    if longest <= DEFAULT_MAX_IMAGE_WIDTH_OR_HEIGHT {
        return None;
    }
    let scale = f64::from(DEFAULT_MAX_IMAGE_WIDTH_OR_HEIGHT) / f64::from(longest);
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    Some((side(width), side(height)))
}

/// Straight RGBA into a premultiplied pixmap.
fn premultiplied(width: u32, height: u32, pixels: &[u8]) -> Option<Pixmap> {
    if pixels.len() != (width as usize).checked_mul(height as usize)?.checked_mul(4)? {
        return None;
    }
    let mut pixmap = Pixmap::new(width, height)?;
    let (dst, _) = pixmap.data_mut().as_chunks_mut::<4>();
    let (src, _) = pixels.as_chunks::<4>();
    for (d, s) in dst.iter_mut().zip(src) {
        let a = u16::from(s[3]);
        let mul = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        *d = [mul(s[0]), mul(s[1]), mul(s[2]), s[3]];
    }
    Some(pixmap)
}

/// Scale a pixmap down to `width` x `height` by averaging the source pixels each target pixel
/// covers (a box filter, applied across then down). Excalidraw uses pica's Lanczos filter; for
/// shrinking the two look alike.
fn downscale(src: &Pixmap, width: u32, height: u32) -> Option<Pixmap> {
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let (w, h) = (width as usize, height as usize);
    let columns = coverage(sw, w);
    let rows = coverage(sh, h);
    let source = src.data();
    // Across: sw x sh -> w x sh.
    let mut across = vec![0u8; w * sh * 4];
    for y in 0..sh {
        let row = &source[y * sw * 4..(y + 1) * sw * 4];
        for (x, (first, weights)) in columns.iter().enumerate() {
            let mut sum = [0f32; 4];
            for (k, weight) in weights.iter().enumerate() {
                let p = &row[(first + k) * 4..(first + k) * 4 + 4];
                for c in 0..4 {
                    sum[c] += f32::from(p[c]) * weight;
                }
            }
            let out = &mut across[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for c in 0..4 {
                out[c] = sum[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    // Down: w x sh -> w x h.
    let mut pixmap = Pixmap::new(width, height)?;
    let out = pixmap.data_mut();
    for (y, (first, weights)) in rows.iter().enumerate() {
        for x in 0..w {
            let mut sum = [0f32; 4];
            for (k, weight) in weights.iter().enumerate() {
                let p = &across[((first + k) * w + x) * 4..((first + k) * w + x) * 4 + 4];
                for c in 0..4 {
                    sum[c] += f32::from(p[c]) * weight;
                }
            }
            for c in 0..4 {
                out[(y * w + x) * 4 + c] = sum[c].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Some(pixmap)
}

/// For each of `dst` target pixels, the first of `src` source pixels it covers and how much of
/// each covered source pixel goes into it (the shares add up to 1).
fn coverage(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f64 / dst as f64;
    (0..dst)
        .map(|i| {
            let (lo, hi) = (i as f64 * scale, ((i + 1) as f64 * scale).min(src as f64));
            let first = lo.floor() as usize;
            let last = (hi.ceil() as usize).min(src);
            let weights =
                (first..last).map(|j| ((((j + 1) as f64).min(hi) - (j as f64).max(lo)) / scale) as f32).collect();
            (first, weights)
        })
        .collect()
}

/// The EXIF orientation (1 to 8) of a JPEG file; 1 (upright) when it has none.
fn exif_orientation(jpeg: &[u8]) -> u8 {
    find_exif_orientation(jpeg).filter(|o| (1..=8).contains(o)).unwrap_or(1)
}

fn find_exif_orientation(jpeg: &[u8]) -> Option<u8> {
    // Walk the segments after the SOI marker to the APP1 segment that holds "Exif".
    let mut at = 2;
    let tiff = loop {
        let header = jpeg.get(at..at + 4)?;
        if header[0] != 0xFF || header[1] == 0xDA {
            return None; // not a marker, or the image data has started
        }
        let len = usize::from(u16::from_be_bytes([header[2], header[3]]));
        let body = jpeg.get(at + 4..at + 2 + len)?;
        if header[1] == 0xE1 && body.starts_with(b"Exif\0\0") {
            break &body[6..];
        }
        at += 2 + len;
    };
    // A TIFF header (byte order, 42, the offset of the first directory), then 12-byte entries.
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |i: usize| {
        let b: [u8; 2] = tiff.get(i..i + 2)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    };
    let u32_at = |i: usize| {
        let b: [u8; 4] = tiff.get(i..i + 4)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    };
    let directory = usize::try_from(u32_at(4)?).ok()?;
    let entries = usize::from(u16_at(directory)?);
    (0..entries)
        .map(|i| directory.checked_add(2 + i * 12))
        .find_map(|entry| (u16_at(entry?)? == 0x0112).then(|| u16_at(entry? + 8)))
        .flatten()
        .and_then(|o| u8::try_from(o).ok())
}

/// The pixmap turned and mirrored the way EXIF `orientation` says it is meant to be seen.
fn oriented(src: Pixmap, orientation: u8) -> Option<Pixmap> {
    if !(2..=8).contains(&orientation) {
        return Some(src);
    }
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let turned = orientation >= 5;
    let (w, h) = if turned { (sh, sw) } else { (sw, sh) };
    let mut out = Pixmap::new(w as u32, h as u32)?;
    let (from, _) = src.data().as_chunks::<4>();
    let (to, _) = out.data_mut().as_chunks_mut::<4>();
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = match orientation {
                2 => (sw - 1 - x, y),
                3 => (sw - 1 - x, sh - 1 - y),
                4 => (x, sh - 1 - y),
                5 => (y, x),
                6 => (y, sh - 1 - x),
                7 => (sw - 1 - y, sh - 1 - x),
                _ => (sw - 1 - y, x),
            };
            to[y * w + x] = from[sy * sw + sx];
        }
    }
    Some(out)
}

/// Encode a pixmap as PNG or JPEG.
fn encode(pixmap: &Pixmap, mime: &str) -> Result<Vec<u8>, ImageError> {
    if mime == "image/jpeg" {
        let (w, h) = (u16::try_from(pixmap.width()), u16::try_from(pixmap.height()));
        let (Ok(w), Ok(h)) = (w, h) else { return Err(ImageError::Broken) };
        let mut out = Vec::new();
        // Decoded JPEGs are opaque, so premultiplied is straight; the alpha byte is ignored.
        jpeg_encoder::Encoder::new(&mut out, JPEG_QUALITY)
            .encode(pixmap.data(), w, h, jpeg_encoder::ColorType::Rgba)
            .map_err(|_| ImageError::Broken)?;
        Ok(out)
    } else {
        pixmap.encode_png().map_err(|_| ImageError::Broken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_ids_are_sha1_hex() {
        assert_eq!(file_id(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(file_id(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    #[test]
    fn only_larger_images_are_reduced_and_keep_their_aspect() {
        assert_eq!(reduced_size(1440, 900), None);
        assert_eq!(reduced_size(2880, 1800), Some((1440, 900)));
        assert_eq!(reduced_size(1000, 3000), Some((480, 1440)));
        assert_eq!(reduced_size(10000, 1), Some((1440, 1)), "never below one pixel");
    }

    #[test]
    fn coverage_shares_add_up_to_one() {
        for (src, dst) in [(10, 3), (2880, 1440), (7, 7), (1441, 1440)] {
            let cov = coverage(src, dst);
            assert_eq!(cov.len(), dst);
            for (first, weights) in &cov {
                assert!(first + weights.len() <= src);
                let total: f32 = weights.iter().sum();
                assert!((total - 1.0).abs() < 1e-4, "{src}->{dst}: {total}");
            }
        }
    }

    #[test]
    fn downscaling_averages_the_covered_pixels() {
        // A 4x2 image of a black and a white 2x2 block becomes black and white pixels.
        let mut px = Vec::new();
        for _ in 0..2 {
            px.extend_from_slice(&[0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255]);
        }
        let src = premultiplied(4, 2, &px).unwrap();
        let small = downscale(&src, 2, 1).unwrap();
        assert_eq!(small.data(), &[0, 0, 0, 255, 255, 255, 255, 255]);
        let grey = downscale(&src, 1, 1).unwrap();
        assert_eq!(grey.data(), &[128, 128, 128, 255]);
    }

    #[test]
    fn premultiplies_and_checks_the_length() {
        let p = premultiplied(1, 1, &[255, 0, 100, 128]).unwrap();
        assert_eq!(p.data(), &[128, 0, 50, 128]);
        assert!(premultiplied(2, 2, &[0; 12]).is_none());
    }

    /// A JPEG header with an EXIF orientation, in either byte order.
    fn jpeg_with_orientation(orientation: u8, little: bool) -> Vec<u8> {
        let o = u16::from(orientation);
        let two: fn(u16) -> [u8; 2] = if little { u16::to_le_bytes } else { u16::to_be_bytes };
        let four: fn(u32) -> [u8; 4] = if little { u32::to_le_bytes } else { u32::to_be_bytes };
        let mut tiff = if little { b"II".to_vec() } else { b"MM".to_vec() };
        tiff.extend(two(42));
        tiff.extend(four(8));
        tiff.extend(two(1)); // one entry: tag 0x0112, type SHORT, count 1, value
        tiff.extend(two(0x0112));
        tiff.extend(two(3));
        tiff.extend(four(1));
        tiff.extend(two(o));
        tiff.extend(two(0));
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, b'J', b'F', 0xFF, 0xE1];
        jpeg.extend(u16::try_from(tiff.len() + 8).unwrap().to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(tiff);
        jpeg.extend([0xFF, 0xDA]);
        jpeg
    }

    #[test]
    fn reads_the_exif_orientation_in_either_byte_order() {
        for little in [true, false] {
            for o in 1..=8 {
                assert_eq!(exif_orientation(&jpeg_with_orientation(o, little)), o);
            }
            assert_eq!(exif_orientation(&jpeg_with_orientation(9, little)), 1, "out of range");
        }
        assert_eq!(exif_orientation(&[0xFF, 0xD8, 0xFF, 0xDA]), 1, "no EXIF");
        let whole = jpeg_with_orientation(6, true);
        for cut in 0..whole.len() - 2 {
            assert_eq!(exif_orientation(&whole[..cut]), 1, "truncated at {cut}");
        }
    }

    #[test]
    fn turns_pixels_the_way_exif_says() {
        // A 2x1 image: red then green.
        let (r, g) = ([255, 0, 0, 255], [0, 255, 0, 255]);
        let src = || premultiplied(2, 1, &[r, g].concat()).unwrap();
        let look = |o: u8| {
            let p = oriented(src(), o).unwrap();
            (p.width(), p.height(), p.data().to_vec())
        };
        assert_eq!(look(1), (2, 1, [r, g].concat()));
        assert_eq!(look(2), (2, 1, [g, r].concat()), "mirrored");
        assert_eq!(look(3), (2, 1, [g, r].concat()), "upside down");
        assert_eq!(look(4), (2, 1, [r, g].concat()), "flipped top to bottom");
        assert_eq!(look(5), (1, 2, [r, g].concat()), "transposed");
        assert_eq!(look(6), (1, 2, [r, g].concat()), "a quarter turn clockwise: the left end goes up");
        assert_eq!(look(7), (1, 2, [g, r].concat()), "transverse");
        assert_eq!(look(8), (1, 2, [g, r].concat()), "a quarter turn the other way");
    }

    #[test]
    fn sniffs_png_and_jpeg_only() {
        assert_eq!(sniff_mime(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]), Some("image/png"));
        assert_eq!(sniff_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_mime(b"GIF89a"), None);
        assert_eq!(sniff_mime(b"<svg"), None);
    }
}
