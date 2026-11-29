//! Where inserted images come from: the system clipboard, dropped files and the image dialog. The
//! document side (sizing, scaling down, the file entry) is `excalidraw_edit::image`.
//!
//! egui only reads text from the clipboard, so images are read with `arboard`, which egui-winit
//! already uses. A clipboard is opened for each paste and dropped right after, and the pixels are
//! handed straight to the document, so nothing decoded is kept.
//!
//! Copy and cut write their text with `arboard` too, because egui's own write only logs a failure:
//! a cut must not delete what never reached the clipboard.

use std::path::Path;

use excalidraw_edit::ImageSource;

/// An image read from the clipboard.
pub enum ClipboardImage {
    /// The bytes of an image file that was copied (in Finder or a file manager).
    File(Vec<u8>),
    /// Pixels (a screenshot, or an image copied in a browser or an image editor).
    Rgba { width: u32, height: u32, pixels: Vec<u8> },
}

impl ClipboardImage {
    pub fn source(&self) -> ImageSource<'_> {
        match self {
            ClipboardImage::File(bytes) => ImageSource::File(bytes),
            ClipboardImage::Rgba { width, height, pixels } => {
                ImageSource::Rgba { width: *width, height: *height, pixels }
            }
        }
    }
}

/// The system clipboard could not be opened at all: on Wayland without the data-control protocol
/// and with no X11 display to fall back to, say. egui still pastes text there; images can't be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardUnavailable;

/// Shown when an image-only paste finds no clipboard it can read.
pub const NO_IMAGE_CLIPBOARD: &str = "Images can't be pasted in this session. Drop the file or use the image tool (9).";

/// Reads the clipboard's image, if it holds one. Like `pasteFromClipboard`, a copied file comes
/// first (the first one that is a PNG or JPEG), then image data.
pub fn read_clipboard_image() -> Result<Option<ClipboardImage>, ClipboardUnavailable> {
    let mut clipboard = arboard::Clipboard::new().map_err(|_| ClipboardUnavailable)?;
    if let Ok(paths) = clipboard.get().file_list() {
        for path in paths.iter().filter(|p| is_image_path(p)) {
            if let Ok(bytes) = std::fs::read(path) {
                return Ok(Some(ClipboardImage::File(bytes)));
            }
        }
    }
    let Ok(image) = clipboard.get_image() else { return Ok(None) };
    let (Ok(width), Ok(height)) = (u32::try_from(image.width), u32::try_from(image.height)) else { return Ok(None) };
    Ok(Some(ClipboardImage::Rgba { width, height, pixels: image.bytes.into_owned() }))
}

/// Reads the clipboard's text, for Paste in the context menu (egui only delivers text with a
/// paste shortcut). `None` if there is none or no clipboard can be opened.
pub fn read_clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// What became of writing text to the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardWrite {
    /// The text is on the clipboard.
    Written,
    /// No clipboard could be opened here (see [`ClipboardUnavailable`]); egui's own clipboard is
    /// all there is, and whether its write works can't be told.
    Unavailable,
    /// The clipboard was opened but refused the text.
    Failed,
}

/// Writes `text` to the system clipboard, saying whether it got there.
pub fn write_clipboard_text(text: &str) -> ClipboardWrite {
    let Ok(mut clipboard) = arboard::Clipboard::new() else { return ClipboardWrite::Unavailable };
    match clipboard.set_text(text) {
        Ok(()) => ClipboardWrite::Written,
        Err(_) => ClipboardWrite::Failed,
    }
}

/// The image files the renderer can draw: PNG and JPEG (Excalidraw also takes SVG, GIF, WebP,
/// BMP, ICO and AVIF). The bytes decide in the end; this only routes dropped and copied files.
pub fn is_image_path(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "jfif")
}

/// The extensions the image dialog offers.
pub const IMAGE_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "jfif"];

/// Where the pointer is in the window, in points, asked of AppKit. During a drag from Finder the
/// window gets no mouse events, so egui does not know where a file was dropped.
#[cfg(target_os = "macos")]
pub fn mouse_in_window() -> Option<eframe::egui::Pos2> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    let mtm = MainThreadMarker::new()?;
    let window = NSApplication::sharedApplication(mtm).keyWindow()?;
    // Window base coordinates: from the bottom left, which is the content view's too.
    let at = window.mouseLocationOutsideOfEventStream();
    let height = window.contentView()?.frame().size.height;
    Some(eframe::egui::pos2(at.x as f32, (height - at.y) as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_jpeg_files_are_images_and_drawings_are_not() {
        for name in ["a.png", "B.PNG", "c.jpg", "d.jpeg", "e.jfif"] {
            assert!(is_image_path(Path::new(name)), "{name}");
        }
        for name in ["a.excalidraw", "b.excalidraw.md", "c.gif", "d.svg", "png"] {
            assert!(!is_image_path(Path::new(name)), "{name}");
        }
    }
}
