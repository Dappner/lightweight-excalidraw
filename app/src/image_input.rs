//! Where inserted images come from: the system clipboard, dropped files and the image dialog. The
//! document side (sizing, scaling down, the file entry) is `excalidraw_edit::image`.
//!
//! egui only reads text from the clipboard, so images are read with `arboard`, which egui-winit
//! already uses. A clipboard is opened for each paste and dropped right after, and the pixels are
//! handed straight to the document, so nothing decoded is kept.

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

/// Reads the clipboard's image, if it holds one. Like `pasteFromClipboard`, a copied file comes
/// first (the first one that is a PNG or JPEG), then image data.
pub fn read_clipboard_image() -> Option<ClipboardImage> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    if let Ok(paths) = clipboard.get().file_list() {
        for path in paths.iter().filter(|p| is_image_path(p)) {
            if let Ok(bytes) = std::fs::read(path) {
                return Some(ClipboardImage::File(bytes));
            }
        }
    }
    let image = clipboard.get_image().ok()?;
    let (width, height) = (u32::try_from(image.width).ok()?, u32::try_from(image.height).ok()?);
    Some(ClipboardImage::Rgba { width, height, pixels: image.bytes.into_owned() })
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
