//! The viewer: one window showing one drawing, or the start screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, CentralPanel, Color32, Context, CornerRadius, FontId, Frame, IconData, Id, Margin, Order, RichText,
    Stroke, ViewportBuilder, ViewportCommand, vec2,
};
use excalidraw_render::{ExportOptions, Scene};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::canvas::Canvas;
use crate::config::{Config, WindowFrame};
use crate::picker::{self, Picker};
use crate::recents::Recents;
use crate::theme::{self, Palette};
use crate::view::ZOOM_STEP;

pub const APP_NAME: &str = "Lightweight Excalidraw";
const DEFAULT_SIZE: [f32; 2] = [1100.0, 800.0];
/// A burst of file events (an editor's save is several) reloads once, this long after the last.
const RELOAD_DEBOUNCE: Duration = Duration::from_millis(150);
/// The window frame is saved once it has stopped changing for this long.
const SAVE_WINDOW_AFTER: Duration = Duration::from_millis(500);
const NOTICE_LIFETIME: Duration = Duration::from_secs(4);
/// PNG exports are drawn at this many pixels per scene unit.
const EXPORT_SCALE: f32 = 2.0;

/// What the shortcuts and the menu bar can ask for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Open,
    QuickOpen,
    Reload,
    Export,
    ZoomIn,
    ZoomOut,
    ActualSize,
    Fit,
    Close,
    Quit,
}

/// The shortcuts egui handles itself. On macOS the menu bar owns them.
#[cfg(not(target_os = "macos"))]
const SHORTCUTS: &[(Command, egui::KeyboardShortcut)] = {
    use egui::{Key, KeyboardShortcut as Shortcut, Modifiers};
    const CMD: Modifiers = Modifiers::COMMAND;
    const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
    &[
        (Command::Open, Shortcut::new(CMD, Key::O)),
        (Command::QuickOpen, Shortcut::new(CMD, Key::K)),
        (Command::Reload, Shortcut::new(CMD, Key::R)),
        (Command::Export, Shortcut::new(CMD_SHIFT, Key::E)),
        (Command::ZoomIn, Shortcut::new(CMD, Key::Equals)),
        (Command::ZoomIn, Shortcut::new(CMD, Key::Plus)),
        (Command::ZoomOut, Shortcut::new(CMD, Key::Minus)),
        (Command::ActualSize, Shortcut::new(CMD, Key::Num1)),
        (Command::Fit, Shortcut::new(CMD, Key::Num0)),
        (Command::Close, Shortcut::new(CMD, Key::W)),
        (Command::Quit, Shortcut::new(CMD, Key::Q)),
    ]
};

/// How the Open shortcut is written on this platform.
const OPEN_HINT: &str = if cfg!(target_os = "macos") { "⌘O" } else { "Ctrl+O" };

/// How every window is set up.
pub fn window_builder(frame: Option<WindowFrame>) -> ViewportBuilder {
    let mut builder = ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("lightweight-excalidraw")
        // An empty icon keeps the bundle's icon; otherwise eframe swaps in egui's logo.
        .with_icon(IconData::default())
        .with_inner_size(DEFAULT_SIZE)
        .with_min_inner_size(WindowFrame::MIN_SIZE)
        .with_drag_and_drop(true);
    if let Some(frame) = frame {
        builder = builder.with_inner_size(frame.size);
        if let Some(position) = frame.position {
            builder = builder.with_position(position);
        }
    }
    builder
}

/// Whether `path` is named like something the viewer opens.
pub fn is_supported(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.ends_with(".excalidraw") || name.ends_with(".excalidraw.md")
}

/// A file's name without `.excalidraw` or `.excalidraw.md`, for naming exports.
fn display_stem(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_lowercase();
    for suffix in [".excalidraw.md", ".excalidraw"] {
        if lower.ends_with(suffix) {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name)
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

enum Event {
    Loaded {
        id: u64,
        path: PathBuf,
        result: Result<Scene, String>,
    },
    /// The open file (or its folder) changed on disk.
    FileChanged,
    Exported(Result<PathBuf, String>),
}

struct Doc {
    path: PathBuf,
    scene: Arc<Scene>,
    scene_id: u64,
}

/// A load in flight. Only the newest one counts.
struct Loading {
    id: u64,
    /// Opened on purpose, as opposed to reloaded after a change: fits the view, counts as a visit.
    explicit: bool,
}

struct Notice {
    text: String,
    error: bool,
    expires: Option<Instant>,
}

pub struct App {
    ctx: Context,
    config: Config,
    recents: Recents,
    canvas: Canvas,
    doc: Option<Doc>,
    /// The ⌘K palette, while open.
    quick_open: Option<Picker>,
    /// The start screen's list.
    start: Picker,
    notice: Option<Notice>,
    events: Receiver<Event>,
    events_tx: Sender<Event>,
    next_load: u64,
    loading: Option<Loading>,
    next_scene_id: u64,
    reload_at: Option<Instant>,
    /// Keeps the open file watched; dropped (and so stopped) when another file opens.
    watcher: Option<RecommendedWatcher>,
    title: String,
    window_dirty_since: Option<Instant>,
}

impl App {
    pub fn new(ctx: &Context, config: Config, recents: Recents, files: Vec<PathBuf>) -> Self {
        let (events_tx, events) = channel();
        let start = Picker::new(&recents);
        let mut app = Self {
            ctx: ctx.clone(),
            config,
            recents,
            canvas: Canvas::new(ctx),
            doc: None,
            quick_open: None,
            start,
            notice: None,
            events,
            events_tx,
            next_load: 0,
            loading: None,
            next_scene_id: 0,
            reload_at: None,
            watcher: None,
            title: APP_NAME.to_string(),
            window_dirty_since: None,
        };
        if let Some(path) = files.into_iter().next() {
            app.open(&path, true);
        }
        app
    }

    /// Loads `path` in the background. `explicit`: the user chose it, so fit the view and
    /// remember it; otherwise it's a reload that keeps the view.
    fn open(&mut self, path: &Path, explicit: bool) {
        let path =
            std::fs::canonicalize(path).or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf());
        self.next_load += 1;
        let id = self.next_load;
        self.loading = Some(Loading { id, explicit });
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = excalidraw_render::load(&path).map_err(|e| e.to_string());
            let _ = tx.send(Event::Loaded { id, path, result });
            ctx.request_repaint();
        });
    }

    fn notify(&mut self, text: String, error: bool) {
        let expires = (!error).then(|| Instant::now() + NOTICE_LIFETIME);
        self.notice = Some(Notice { text, error, expires });
    }

    fn handle_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Loaded { id, path, result } => {
                    let Some(loading) = self.loading.take_if(|l| l.id == id) else { continue };
                    self.loaded(path, result, loading.explicit);
                }
                Event::FileChanged => self.reload_at = Some(Instant::now() + RELOAD_DEBOUNCE),
                Event::Exported(Ok(path)) => self.notify(format!("Exported {}", file_name(&path)), false),
                Event::Exported(Err(e)) => self.notify(format!("Export failed: {e}"), true),
            }
        }
    }

    fn loaded(&mut self, path: PathBuf, result: Result<Scene, String>, explicit: bool) {
        let scene = match result {
            Ok(scene) => scene,
            Err(e) => {
                // Keep showing the last good scene (if any); the next good load clears this.
                let verb = if explicit { "open" } else { "reload" };
                return self.notify(format!("Couldn't {verb} {}: {e}", file_name(&path)), true);
            }
        };
        let new_file = self.doc.as_ref().is_none_or(|d| d.path != path);
        self.next_scene_id += 1;
        self.doc = Some(Doc { path: path.clone(), scene: Arc::new(scene), scene_id: self.next_scene_id });
        if self.notice.as_ref().is_some_and(|n| n.error) {
            self.notice = None;
        }
        if new_file {
            self.canvas.forget_frames();
            self.watcher = self.watch(&path);
        }
        if explicit || new_file {
            self.canvas.fit();
        }
        if explicit {
            self.recents.visit(&path, now_secs());
            self.start.refresh(&self.recents);
        }
        self.quick_open = None;
    }

    /// Watches `path`'s folder, since editors often save by replacing the file.
    fn watch(&self, path: &Path) -> Option<RecommendedWatcher> {
        let name = path.file_name()?.to_owned();
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // Reading the file raises access events; reacting to those would loop.
            let Ok(event) = event else { return };
            if matches!(event.kind, EventKind::Access(_)) || !event.paths.iter().any(|p| p.file_name() == Some(&name)) {
                return;
            }
            let _ = tx.send(Event::FileChanged);
            ctx.request_repaint();
        })
        .inspect_err(|e| eprintln!("Live reload unavailable: {e}"))
        .ok()?;
        watcher
            .watch(path.parent()?, RecursiveMode::NonRecursive)
            .inspect_err(|e| eprintln!("Live reload unavailable: {e}"))
            .ok()?;
        Some(watcher)
    }

    fn run(&mut self, ctx: &Context, command: Command) {
        match command {
            Command::Open => {
                let picked = rfd::FileDialog::new().add_filter("Excalidraw drawing", &["excalidraw", "md"]).pick_file();
                if let Some(path) = picked {
                    self.open(&path, true);
                }
            }
            Command::QuickOpen => {
                self.quick_open = match self.quick_open {
                    Some(_) => None,
                    None => Some(Picker::new(&self.recents)),
                };
            }
            Command::Reload => {
                if let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) {
                    self.open(&path, false);
                }
            }
            Command::Export => self.export(),
            Command::ZoomIn => self.canvas.zoom_by(ZOOM_STEP),
            Command::ZoomOut => self.canvas.zoom_by(1.0 / ZOOM_STEP),
            Command::ActualSize => self.canvas.actual_size(),
            Command::Fit => self.canvas.fit(),
            Command::Close | Command::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    /// Asks where to save, then exports PNG (at 2×) or SVG, by the chosen extension.
    fn export(&mut self) {
        let Some(doc) = &self.doc else { return };
        let scene = doc.scene.clone();
        let picked = rfd::FileDialog::new()
            .set_file_name(format!("{}.png", display_stem(&doc.path)))
            .add_filter("PNG image", &["png"])
            .add_filter("SVG image", &["svg"])
            .save_file();
        let Some(mut target) = picked else { return };
        if target.extension().is_none() {
            target.set_extension("png");
        }
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = export_to(&scene, &target).map(|()| target);
            let _ = tx.send(Event::Exported(result));
            ctx.request_repaint();
        });
    }

    fn handle_drops(&mut self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>());
        if dropped.is_empty() {
            return;
        }
        match dropped.iter().find(|p| is_supported(p)) {
            Some(path) => self.open(path, true),
            None => self.notify(format!("{} isn't an Excalidraw file", file_name(&dropped[0])), true),
        }
    }

    /// Reloads once the file has been quiet for [`RELOAD_DEBOUNCE`].
    fn reload_when_due(&mut self, ctx: &Context) {
        let Some(due) = self.reload_at else { return };
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        self.reload_at = None;
        if let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) {
            self.open(&path, false);
        }
    }

    fn update_title(&mut self, ctx: &Context) {
        let wanted = self.doc.as_ref().map_or_else(|| APP_NAME.to_string(), |d| file_name(&d.path));
        if wanted != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(wanted.clone()));
            self.title = wanted;
        }
    }

    /// Remembers the window's size and position once they settle.
    fn track_window(&mut self, ctx: &Context) {
        let info = ctx.input(|i| i.viewport().clone());
        let settled = info.minimized != Some(true) && info.fullscreen != Some(true) && info.maximized != Some(true);
        if let (true, Some(inner)) = (settled, info.inner_rect) {
            let frame = WindowFrame {
                size: [inner.width().round(), inner.height().round()],
                position: info.outer_rect.map(|r| [r.min.x.round(), r.min.y.round()]),
            };
            if self.config.window != Some(frame) {
                self.config.window = Some(frame);
                self.window_dirty_since = Some(Instant::now());
            }
        }
        if let Some(since) = self.window_dirty_since {
            if since.elapsed() >= SAVE_WINDOW_AFTER {
                self.config.save();
                self.window_dirty_since = None;
            } else {
                ctx.request_repaint_after(SAVE_WINDOW_AFTER - since.elapsed());
            }
        }
    }

    fn show_notice(&mut self, ctx: &Context, palette: &Palette) {
        if let Some(expires) = self.notice.as_ref().and_then(|n| n.expires) {
            if Instant::now() >= expires {
                self.notice = None;
            } else {
                ctx.request_repaint_after(expires - Instant::now());
            }
        }
        let Some(notice) = &self.notice else { return };
        let color = if notice.error { palette.error } else { palette.text };
        egui::Area::new(Id::new("notice"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(12.0, -12.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(palette.content)
                    .stroke(Stroke::new(1.0_f32, palette.separator))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width((ctx.content_rect().width() - 48.0).max(100.0));
                        ui.label(RichText::new(&notice.text).color(color).size(12.5));
                    });
            });
    }

    fn show_drop_hint(&self, ctx: &Context, palette: &Palette) {
        if !ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("drop_hint")));
        let rect = ctx.content_rect();
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(90));
        painter.text(rect.center(), Align2::CENTER_CENTER, "Drop to open", FontId::proportional(22.0), palette.text);
        painter.rect_stroke(
            rect.shrink(6.0),
            CornerRadius::same(10),
            Stroke::new(2.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
}

fn export_to(scene: &Scene, target: &Path) -> Result<(), String> {
    let opts = ExportOptions { scale: EXPORT_SCALE, ..ExportOptions::default() };
    if target.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        std::fs::write(target, excalidraw_render::render_to_svg(scene, &opts)).map_err(|e| e.to_string())
    } else {
        let pixmap = excalidraw_render::render_to_pixmap(scene, &opts).ok_or("the drawing is empty")?;
        pixmap.save_png(target).map_err(|e| e.to_string())
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        {
            if let Some(path) = crate::finder::take().into_iter().next() {
                self.open(&path, true);
            }
        }
        self.handle_events();
        self.reload_when_due(ctx);

        let mut commands = Vec::new();
        #[cfg(target_os = "macos")]
        commands.extend(crate::menu::take());
        #[cfg(not(target_os = "macos"))]
        commands.extend(
            SHORTCUTS.iter().filter(|(_, s)| ctx.input_mut(|i| i.consume_shortcut(s))).map(|(command, _)| *command),
        );
        for command in commands {
            self.run(ctx, command);
        }
        self.handle_drops(ctx);

        let palette = theme::palette(ctx.style().visuals.dark_mode);
        let now = now_secs();
        let mut action = None;
        let frame = Frame::new().fill(palette.content);
        CentralPanel::default().frame(frame).show(ctx, |ui| match &self.doc {
            Some(doc) => self.canvas.show(ui, &doc.scene, doc.scene_id),
            None => action = self.start.start_screen(ui, &palette, now, OPEN_HINT),
        });
        if let Some(quick_open) = &mut self.quick_open {
            action = quick_open.palette(ctx, &palette, now).or(action);
        }
        match action {
            Some(picker::Action::Open(path)) => self.open(&path, true),
            Some(picker::Action::Remove(path)) => {
                self.recents.remove(&path);
                self.start.refresh(&self.recents);
                if let Some(quick_open) = &mut self.quick_open {
                    quick_open.refresh(&self.recents);
                }
            }
            Some(picker::Action::Dismiss) => self.quick_open = None,
            None => {}
        }

        self.show_notice(ctx, &palette);
        self.show_drop_hint(ctx, &palette);
        self.update_title(ctx);
        self.track_window(ctx);
    }

    fn on_exit(&mut self) {
        self.config.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_files_are_excalidraw_json_and_obsidian_markdown() {
        assert!(is_supported(Path::new("/a/b/Plan.excalidraw")));
        assert!(is_supported(Path::new("/a/b/Plan.EXCALIDRAW")));
        assert!(is_supported(Path::new("Plan.excalidraw.md")));
        assert!(!is_supported(Path::new("notes.md")));
        assert!(!is_supported(Path::new("photo.png")));
        assert!(!is_supported(Path::new("excalidraw")));
    }

    #[test]
    fn export_names_drop_the_drawing_extensions() {
        assert_eq!(display_stem(Path::new("/x/Synth Jam.excalidraw")), "Synth Jam");
        assert_eq!(display_stem(Path::new("/x/Notes.excalidraw.md")), "Notes");
        assert_eq!(display_stem(Path::new("/x/plain.json")), "plain");
    }
}
