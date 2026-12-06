//! Thumbnails of drawings for the start screen's gallery.
//!
//! A worker thread renders each drawing with the real renderer, fitted to [`SIZE`] pixels, on the
//! drawing's own background, in the canvas' theme (light, or dark like the canvas when the app's
//! appearance is dark). Results are cached as PNGs in the support folder, named by the file's
//! path, modification time and theme, so the gallery opens without parsing every drawing again and
//! a changed file gets a fresh thumbnail.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::UNIX_EPOCH;

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, vec2};
use excalidraw_render::{ExportOptions, Theme};

/// The largest thumbnail, in pixels: a 16:10 card at 2x.
pub const SIZE: [u32; 2] = [640, 400];
/// Bump when thumbnails would look different (size, renderer), so cached ones are redrawn.
const CACHE_VERSION: u32 = 1;
/// Small drawings aren't blown up past this many pixels per scene unit.
const MAX_SCALE: f32 = 2.0;

pub enum Thumb {
    Loading,
    /// The image and the drawing's background, to fill around it.
    Ready(TextureHandle, Color32),
    /// The drawing has nothing in it.
    Empty,
    Failed,
}

/// Identifies one version of a file: its path and modification time.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Key {
    path: PathBuf,
    modified: u128,
    /// [`excalidraw_render::ellipse_hooks`], which changes how ellipses look.
    hooks: bool,
    /// Drawn in the dark theme.
    dark: bool,
}

impl Key {
    fn of(path: &Path, dark: bool) -> Option<Key> {
        let modified = std::fs::metadata(path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        Some(Key { path: path.to_path_buf(), modified, hooks: excalidraw_render::ellipse_hooks(), dark })
    }

    fn path_hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.path.hash(&mut hasher);
        hasher.finish()
    }

    fn cache_name(&self) -> String {
        let style = if self.hooks { "" } else { "-smooth" };
        let theme = if self.dark { "-dark" } else { "" };
        format!("{:016x}-{}-v{CACHE_VERSION}{style}{theme}.png", self.path_hash(), self.modified)
    }
}

enum Rendered {
    Image(ColorImage),
    Empty,
    Failed,
}

pub struct Thumbs {
    ctx: Context,
    /// The newest version seen of each file.
    current: HashMap<PathBuf, Key>,
    thumbs: HashMap<Key, Thumb>,
    /// Bumped by [`Thumbs::release`]: thumbnails asked for before it are no longer wanted.
    epoch: Arc<AtomicU64>,
    jobs: Sender<(u64, Key)>,
    results: Receiver<(Key, Rendered)>,
    /// Thumbnails are drawn in the dark theme.
    dark: bool,
    /// The paths of the last [`Thumbs::refresh`], to look at again when the theme changes.
    paths: Vec<PathBuf>,
}

impl Thumbs {
    /// `cache`: the folder thumbnails are kept in; `None` keeps them in memory only.
    pub fn new(ctx: &Context, cache: Option<PathBuf>) -> Self {
        let (jobs, job_rx) = channel::<(u64, Key)>();
        let (result_tx, results) = channel();
        let worker_ctx = ctx.clone();
        let epoch = Arc::new(AtomicU64::new(0));
        let current_epoch = epoch.clone();
        std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                loop {
                    let (asked, key) = match job_rx.try_recv() {
                        Ok(job) => job,
                        // Nothing left to draw: what the drawings took goes back to the system.
                        Err(TryRecvError::Empty) => {
                            crate::memory::release_free_memory();
                            let Ok(job) = job_rx.recv() else { return };
                            job
                        }
                        Err(TryRecvError::Disconnected) => return,
                    };
                    if asked != current_epoch.load(Ordering::Relaxed) {
                        continue;
                    }
                    let rendered = render(&key, cache.as_deref());
                    if result_tx.send((key, rendered)).is_err() {
                        return;
                    }
                    worker_ctx.request_repaint();
                }
            })
            .expect("spawn the thumbnail thread");
        Self {
            ctx: ctx.clone(),
            current: HashMap::new(),
            thumbs: HashMap::new(),
            epoch,
            jobs,
            results,
            dark: false,
            paths: Vec::new(),
        }
    }

    /// Draws thumbnails in the dark theme or the light one from now on (all of them again if
    /// that changes).
    #[cfg(test)]
    pub fn is_dark(&self) -> bool {
        self.dark
    }

    pub fn set_dark(&mut self, dark: bool) {
        if self.dark != dark {
            self.dark = dark;
            let paths = std::mem::take(&mut self.paths);
            self.refresh(&paths);
        }
    }

    /// Looks at the files again (call when the list is shown anew or files may have changed),
    /// so edited drawings get new thumbnails.
    pub fn refresh(&mut self, paths: &[PathBuf]) {
        self.paths = paths.to_vec();
        let dark = self.dark;
        self.current = paths.iter().filter_map(|p| Some((p.clone(), Key::of(p, dark)?))).collect();
        let current: std::collections::HashSet<&Key> = self.current.values().collect();
        self.thumbs.retain(|key, _| current.contains(key));
    }

    /// The thumbnail of `path`, asking for it the first time.
    pub fn get(&mut self, path: &Path) -> &Thumb {
        self.receive();
        let Some(key) = self.current.get(path).cloned() else { return &Thumb::Failed };
        let epoch = self.epoch.load(Ordering::Relaxed);
        self.thumbs.entry(key).or_insert_with_key(|key| {
            let _ = self.jobs.send((epoch, key.clone()));
            Thumb::Loading
        })
    }

    /// The gallery is off screen (a drawing is open): its textures are freed and thumbnails still
    /// being made are dropped. They come back from the PNGs on disk when it is shown again.
    pub fn release(&mut self) {
        if !self.thumbs.is_empty() {
            self.thumbs.clear();
            self.epoch.fetch_add(1, Ordering::Relaxed);
        }
        while self.results.try_recv().is_ok() {}
    }

    fn receive(&mut self) {
        while let Ok((key, rendered)) = self.results.try_recv() {
            let thumb = match rendered {
                Rendered::Image(image) => {
                    // The corner is padding, so it's the background.
                    let background = image.pixels.first().copied().unwrap_or(Color32::WHITE);
                    let name = format!("thumb-{}", key.cache_name());
                    Thumb::Ready(self.ctx.load_texture(name, image, TextureOptions::LINEAR), background)
                }
                Rendered::Empty => Thumb::Empty,
                Rendered::Failed => Thumb::Failed,
            };
            // A result for a version no longer current is dropped.
            if self.current.get(&key.path) == Some(&key) {
                self.thumbs.insert(key, thumb);
            }
        }
    }
}

/// Reads the cached thumbnail or renders a new one (and caches it).
fn render(key: &Key, cache: Option<&Path>) -> Rendered {
    let cached = cache.map(|dir| dir.join(key.cache_name()));
    if let Some(pixmap) = cached.as_ref().and_then(|p| tiny_skia::Pixmap::load_png(p).ok()) {
        return Rendered::Image(to_image(&pixmap));
    }
    let Ok(document) = excalidraw_edit::Document::load(&key.path) else { return Rendered::Failed };
    let scene = document.snapshot();
    let Some(bounds) = scene.bounds() else { return Rendered::Empty };
    let (w, h) = (bounds.width().max(1.0), bounds.height().max(1.0));
    // A margin of 6% of the larger side, like a fitted view.
    let padding = 0.06 * w.max(h);
    let scale = (SIZE[0] as f32 / (w + 2.0 * padding)).min(SIZE[1] as f32 / (h + 2.0 * padding)).min(MAX_SCALE);
    let theme = if key.dark { Theme::Dark } else { Theme::Light };
    let opts = ExportOptions { scale, padding, background: true, theme };
    let pixmap = match excalidraw_render::render_to_pixmap(&scene, &opts) {
        Ok(pixmap) => pixmap,
        Err(excalidraw_render::Error::Empty) => return Rendered::Empty,
        Err(_) => return Rendered::Failed,
    };
    if let (Some(dir), Some(file)) = (cache, cached) {
        let _ = std::fs::create_dir_all(dir);
        // Older versions of this file's thumbnail are no longer needed.
        let prefix = format!("{:016x}-", key.path_hash());
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with(&prefix) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let _ = pixmap.save_png(&file);
    }
    Rendered::Image(to_image(&pixmap))
}

fn to_image(pixmap: &tiny_skia::Pixmap) -> ColorImage {
    let size = [pixmap.width() as usize, pixmap.height() as usize];
    let pixels = pixmap
        .pixels()
        .iter()
        .map(|p| Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha()))
        .collect();
    ColorImage { size, source_size: vec2(size[0] as f32, size[1] as f32), pixels }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::TempDir;

    const DRAWING: &str = r##"{"elements":[{"id":"a","type":"rectangle","x":0,"y":0,"width":400,"height":100,
        "strokeColor":"#000000","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
        "roughness":0,"opacity":100,"angle":0,"seed":1}],"appState":{"viewBackgroundColor":"#ffffff"}}"##;

    #[test]
    fn a_drawing_is_rendered_fitted_and_cached_by_version() {
        let dir = TempDir::new("thumbs");
        let cache = dir.0.join("cache");
        let path = dir.0.join("a.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let key = Key::of(&path, false).unwrap();

        let Rendered::Image(image) = render(&key, Some(&cache)) else { panic!("rendered") };
        // A wide drawing fills the width.
        assert_eq!(image.size[0], SIZE[0] as usize);
        assert!(image.size[1] < SIZE[1] as usize);
        assert!(cache.join(key.cache_name()).exists());

        // A new version replaces the old cached file.
        std::fs::write(&path, DRAWING.replace("\"width\":400", "\"width\":40")).unwrap();
        let newer = Key { modified: key.modified + 1, ..key.clone() };
        assert!(matches!(render(&newer, Some(&cache)), Rendered::Image(_)));
        assert!(!cache.join(key.cache_name()).exists());
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);

        std::fs::write(&path, r#"{"elements":[]}"#).unwrap();
        let empty = Key { modified: key.modified + 2, ..key.clone() };
        assert!(matches!(render(&empty, None), Rendered::Empty));
        std::fs::write(&path, "nope").unwrap();
        let bad = Key { modified: key.modified + 3, ..key };
        assert!(matches!(render(&bad, None), Rendered::Failed));
    }

    #[test]
    fn dark_thumbnails_are_cached_apart_and_drawn_through_the_theme_filter() {
        let dir = TempDir::new("thumbs-dark");
        let path = dir.0.join("a.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let (light, dark) = (Key::of(&path, false).unwrap(), Key::of(&path, true).unwrap());
        assert_ne!(light.cache_name(), dark.cache_name());
        let Rendered::Image(image) = render(&dark, None) else { panic!("rendered") };
        // The padding is the white background, which the dark theme shows as #121212.
        assert_eq!(image.pixels[0], Color32::from_rgb(0x12, 0x12, 0x12));
    }

    #[test]
    fn released_thumbnails_are_freed_and_made_again_when_asked_for() {
        let dir = TempDir::new("thumbs-release");
        let path = dir.0.join("a.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut thumbs = Thumbs::new(&Context::default(), None);
        thumbs.refresh(std::slice::from_ref(&path));
        let ready = |thumbs: &mut Thumbs| {
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_secs(10) {
                if matches!(thumbs.get(&path), Thumb::Ready(..)) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            false
        };
        assert!(ready(&mut thumbs));
        thumbs.release();
        assert!(thumbs.thumbs.is_empty(), "the texture is freed");
        assert!(matches!(thumbs.get(&path), Thumb::Loading), "and asked for again");
        assert!(ready(&mut thumbs));
    }
}
