//! The viewer: one window showing one drawing, or the start screen.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, CentralPanel, Color32, Context, CornerRadius, FontId, Frame, IconData, Id, Margin, Order, RichText,
    Stroke, ViewportBuilder, ViewportCommand, vec2,
};
use excalidraw_edit::Document;
use excalidraw_render::{ExportOptions, Scene};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::autopilot::Autopilot;
use crate::canvas::Canvas;
use crate::config::{Config, WindowFrame};
use crate::editor::Editor;
use crate::picker::{self, Picker};
use crate::recents::Recents;
use crate::style_bar::StyleBar;
use crate::theme::{self, Palette};
use crate::tool;
use crate::toolbar::{self, Toolbar};
use crate::view::ZOOM_STEP;

pub const APP_NAME: &str = "Lightweight Excalidraw";
const DEFAULT_SIZE: [f32; 2] = [1100.0, 800.0];
/// A burst of file events (an editor's save is several) reloads once, this long after the last.
const RELOAD_DEBOUNCE: Duration = Duration::from_millis(150);
/// The window frame is saved once it has stopped changing for this long.
const SAVE_WINDOW_AFTER: Duration = Duration::from_millis(500);
const NOTICE_LIFETIME: Duration = Duration::from_secs(4);
/// An edit is written to the file this long after the last change (and the pointer is up).
const AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(300);
/// How many of our own writes are remembered, to recognise them when the file watcher reports them.
const OWN_WRITES_KEPT: usize = 8;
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

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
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
        result: Result<Box<Document>, String>,
    },
    /// A file chosen in the Open dialog.
    Picked(PathBuf),
    /// Where the Export dialog said to save.
    ExportTo(PathBuf),
    /// The open file (or its folder) changed on disk.
    FileChanged,
    Exported(Result<PathBuf, String>),
}

struct Doc {
    path: PathBuf,
    document: Document,
    /// Tells documents apart (a reload is a new generation).
    generation: u64,
    /// The document revision last seen, to notice edits.
    seen_revision: u64,
    /// When the pending edits are written.
    save_at: Option<Instant>,
    /// Hashes of the bytes we wrote last, so the file watcher can ignore our own writes.
    own_writes: VecDeque<u64>,
    /// The file changed on disk under unsaved edits. Autosave is paused until the user keeps
    /// their edits or loads the outside version, so neither is lost silently.
    conflict: bool,
    /// The revision last written to a "(my edits)" copy during a conflict, so it's written once.
    copied_revision: Option<u64>,
}

/// A load in flight. Only the newest one counts.
struct Loading {
    id: u64,
    /// Opened on purpose, as opposed to reloaded after a change: fits the view, counts as a visit.
    explicit: bool,
    /// Replace the open document even if it has unsaved edits (Load theirs, Reload).
    discard_edits: bool,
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
    toolbar: Toolbar,
    style_bar: StyleBar,
    editor: Editor,
    autopilot: Option<Autopilot>,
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
            toolbar: Toolbar::default(),
            style_bar: StyleBar::default(),
            editor: Editor::default(),
            autopilot: Autopilot::from_env(),
        };
        if let Some(path) = files.into_iter().next() {
            app.open(&path, true);
        }
        app
    }

    /// Loads `path` in the background. `explicit`: the user chose it, so fit the view and
    /// remember it; otherwise it's a reload that keeps the view.
    fn open(&mut self, path: &Path, explicit: bool) {
        self.load(path, explicit, false);
    }

    /// [`open`](Self::open), optionally replacing a document that has unsaved edits.
    fn load(&mut self, path: &Path, explicit: bool, discard_edits: bool) {
        if explicit {
            // Text still being typed counts, and an empty new text must be dropped, not saved.
            if let Some(doc) = &mut self.doc {
                self.editor.finish_text(&mut doc.document);
            }
            self.save_now();
        }
        let path =
            std::fs::canonicalize(path).or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf());
        self.next_load += 1;
        let id = self.next_load;
        self.loading = Some(Loading { id, explicit, discard_edits });
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = Document::load(&path).map(Box::new).map_err(|e| e.to_string());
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
                    self.loaded(path, result, loading);
                }
                Event::Picked(path) => self.open(&path, true),
                Event::ExportTo(target) => self.export_to(target),
                Event::FileChanged => self.reload_at = Some(Instant::now() + RELOAD_DEBOUNCE),
                Event::Exported(Ok(path)) => self.notify(format!("Exported {}", file_name(&path)), false),
                Event::Exported(Err(e)) => self.notify(format!("Export failed: {e}"), true),
            }
        }
    }

    fn loaded(&mut self, path: PathBuf, result: Result<Box<Document>, String>, loading: Loading) {
        let explicit = loading.explicit;
        let document = match result {
            Ok(document) => *document,
            Err(e) => {
                // Keep showing the last good scene (if any); the next good load clears this.
                let verb = if explicit { "open" } else { "reload" };
                return self.notify(format!("Couldn't {verb} {}: {e}", file_name(&path)), true);
            }
        };
        let new_file = self.doc.as_ref().is_none_or(|d| d.path != path);
        // A reload that finishes after the user started editing again must not drop those edits.
        if !new_file && !explicit && !loading.discard_edits && self.has_unsaved_edits() {
            self.enter_conflict();
            return;
        }
        self.next_scene_id += 1;
        let seen_revision = document.revision();
        self.doc = Some(Doc {
            path: path.clone(),
            document,
            generation: self.next_scene_id,
            seen_revision,
            save_at: None,
            own_writes: VecDeque::new(),
            conflict: false,
            copied_revision: None,
        });
        if let Some(doc) = &mut self.doc {
            doc.document.set_creation_style(self.config.style.clone());
        }
        if new_file {
            self.editor = Editor::default();
        } else {
            self.editor.reset_after_reload();
        }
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
                let start = self.doc.as_ref().and_then(|d| d.path.parent().map(Path::to_path_buf));
                self.ask_for_file(
                    move || {
                        let dialog = rfd::FileDialog::new().add_filter("Excalidraw drawing", &["excalidraw", "md"]);
                        start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).pick_file()
                    },
                    Event::Picked,
                );
            }
            Command::QuickOpen => {
                self.quick_open = match self.quick_open {
                    Some(_) => None,
                    None => Some(Picker::new(&self.recents)),
                };
            }
            Command::Reload => {
                // Edits are written first (to a copy during a conflict), so the reload may replace them.
                self.save_now();
                if let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) {
                    self.load(&path, false, true);
                }
            }
            Command::Export => self.export(),
            Command::ZoomIn => self.canvas.zoom_by(ZOOM_STEP),
            Command::ZoomOut => self.canvas.zoom_by(1.0 / ZOOM_STEP),
            Command::ActualSize => self.canvas.actual_size(),
            Command::Fit => self.canvas.fit(),
            Command::Close | Command::Quit => {
                if let Some(doc) = &mut self.doc {
                    self.editor.finish_text(&mut doc.document);
                }
                self.save_now();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Asks where to save; the answer comes back as [`Event::ExportTo`].
    fn export(&mut self) {
        let Some(doc) = &self.doc else { return };
        let (name, start) = (format!("{}.png", display_stem(&doc.path)), doc.path.parent().map(Path::to_path_buf));
        self.ask_for_file(
            move || {
                let dialog = rfd::FileDialog::new()
                    .set_file_name(name)
                    .add_filter("PNG image", &["png"])
                    .add_filter("SVG image", &["svg"]);
                start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).save_file()
            },
            Event::ExportTo,
        );
    }

    /// Exports the open drawing to `target`: SVG or PNG (at 2×), by its extension.
    fn export_to(&mut self, mut target: PathBuf) {
        let Some(doc) = &self.doc else { return };
        let scene = doc.document.snapshot();
        if target.extension().is_none() {
            target.set_extension("png");
        }
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = export_file(&scene, &target).map(|()| target);
            let _ = tx.send(Event::Exported(result));
            ctx.request_repaint();
        });
    }

    /// Shows a file dialog and sends `event` with the file chosen, if any. macOS panels run
    /// their own modal loop and must be shown from the main thread; elsewhere a dialog would
    /// freeze the window (and get it reported as not responding), so it runs on its own thread.
    fn ask_for_file(&self, ask: impl FnOnce() -> Option<PathBuf> + Send + 'static, event: fn(PathBuf) -> Event) {
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        let answer = move || {
            if let Some(path) = ask() {
                let _ = tx.send(event(path));
                ctx.request_repaint();
            }
        };
        if cfg!(target_os = "macos") {
            answer();
        } else {
            std::thread::spawn(answer);
        }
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

    /// Looks at the file once it has been quiet for [`RELOAD_DEBOUNCE`]: our own writes are
    /// ignored, an outside change is loaded unless there are unsaved edits, which win.
    fn reload_when_due(&mut self, ctx: &Context) {
        let Some(due) = self.reload_at else { return };
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        self.reload_at = None;
        let Some(doc) = &mut self.doc else { return };
        let path = doc.path.clone();
        // Our own save raises file events too: recognise it by the bytes.
        if let Ok(bytes) = std::fs::read(&path)
            && doc.own_writes.contains(&hash(&bytes))
        {
            return;
        }
        if self.has_unsaved_edits() {
            self.enter_conflict();
            return;
        }
        self.open(&path, false);
    }

    fn has_unsaved_edits(&self) -> bool {
        self.doc
            .as_ref()
            .is_some_and(|doc| doc.document.is_dirty() || doc.save_at.is_some() || self.editor.is_busy(&doc.document))
    }

    /// The file changed on disk under unsaved edits: pause autosave until the user picks a side.
    /// The banner is drawn from this state, so other notices can't hide it.
    fn enter_conflict(&mut self) {
        if let Some(doc) = &mut self.doc {
            doc.conflict = true;
            doc.save_at = None;
        }
    }

    /// Notices edits and writes them to the file shortly after the last one, once no gesture or
    /// text editor is open. Returns whether it is waiting to save (so the frame loop wakes up).
    fn autosave(&mut self, ctx: &Context) {
        let Some(doc) = &mut self.doc else { return };
        let now = Instant::now();
        if doc.document.revision() != doc.seen_revision {
            doc.seen_revision = doc.document.revision();
            doc.save_at = Some(now + AUTOSAVE_DEBOUNCE);
        }
        if doc.conflict {
            doc.save_at = None;
            return;
        }
        let Some(due) = doc.save_at else { return };
        if now < due {
            ctx.request_repaint_after(due - now);
        } else if self.editor.is_busy(&doc.document) {
            ctx.request_repaint_after(AUTOSAVE_DEBOUNCE / 3);
        } else {
            self.save_now();
        }
    }

    /// Writes the document if it has unsaved edits. Atomic; remembers the bytes written.
    /// During a conflict the file on disk is someone else's, so the edits go to a copy next to it.
    fn save_now(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.save_at = None;
        if !doc.document.is_dirty() {
            return;
        }
        if doc.conflict {
            if doc.copied_revision == Some(doc.document.revision()) {
                return;
            }
            doc.copied_revision = Some(doc.document.revision());
            let copy = conflict_copy_path(&doc.path);
            let result = doc.document.to_bytes().map_err(|e| e.to_string()).and_then(|bytes| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&copy)
                    .and_then(|mut f| std::io::Write::write_all(&mut f, &bytes))
                    .map_err(|e| e.to_string())
            });
            match result {
                Ok(()) => self.notify(format!("Your edits were saved to {}", file_name(&copy)), false),
                Err(e) => self.notify(format!("Couldn't save your edits to {}: {e}", file_name(&copy)), true),
            }
            return;
        }
        match doc.document.save(&doc.path) {
            Ok(bytes) => {
                doc.own_writes.push_back(hash(&bytes));
                while doc.own_writes.len() > OWN_WRITES_KEPT {
                    doc.own_writes.pop_front();
                }
            }
            Err(e) => {
                let name = file_name(&doc.path);
                self.notify(format!("Couldn't save {name}: {e}"), true);
            }
        }
    }

    /// Conflict resolved in favour of our edits: overwrite the outside version.
    fn keep_mine(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.conflict = false;
        self.save_now();
    }

    /// Conflict resolved in favour of the file on disk: drop our unsaved edits and reload.
    fn load_theirs(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.conflict = false;
        doc.save_at = None;
        let path = doc.path.clone();
        self.load(&path, false, true);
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
        if let Some(frame) = settled_frame(&info, ctx.content_rect().size())
            && self.config.window != Some(frame)
        {
            self.config.window = Some(frame);
            self.window_dirty_since = Some(Instant::now());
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
        let conflict = self
            .doc
            .as_ref()
            .filter(|d| d.conflict)
            .map(|d| format!("{} changed on disk while you were editing. Autosave is paused.", file_name(&d.path)));
        if self.notice.is_none() && conflict.is_none() {
            return;
        }
        let banner = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
            Frame::new()
                .fill(palette.content)
                .stroke(Stroke::new(1.0_f32, palette.separator))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_max_width((ctx.content_rect().width() - 48.0).max(100.0));
                    ui.horizontal(|ui| add(ui));
                });
        };
        let (mut keep, mut theirs) = (false, false);
        egui::Area::new(Id::new("notice"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(12.0, -12.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if let Some(text) = &conflict {
                    banner(ui, &mut |ui| {
                        ui.label(RichText::new(text).color(palette.text).size(12.5));
                        keep = ui.button("Keep mine").on_hover_text("Overwrite the file with your edits").clicked();
                        theirs = ui
                            .button("Load theirs")
                            .on_hover_text("Discard your unsaved edits and load the file")
                            .clicked();
                    });
                }
                if let Some(notice) = &self.notice {
                    let color = if notice.error { palette.error } else { palette.text };
                    banner(ui, &mut |ui| {
                        ui.label(RichText::new(&notice.text).color(color).size(12.5));
                    });
                }
            });
        if keep {
            self.keep_mine();
        } else if theirs {
            self.load_theirs();
        }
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

/// The window's frame, if it's in a state worth coming back to. Only a focused, normal window
/// counts: before the window manager has configured a new window it reports a placeholder
/// size, and zoomed, minimized or full-screen windows aren't the size to restore. `content` is
/// the size egui lays out in, used where the platform (Wayland) doesn't give the window rect.
fn settled_frame(info: &egui::ViewportInfo, content: egui::Vec2) -> Option<WindowFrame> {
    let normal = info.focused == Some(true)
        && info.minimized != Some(true)
        && info.fullscreen != Some(true)
        && info.maximized != Some(true);
    if !normal {
        return None;
    }
    let size = info.inner_rect.map_or(content, |r| r.size());
    Some(WindowFrame {
        size: [size.x.round(), size.y.round()],
        position: info.outer_rect.map(|r| [r.min.x.round(), r.min.y.round()]),
    })
}

fn export_file(scene: &Scene, target: &Path) -> Result<(), String> {
    let opts = ExportOptions { scale: EXPORT_SCALE, ..ExportOptions::default() };
    if target.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        std::fs::write(target, excalidraw_render::render_to_svg(scene, &opts)).map_err(|e| e.to_string())
    } else {
        let pixmap = excalidraw_render::render_to_pixmap(scene, &opts).ok_or("the drawing is empty")?;
        pixmap.save_png(target).map_err(|e| e.to_string())
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw_input: &mut egui::RawInput) {
        if let Some(autopilot) = &mut self.autopilot {
            autopilot.feed(ctx, &self.canvas.view, raw_input, &mut self.canvas.render_ms);
        }
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let started = Instant::now();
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
        CentralPanel::default().frame(frame).show(ctx, |ui| match &mut self.doc {
            Some(doc) => self.canvas.show(ui, &mut doc.document, &mut self.editor, doc.generation),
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

        let mut bar = crate::style_bar::Output::default();
        if let Some(doc) = &mut self.doc {
            // The toolbar floats on the drawing, which renders in Excalidraw's light theme whatever the
            // system appearance, so it uses the light theme too.
            let colors = toolbar::Colors::new(false);
            let hint = tool::hint(&self.editor.hint_context(&doc.document));
            let out = self.toolbar.show(ctx, &colors, self.editor.tool, self.editor.tool_lock, hint.as_deref());
            if let Some(tool) = out.picked {
                self.editor.set_tool(&mut doc.document, tool);
            }
            if out.toggle_lock {
                self.editor.tool_lock = !self.editor.tool_lock;
            }
            let editing = self.editor.editing_text_id().map(str::to_string);
            let zoom = self.canvas.view.zoom;
            bar = self.style_bar.show(
                ctx,
                &colors,
                &mut doc.document,
                self.editor.tool,
                editing.as_deref(),
                zoom,
                &mut self.config.style,
            );
            if bar.zoom_in {
                self.canvas.zoom_by(ZOOM_STEP);
            }
            if bar.zoom_out {
                self.canvas.zoom_by(1.0 / ZOOM_STEP);
            }
            if bar.zoom_reset {
                self.canvas.actual_size();
            }
        }
        if bar.open {
            self.run(ctx, Command::Open);
        }
        if bar.recent {
            self.run(ctx, Command::QuickOpen);
        }
        if bar.export {
            self.run(ctx, Command::Export);
        }
        if bar.style_changed {
            self.config.save();
        }
        self.autosave(ctx);
        self.show_notice(ctx, &palette);
        self.show_drop_hint(ctx, &palette);
        self.update_title(ctx);
        self.track_window(ctx);
        if let Some(autopilot) = &mut self.autopilot {
            autopilot.cpu_ms.push(started.elapsed().as_secs_f32() * 1000.0);
        }
    }

    fn on_exit(&mut self) {
        if let Some(doc) = &mut self.doc {
            // Text still being typed counts.
            self.editor.finish_text(&mut doc.document);
        }
        self.save_now();
        self.config.save();
    }
}

/// `drawing.excalidraw` -> `drawing (my edits).excalidraw` (also for `.excalidraw.md`), numbered
/// if that exists, so a conflict never overwrites anything.
fn conflict_copy_path(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match name.find(".excalidraw") {
        Some(i) => name.split_at(i),
        None => (name.as_str(), ""),
    };
    (1..)
        .map(|n| {
            let suffix = if n == 1 { " (my edits)".to_string() } else { format!(" (my edits {n})") };
            path.with_file_name(format!("{stem}{suffix}{ext}"))
        })
        .find(|p| !p.exists())
        .expect("a free name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::TempDir;

    const DRAWING: &str = r##"{"elements":[{"id":"a","type":"rectangle","x":0,"y":0,"width":100,"height":50,
        "strokeColor":"#000000","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
        "roughness":0,"opacity":100,"angle":0,"seed":1}],"appState":{"viewBackgroundColor":"#ffffff"}}"##;

    fn app_with(files: Vec<PathBuf>) -> App {
        App::new(&Context::default(), Config::default(), Recents::default(), files)
    }

    /// Runs the app's event handling until `done` or five seconds pass.
    fn pump(app: &mut App, done: impl Fn(&App) -> bool) {
        pump_for(app, Duration::from_secs(5), done);
    }

    fn pump_for(app: &mut App, limit: Duration, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !done(app) && start.elapsed() < limit {
            app.handle_events();
            app.reload_when_due(&Context::default());
            app.autosave(&Context::default());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn scene_id(app: &App) -> u64 {
        app.doc.as_ref().map_or(0, |d| d.generation)
    }

    #[test]
    fn only_a_focused_normal_window_is_remembered() {
        let content = vec2(900.4, 700.0);
        let mut info = egui::ViewportInfo::default();
        assert_eq!(settled_frame(&info, content), None, "not focused yet: a placeholder size");

        info.focused = Some(true);
        // Wayland: no window rect, so the laid-out size stands in and the position is unknown.
        assert_eq!(settled_frame(&info, content), Some(WindowFrame { size: [900.0, 700.0], position: None }));

        info.inner_rect = Some(egui::Rect::from_min_size(egui::pos2(60.0, 80.0), vec2(1000.0, 640.0)));
        info.outer_rect = Some(egui::Rect::from_min_size(egui::pos2(60.0, 52.0), vec2(1000.0, 668.0)));
        assert_eq!(
            settled_frame(&info, content),
            Some(WindowFrame { size: [1000.0, 640.0], position: Some([60.0, 52.0]) }),
            "the content size and the window's top-left corner"
        );

        for set in [
            (|i: &mut egui::ViewportInfo| i.maximized = Some(true)) as fn(&mut egui::ViewportInfo),
            |i| i.fullscreen = Some(true),
            |i| i.minimized = Some(true),
        ] {
            let mut odd = info.clone();
            set(&mut odd);
            assert_eq!(settled_frame(&odd, content), None);
        }
    }

    fn drop_files(app: &mut App, paths: Vec<PathBuf>) {
        let ctx = Context::default();
        let dropped_files =
            paths.into_iter().map(|p| egui::DroppedFile { path: Some(p), ..Default::default() }).collect();
        let raw = egui::RawInput { dropped_files, ..Default::default() };
        let _ = ctx.run(raw, |ctx| app.handle_drops(ctx));
    }

    #[test]
    fn dropping_a_drawing_opens_it_and_other_files_are_refused() {
        let dir = TempDir::new("drop");
        let drawing = dir.0.join("dropped.excalidraw");
        std::fs::write(&drawing, DRAWING).unwrap();
        let photo = dir.0.join("photo.png");
        std::fs::write(&photo, "png").unwrap();
        let mut app = app_with(vec![]);

        drop_files(&mut app, vec![photo.clone()]);
        let notice = app.notice.as_ref().expect("told why");
        assert!(notice.error && notice.text == "photo.png isn't an Excalidraw file", "{}", notice.text);
        assert!(app.loading.is_none());

        // The drawing is found among other files dropped with it.
        drop_files(&mut app, vec![photo, drawing]);
        pump(&mut app, |a| a.doc.is_some());
        assert_eq!(app.doc.as_ref().map(|d| file_name(&d.path)).as_deref(), Some("dropped.excalidraw"));
        assert!(app.notice.is_none());
    }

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

    #[test]
    fn opening_a_file_shows_it_and_remembers_it() {
        let dir = TempDir::new("open");
        let path = dir.0.join("one.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut app = app_with(vec![path.clone()]);
        pump(&mut app, |a| a.doc.is_some());
        let doc = app.doc.as_ref().expect("loaded");
        assert_eq!(doc.path, std::fs::canonicalize(&path).unwrap());
        assert_eq!(doc.document.elements().len(), 1);
        assert_eq!(app.recents.entries().len(), 1);
        assert_eq!(app.recents.entries()[0].path, doc.path);
        assert!(app.notice.is_none());
    }

    #[test]
    fn a_file_that_fails_to_open_leaves_the_current_drawing_and_says_why() {
        let dir = TempDir::new("open-bad");
        let good = dir.0.join("good.excalidraw");
        std::fs::write(&good, DRAWING).unwrap();
        let mut app = app_with(vec![good.clone()]);
        pump(&mut app, |a| a.doc.is_some());

        let bad = dir.0.join("bad.excalidraw");
        std::fs::write(&bad, "not json").unwrap();
        app.open(&bad, true);
        pump(&mut app, |a| a.notice.is_some());
        assert_eq!(app.doc.as_ref().unwrap().path, std::fs::canonicalize(&good).unwrap());
        let notice = app.notice.as_ref().unwrap();
        assert!(notice.error && notice.text.contains("bad.excalidraw"), "{}", notice.text);
        assert_eq!(app.recents.entries().len(), 1, "a failed open isn't remembered");
    }

    #[test]
    fn reload_keeps_the_last_good_scene_on_a_parse_error_and_recovers() {
        let dir = TempDir::new("reload");
        let path = dir.0.join("live.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut app = app_with(vec![path.clone()]);
        pump(&mut app, |a| a.doc.is_some());
        let first = scene_id(&app);
        let view = app.canvas.view;

        std::fs::write(&path, "{ \"elements\": [").unwrap();
        app.open(&path, false);
        pump(&mut app, |a| a.notice.is_some());
        assert_eq!(scene_id(&app), first, "the good scene is kept");
        assert_eq!(app.doc.as_ref().unwrap().document.elements().len(), 1);
        assert!(app.notice.as_ref().unwrap().text.starts_with("Couldn't reload"));

        std::fs::write(&path, DRAWING.replace("\"x\":0", "\"x\":500")).unwrap();
        app.open(&path, false);
        pump(&mut app, |a| scene_id(a) != first);
        assert!(scene_id(&app) > first);
        assert!(app.notice.is_none(), "a good load clears the error");
        assert_eq!(app.canvas.view, view, "reloading keeps the view");
        assert_eq!(app.recents.entries().len(), 1, "a reload isn't a new visit");
    }

    #[test]
    fn editing_the_file_reloads_it_by_itself_after_a_debounce() {
        let dir = TempDir::new("watch");
        let path = dir.0.join("watched.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut app = app_with(vec![path.clone()]);
        pump(&mut app, |a| a.doc.is_some());
        assert!(app.watcher.is_some());
        let first = scene_id(&app);

        // Editors save by writing a temporary file and renaming it over the original.
        let temp = dir.0.join(".watched.excalidraw.swp");
        std::fs::write(&temp, DRAWING.replace("\"x\":0", "\"x\":900")).unwrap();
        std::fs::rename(&temp, &path).unwrap();
        pump(&mut app, |a| scene_id(a) != first);
        assert!(scene_id(&app) > first, "the change was picked up");
        assert_eq!(app.doc.as_ref().unwrap().document.elements()[0].x, 900.0);

        // Reading the file doesn't count as a change, so nothing keeps reloading.
        let settled = scene_id(&app);
        pump_for(&mut app, Duration::from_millis(700), |_| false);
        assert_eq!(scene_id(&app), settled);
    }

    #[test]
    fn choosing_an_export_target_writes_the_file_and_says_so() {
        let dir = TempDir::new("export-event");
        let path = dir.0.join("drawing.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut app = app_with(vec![path]);
        pump(&mut app, |a| a.doc.is_some());

        // No extension: PNG is the default.
        app.events_tx.send(Event::ExportTo(dir.0.join("shot"))).unwrap();
        pump(&mut app, |a| a.notice.is_some());
        assert_eq!(app.notice.as_ref().map(|n| (n.error, n.text.as_str())), Some((false, "Exported shot.png")));
        assert!(tiny_skia::Pixmap::load_png(dir.0.join("shot.png")).is_ok());
    }

    #[test]
    fn exports_png_and_svg_by_extension() {
        let dir = TempDir::new("export");
        let scene = excalidraw_render::load_str(DRAWING).unwrap();
        let png = dir.0.join("out.png");
        export_file(&scene, &png).unwrap();
        let pixmap = tiny_skia::Pixmap::load_png(&png).unwrap();
        // 100 x 50 plus the default padding, at 2x.
        assert_eq!((pixmap.width(), pixmap.height()), ((100 + 2 * 10) * 2, (50 + 2 * 10) * 2));

        let svg = dir.0.join("out.SVG");
        export_file(&scene, &svg).unwrap();
        assert!(std::fs::read_to_string(&svg).unwrap().contains("<svg"));

        let empty = excalidraw_render::load_str(r#"{"elements":[]}"#).unwrap();
        assert!(export_file(&empty, &dir.0.join("empty.png")).is_err());
    }

    /// Opens a one-rectangle drawing in an app and returns the app and its path.
    fn open_drawing(name: &str) -> (App, crate::config::tests::TempDir, PathBuf) {
        let dir = TempDir::new(name);
        let path = dir.0.join("edit.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut app = app_with(vec![path.clone()]);
        pump(&mut app, |a| a.doc.is_some());
        (app, dir, path)
    }

    fn nudge(app: &mut App, dx: f64) {
        let doc = &mut app.doc.as_mut().unwrap().document;
        app.editor.command(doc, crate::editor::Command::SelectAll);
        app.editor.command(doc, crate::editor::Command::Nudge { dx, dy: 0.0 });
    }

    fn file_x(path: &Path) -> f64 {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        json["elements"][0]["x"].as_f64().unwrap()
    }

    #[test]
    fn an_edit_is_saved_to_the_file_after_the_debounce() {
        let (mut app, _dir, path) = open_drawing("autosave");
        nudge(&mut app, 5.0);
        assert!(app.doc.as_ref().unwrap().document.is_dirty());
        assert_eq!(file_x(&path), 0.0, "nothing is written right away");
        pump(&mut app, |a| !a.doc.as_ref().unwrap().document.is_dirty());
        assert_eq!(file_x(&path), 5.0, "the file reflects the edit");
        // The drawing's other content survived the write.
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("viewBackgroundColor"), "{text}");
    }

    #[test]
    fn our_own_write_is_not_reloaded_but_an_outside_edit_is() {
        let (mut app, dir, path) = open_drawing("own-write");
        let generation = scene_id(&app);
        nudge(&mut app, 7.0);
        pump(&mut app, |a| !a.doc.as_ref().unwrap().document.is_dirty());
        // The file watcher reports our write (and for a while after); nothing reloads.
        app.events_tx.send(Event::FileChanged).unwrap();
        pump_for(&mut app, Duration::from_millis(600), |_| false);
        assert_eq!(scene_id(&app), generation, "our own write is ignored");
        // Undo history survives our own save.
        let doc = &mut app.doc.as_mut().unwrap().document;
        app.editor.command(doc, crate::editor::Command::Undo);
        assert_eq!(doc.elements()[0].x, 0.0);

        // An edit from outside is picked up once there is nothing pending.
        pump(&mut app, |a| !a.doc.as_ref().unwrap().document.is_dirty());
        let temp = dir.0.join(".edit.swp");
        std::fs::write(&temp, DRAWING.replace("\"x\":0", "\"x\":321")).unwrap();
        std::fs::rename(&temp, &path).unwrap();
        pump(&mut app, |a| scene_id(a) != generation);
        assert_eq!(app.doc.as_ref().unwrap().document.elements()[0].x, 321.0);
    }

    /// Opens a drawing, makes an unsaved edit, and has the file change on disk underneath it.
    fn conflicted(name: &str) -> (App, TempDir, PathBuf, u64) {
        let (mut app, dir, path) = open_drawing(name);
        let generation = scene_id(&app);
        nudge(&mut app, 3.0);
        app.autosave(&Context::default());
        assert!(app.doc.as_ref().unwrap().save_at.is_some(), "a save is pending");
        std::fs::write(&path, DRAWING.replace("\"x\":0", "\"x\":500")).unwrap();
        app.reload_at = Some(Instant::now());
        app.reload_when_due(&Context::default());
        (app, dir, path, generation)
    }

    #[test]
    fn an_outside_edit_under_unsaved_changes_pauses_autosave() {
        let (mut app, _dir, path, generation) = conflicted("conflict");
        assert_eq!(scene_id(&app), generation, "no reload");
        assert_eq!(app.doc.as_ref().unwrap().document.elements()[0].x, 3.0);
        assert!(app.doc.as_ref().unwrap().conflict, "the conflict banner shows");
        // Further edits don't overwrite the outside version.
        nudge(&mut app, 1.0);
        app.autosave(&Context::default());
        assert!(app.doc.as_ref().unwrap().save_at.is_none(), "autosave is paused");
        assert_eq!(file_x(&path), 500.0);
    }

    #[test]
    fn a_reload_that_lands_after_a_new_edit_keeps_the_edit() {
        let (mut app, _dir, path) = open_drawing("late-reload");
        std::fs::write(&path, DRAWING.replace("\"x\":0", "\"x\":500")).unwrap();
        app.open(&path, false); // the watcher saw the doc clean and started a reload...
        nudge(&mut app, 3.0); // ...and the user edits before it finishes
        pump(&mut app, |a| a.loading.is_none());
        let doc = app.doc.as_ref().unwrap();
        assert_eq!(doc.document.elements()[0].x, 3.0, "the edit survives");
        assert!(doc.conflict, "and the user gets to choose");
    }

    #[test]
    fn keep_mine_overwrites_the_outside_version() {
        let (mut app, _dir, path, _) = conflicted("keep-mine");
        app.keep_mine();
        assert_eq!(file_x(&path), 3.0);
        assert!(!app.doc.as_ref().unwrap().conflict);
    }

    #[test]
    fn load_theirs_discards_our_edits() {
        let (mut app, _dir, path, generation) = conflicted("load-theirs");
        app.load_theirs();
        pump(&mut app, |a| scene_id(a) != generation);
        assert_eq!(app.doc.as_ref().unwrap().document.elements()[0].x, 500.0);
        assert_eq!(file_x(&path), 500.0);
    }

    #[test]
    fn quitting_during_a_conflict_saves_our_edits_to_a_copy() {
        let (mut app, _dir, path, _) = conflicted("quit-conflict");
        app.save_now();
        assert_eq!(file_x(&path), 500.0, "the outside version is untouched");
        let copy = path.with_file_name("edit (my edits).excalidraw");
        assert_eq!(file_x(&copy), 3.0);
        app.save_now(); // e.g. Cmd+W, then on_exit
        assert!(!path.with_file_name("edit (my edits 2).excalidraw").exists(), "the copy is written once");
        assert_eq!(conflict_copy_path(&path), path.with_file_name("edit (my edits 2).excalidraw"));
        let md = Path::new("/n/a.excalidraw.md");
        assert_eq!(conflict_copy_path(md), Path::new("/n/a (my edits).excalidraw.md"));
    }

    #[test]
    fn closing_saves_pending_edits_at_once() {
        let (mut app, _dir, path) = open_drawing("save-on-close");
        nudge(&mut app, 9.0);
        app.save_now();
        assert_eq!(file_x(&path), 9.0);
        assert!(!app.doc.as_ref().unwrap().document.is_dirty());
    }

    #[test]
    fn an_edit_is_not_saved_in_the_middle_of_a_gesture() {
        let (mut app, _dir, path) = open_drawing("busy");
        let doc = &mut app.doc.as_mut().unwrap().document;
        // Pressed on the rectangle's stroke and dragging: the move isn't committed yet.
        app.editor.pointer_down(
            doc,
            excalidraw_edit::Point::new(0.0, 25.0),
            excalidraw_edit::Modifiers::default(),
            1.0,
        );
        app.editor.pointer_drag(
            doc,
            excalidraw_edit::Point::new(40.0, 25.0),
            excalidraw_edit::Modifiers::default(),
            None,
        );
        app.autosave(&Context::default());
        app.doc.as_mut().unwrap().save_at = Some(Instant::now());
        app.autosave(&Context::default());
        assert_eq!(file_x(&path), 0.0, "still dragging: not written");
        let doc = &mut app.doc.as_mut().unwrap().document;
        app.editor.pointer_up(doc, excalidraw_edit::Point::new(40.0, 25.0), excalidraw_edit::Modifiers::default(), 2.0);
        pump(&mut app, |a| !a.doc.as_ref().unwrap().document.is_dirty());
        assert_eq!(file_x(&path), 40.0);
    }
}
