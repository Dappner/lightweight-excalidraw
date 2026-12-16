//! The viewer: one window with a tab per open drawing, or the start screen when none is open.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, CentralPanel, Color32, Context, CornerRadius, FontId, Frame, IconData, Id, Order, RichText, Stroke,
    TopBottomPanel, ViewportBuilder, ViewportCommand, vec2,
};
use excalidraw_edit::{Document, ImagePlacement, ImageSource, Point};
use excalidraw_render::{ExportOptions, Scene};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::autopilot::Autopilot;
use crate::canvas::Canvas;
use crate::config::{Config, WindowFrame};
use crate::editor::Editor;
use crate::gallery::{self, Gallery};
use crate::image_input::{self, IMAGE_EXTENSIONS};
use crate::picker::{self, Picker};
use crate::recents::Recents;
use crate::style_bar::StyleBar;
use crate::tab_bar;
use crate::theme::{self, Palette};
use crate::tool::{self, Tool};
use crate::toolbar::Toolbar;
use crate::view::{View, ZOOM_STEP};

pub const APP_NAME: &str = "Lightweight Excalidraw";
const DEFAULT_SIZE: [f32; 2] = [1100.0, 800.0];
/// A burst of file events (an editor's save is several) reloads once, this long after the last.
const RELOAD_DEBOUNCE: Duration = Duration::from_millis(150);
/// The window frame is saved once it has stopped changing for this long.
const SAVE_WINDOW_AFTER: Duration = Duration::from_millis(500);
const NOTICE_LIFETIME: Duration = Duration::from_secs(4);
/// An edit is written to the file this long after the last change (and the pointer is up).
const AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(300);
/// A save that failed is tried again this long after.
const SAVE_RETRY: Duration = Duration::from_secs(3);
/// PNG exports are drawn at this many pixels per scene unit.
const EXPORT_SCALE: f32 = 2.0;
/// What the New Drawing dialog suggests.
const NEW_FILE_NAME: &str = "Untitled.excalidraw";

/// What the shortcuts and the menu bar can ask for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    NewDrawing,
    /// Writes the drawing now; a draft is named and saved somewhere first (Save As).
    Save,
    SaveAs,
    Settings,
    /// Opens Settings and checks for a new version there (the macOS menu's Check for Updates…).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CheckForUpdates,
    /// Installs the downloaded version and relaunches, once every tab is saved.
    InstallUpdate,
    Open,
    /// The recent files palette.
    QuickOpen,
    /// Cmd+K: Excalidraw's link editor for the one selected element (`actionLink`); with no
    /// element it applies to, the recent files palette.
    LinkOrQuickOpen,
    Reload,
    Export,
    ZoomIn,
    ZoomOut,
    Fit,
    /// Shows the tab at this index; past the end shows the last one (⌘9).
    ShowTab(usize),
    NextTab,
    PreviousTab,
    /// Closes the active tab, or the window when no tab is open.
    CloseTab,
    CloseWindow,
    Quit,
}

/// The shortcuts egui handles itself. On macOS the menu bar owns them.
#[cfg(not(target_os = "macos"))]
const SHORTCUTS: &[(Command, egui::KeyboardShortcut)] = {
    use egui::{Key, KeyboardShortcut as Shortcut, Modifiers};
    const CMD: Modifiers = Modifiers::COMMAND;
    const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
    &[
        (Command::NewDrawing, Shortcut::new(CMD, Key::N)),
        (Command::SaveAs, Shortcut::new(CMD_SHIFT, Key::S)),
        (Command::Save, Shortcut::new(CMD, Key::S)),
        (Command::Settings, Shortcut::new(CMD, Key::Comma)),
        (Command::Open, Shortcut::new(CMD, Key::O)),
        (Command::LinkOrQuickOpen, Shortcut::new(CMD, Key::K)),
        (Command::Reload, Shortcut::new(CMD, Key::R)),
        (Command::Export, Shortcut::new(CMD_SHIFT, Key::E)),
        (Command::ZoomIn, Shortcut::new(CMD, Key::Equals)),
        (Command::ZoomIn, Shortcut::new(CMD, Key::Plus)),
        (Command::ZoomOut, Shortcut::new(CMD, Key::Minus)),
        (Command::Fit, Shortcut::new(CMD, Key::Num0)),
        (Command::ShowTab(0), Shortcut::new(CMD, Key::Num1)),
        (Command::ShowTab(1), Shortcut::new(CMD, Key::Num2)),
        (Command::ShowTab(2), Shortcut::new(CMD, Key::Num3)),
        (Command::ShowTab(3), Shortcut::new(CMD, Key::Num4)),
        (Command::ShowTab(4), Shortcut::new(CMD, Key::Num5)),
        (Command::ShowTab(5), Shortcut::new(CMD, Key::Num6)),
        (Command::ShowTab(6), Shortcut::new(CMD, Key::Num7)),
        (Command::ShowTab(7), Shortcut::new(CMD, Key::Num8)),
        (Command::ShowTab(usize::MAX), Shortcut::new(CMD, Key::Num9)),
        (Command::NextTab, Shortcut::new(CMD, Key::PageDown)),
        (Command::PreviousTab, Shortcut::new(CMD, Key::PageUp)),
        (Command::CloseWindow, Shortcut::new(CMD_SHIFT, Key::W)),
        (Command::CloseTab, Shortcut::new(CMD, Key::W)),
        (Command::Quit, Shortcut::new(CMD, Key::Q)),
    ]
};

/// How the Open and New shortcuts are written on this platform.
const SHORTCUT_HINTS: (&str, &str) = if cfg!(target_os = "macos") { ("⌘O", "⌘N") } else { ("Ctrl+O", "Ctrl+N") };

/// How every window is set up. On macOS the tab strip takes the title bar's place.
pub fn window_builder(frame: Option<WindowFrame>) -> ViewportBuilder {
    let mut builder = ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("lightweight-excalidraw")
        // An empty icon keeps the bundle's icon; otherwise eframe swaps in egui's logo.
        .with_icon(IconData::default())
        .with_inner_size(DEFAULT_SIZE)
        .with_min_inner_size(WindowFrame::MIN_SIZE)
        .with_drag_and_drop(true);
    if cfg!(target_os = "macos") {
        builder = builder.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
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

/// A file's name without `.excalidraw` or `.excalidraw.md`, for naming exports and tabs.
pub(crate) fn display_stem(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_lowercase();
    for suffix in [".excalidraw.md", ".excalidraw"] {
        if lower.ends_with(suffix) {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name)
}

/// Where the New Drawing dialog put the file, with `.excalidraw` added if it has neither
/// drawing extension (the dialog's filter isn't enforced everywhere).
fn new_drawing_path(chosen: PathBuf) -> PathBuf {
    if is_supported(&chosen) {
        return chosen;
    }
    let mut name = chosen.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| NEW_FILE_NAME.into());
    name.push(".excalidraw");
    chosen.with_file_name(name)
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// A drawing read from disk, with the hash of the bytes read (see [`Doc::on_disk`]).
type LoadResult = Result<(Box<Document>, u64), String>;

fn read_drawing(path: &Path) -> LoadResult {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let on_disk = hash(text.as_bytes());
    let document = Document::load_text(text).map_err(|e| e.to_string())?;
    Ok((Box::new(document), on_disk))
}

/// Where files were dropped, in the window: the pointer, if egui knows where it is. A drag from
/// another app sends the window no pointer events on macOS, so there AppKit is asked first.
fn drop_position(ctx: &Context) -> Option<egui::Pos2> {
    let hover = ctx.input(|i| i.pointer.hover_pos());
    #[cfg(target_os = "macos")]
    let hover = image_input::mouse_in_window().or(hover);
    hover
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `path` made absolute and canonical where possible, so a file is open in one tab only.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf())
}

enum Event {
    Loaded {
        id: u64,
        path: PathBuf,
        /// The document and the hash of the bytes it was read from.
        result: LoadResult,
    },
    /// A file chosen in the Open dialog.
    Picked(PathBuf),
    /// An image chosen with the toolbar's image tool, for tab `tab`.
    ImagePicked {
        tab: u64,
        path: PathBuf,
    },
    /// Where the Save As dialog said to put tab `tab`'s drawing.
    SaveAs {
        tab: u64,
        target: PathBuf,
    },
    /// The folder chosen for drafts in Settings.
    DraftsFolder(PathBuf),
    /// Where the Export dialog said to save the drawing it was opened for.
    ExportTo(PathBuf, Arc<Scene>),
    /// An open file (or its folder) changed on disk.
    FileChanged(PathBuf),
    Exported(Result<PathBuf, String>),
}

/// An open drawing: one tab.
struct Doc {
    /// Tells tabs apart; stays the same across reloads.
    tab: u64,
    path: PathBuf,
    document: Document,
    /// Tells documents apart (a reload is a new generation).
    generation: u64,
    /// The document revision last seen, to notice edits.
    seen_revision: u64,
    /// When the pending edits are written.
    save_at: Option<Instant>,
    /// Hash of the bytes the app last read from or wrote to the file: what it expects on disk.
    /// Anything else there is an outside change, which a save must not overwrite.
    on_disk: u64,
    /// The file changed on disk under unsaved edits. Autosave is paused until the user keeps
    /// their edits or loads the outside version, so neither is lost silently.
    conflict: bool,
    /// The revision last written to a "(my edits)" copy during a conflict, so it's written once.
    copied_revision: Option<u64>,
    /// The tool, selection, gesture and open text editor of this tab.
    editor: Editor,
    /// Where the view was left while the tab is in the background; `None` fits the drawing.
    view: Option<View>,
    /// Keeps the file watched; dropped (and so stopped) when the tab closes.
    _watcher: Option<RecommendedWatcher>,
    /// When to look at the file after it changed on disk.
    reload_at: Option<Instant>,
}

impl Doc {
    /// Edits not yet written to the file, including a gesture or text editor still open.
    fn has_unsaved_edits(&self) -> bool {
        self.document.is_dirty() || self.save_at.is_some() || self.editor.is_busy(&self.document)
    }

    /// Whether the file holds what the app last read or wrote. `None` if it can't be read.
    fn disk_is_ours(&self) -> Option<bool> {
        std::fs::read(&self.path).ok().map(|bytes| hash(&bytes) == self.on_disk)
    }
}

/// A load in flight. Only the newest one for a file counts.
struct Loading {
    id: u64,
    path: PathBuf,
    /// Opened on purpose, as opposed to reloaded after a change: shows it in a tab, counts as a visit.
    explicit: bool,
    /// Replace the open document even if it has unsaved edits (Load theirs, Reload).
    discard_edits: bool,
    /// The open tab's document revision when the load started, if the file is open.
    revision: Option<u64>,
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
    tabs: Vec<Doc>,
    /// Index of the active tab. Meaningless while there are no tabs.
    active: usize,
    /// The tab whose view the canvas holds.
    shown: Option<u64>,
    /// The tab strip's horizontal scroll.
    tab_scroll: f32,
    next_tab: u64,
    /// The ⌘K palette, while open.
    quick_open: Option<Picker>,
    /// The start screen.
    gallery: Gallery,
    /// The start screen showed last frame (it re-reads the files when it comes back).
    gallery_shown: bool,
    notice: Option<Notice>,
    events: Receiver<Event>,
    events_tx: Sender<Event>,
    next_load: u64,
    loading: Vec<Loading>,
    /// Loads that finished before an earlier explicit one, held so tabs open in the order asked.
    finished: Vec<(Loading, PathBuf, LoadResult)>,
    next_scene_id: u64,
    title: String,
    window_dirty_since: Option<Instant>,
    toolbar: Toolbar,
    style_bar: StyleBar,
    autopilot: Option<Autopilot>,
    settings_open: bool,
    /// While reopening last session's tabs: the one to show.
    restore_active: Option<PathBuf>,
    /// Drafts started for images dropped on the start screen, and the images to put in each once
    /// its tab is open.
    pending_images: Vec<(PathBuf, Vec<PathBuf>)>,
}

impl App {
    pub fn new(
        ctx: &Context,
        mut config: Config,
        recents: Recents,
        files: Vec<PathBuf>,
        gpu: Option<&egui_wgpu::RenderState>,
    ) -> Self {
        crate::ui::install_fonts(ctx);
        crate::ui::chrome::style_egui(ctx);
        let (events_tx, events) = channel();
        config.own_drafts.retain(|p| p.exists());
        let mut gallery = Gallery::new(ctx, &recents, crate::config::support_file("thumbnails"));
        gallery.drafts = config.drafts_dir().map(|d| canonical(&d));
        let rendering = config.settings.rendering;
        let mut app = Self {
            ctx: ctx.clone(),
            config,
            recents,
            canvas: Canvas::new(ctx, gpu, rendering),
            tabs: Vec::new(),
            active: 0,
            shown: None,
            tab_scroll: 0.0,
            next_tab: 0,
            quick_open: None,
            gallery,
            gallery_shown: false,
            notice: None,
            events,
            events_tx,
            next_load: 0,
            loading: Vec::new(),
            finished: Vec::new(),
            next_scene_id: 0,
            title: APP_NAME.to_string(),
            window_dirty_since: None,
            toolbar: Toolbar::default(),
            style_bar: StyleBar::default(),
            autopilot: Autopilot::from_env(),
            settings_open: false,
            restore_active: None,
            pending_images: Vec::new(),
        };
        ctx.set_theme(app.config.settings.appearance.theme());
        excalidraw_render::set_ellipse_hooks(app.config.settings.ellipse_hooks);
        if files.is_empty() && app.config.settings.reopen_tabs {
            let session = app.config.session.clone();
            for path in session.tabs.iter().filter(|p| p.exists()) {
                app.open(path, true);
            }
            app.restore_active = session.tabs.get(session.active).filter(|p| p.exists()).cloned();
        }
        for path in files {
            app.open(&path, true);
        }
        app
    }

    /// The tab shown, if any.
    fn doc(&self) -> Option<&Doc> {
        self.tabs.get(self.active)
    }

    fn doc_mut(&mut self) -> Option<&mut Doc> {
        self.tabs.get_mut(self.active)
    }

    fn tab_of(&self, path: &Path) -> Option<usize> {
        self.tabs.iter().position(|d| d.path == path)
    }

    /// Shows `path`: switches to its tab if it's open, otherwise loads it in the background into
    /// a new tab. `explicit`: the user chose it, so it counts as a visit; otherwise it's a reload
    /// of an open tab that keeps its view.
    fn open(&mut self, path: &Path, explicit: bool) {
        if explicit && let Some(i) = self.tab_of(&canonical(path)) {
            self.activate(i);
            self.recents.visit(&self.tabs[i].path, now_secs());
            self.gallery.refresh(&self.recents);
            self.quick_open = None;
            return;
        }
        self.load(path, explicit, false);
    }

    /// Loads `path` in the background, optionally replacing an open document that has unsaved
    /// edits.
    fn load(&mut self, path: &Path, explicit: bool, discard_edits: bool) {
        let path = canonical(path);
        self.next_load += 1;
        let id = self.next_load;
        self.loading.retain(|l| l.path != path);
        self.finished.retain(|(l, ..)| l.path != path);
        let revision = self.tabs.iter().find(|d| d.path == path).map(|d| d.document.revision());
        self.loading.push(Loading { id, path: path.clone(), explicit, discard_edits, revision });
        let (tx, ctx) = (self.events_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = read_drawing(&path);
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
                    let Some(i) = self.loading.iter().position(|l| l.id == id) else { continue };
                    let loading = self.loading.remove(i);
                    self.finished.push((loading, path, result));
                }
                Event::Picked(path) => self.open(&path, true),
                Event::ImagePicked { tab, path } => {
                    if let Some(i) = self.tabs.iter().position(|d| d.tab == tab) {
                        // `onImageAction({ insertOnCanvasDirectly: true })`: the middle of the view,
                        // not into a frame, then the selection tool with the image selected.
                        let at = self.view_centre(i);
                        if let Some(id) = self.insert_image_files(i, &[path], at, false) {
                            let doc = &mut self.tabs[i];
                            doc.editor.set_tool(&mut doc.document, Tool::Selection);
                            doc.document.set_selection(&[id]);
                        }
                    }
                }
                Event::SaveAs { tab, target } => self.save_as(tab, target),
                Event::DraftsFolder(path) => {
                    self.config.settings.drafts_folder = Some(path);
                    self.apply_settings(&self.ctx.clone());
                }
                Event::ExportTo(target, scene) => self.export_to(target, scene),
                Event::FileChanged(path) => {
                    if let Some(i) = self.tab_of(&path) {
                        self.tabs[i].reload_at = Some(Instant::now() + RELOAD_DEBOUNCE);
                    }
                }
                Event::Exported(Ok(path)) => self.notify(format!("Exported {}", file_name(&path)), false),
                Event::Exported(Err(e)) => self.notify(format!("Export failed: {e}"), true),
            }
        }
        self.finished.sort_by_key(|(l, ..)| l.id);
        while let Some((first, ..)) = self.finished.first() {
            if self.loading.iter().any(|l| l.explicit && l.id < first.id) {
                break;
            }
            let (loading, path, result) = self.finished.remove(0);
            self.loaded(path, result, loading);
        }
        // Reopened tabs: the one that was showing is shown again once it's back.
        if let Some(path) = self.restore_active.clone() {
            if let Some(i) = self.tab_of(&path) {
                self.activate(i);
            }
            if self.loading.is_empty() {
                self.restore_active = None;
            }
        }
    }

    fn loaded(&mut self, path: PathBuf, result: LoadResult, loading: Loading) {
        let explicit = loading.explicit;
        let pending = self.pending_images.iter().position(|(draft, _)| *draft == path);
        let pending_images = pending.map(|p| self.pending_images.remove(p).1);
        let (mut document, on_disk) = match result {
            Ok((document, on_disk)) => (*document, on_disk),
            Err(e) => {
                // Keep showing the last good scene (if any); the next good load clears this.
                let verb = if explicit { "open" } else { "reload" };
                return self.notify(format!("Couldn't {verb} {}: {e}", file_name(&path)), true);
            }
        };
        document.set_creation_style(self.config.style.clone());
        self.next_scene_id += 1;
        let generation = self.next_scene_id;
        let seen_revision = document.revision();
        match self.tab_of(&path) {
            // Opened again while open (two opens raced): show it, don't replace what's being edited.
            Some(i) if explicit && !loading.discard_edits => self.activate(i),
            Some(i) => {
                let doc = &mut self.tabs[i];
                // A reload that finishes after the user edited again (even if autosave already wrote
                // the edit) must not drop it: look at the file again instead.
                if !loading.discard_edits && Some(doc.document.revision()) != loading.revision {
                    if doc.has_unsaved_edits() {
                        doc.conflict = true;
                        doc.save_at = None;
                    } else {
                        doc.reload_at = Some(Instant::now());
                    }
                    return;
                }
                doc.document = document;
                doc.generation = generation;
                doc.seen_revision = seen_revision;
                doc.save_at = None;
                doc.on_disk = on_disk;
                doc.conflict = false;
                doc.copied_revision = None;
                doc.editor.reset_after_reload();
                if explicit {
                    self.activate(i);
                }
            }
            // The tab was closed while it reloaded.
            None if !explicit => return,
            None => {
                self.next_tab += 1;
                let watcher = self.watch(&path);
                self.tabs.push(Doc {
                    tab: self.next_tab,
                    path: path.clone(),
                    document,
                    generation,
                    seen_revision,
                    save_at: None,
                    on_disk,
                    conflict: false,
                    copied_revision: None,
                    editor: Editor::default(),
                    view: None,
                    _watcher: watcher,
                    reload_at: None,
                });
                self.activate(self.tabs.len() - 1);
            }
        }
        if self.notice.as_ref().is_some_and(|n| n.error) {
            self.notice = None;
        }
        // Images dropped on the start screen go into the draft made for them, as a drop into an
        // open drawing does (one undo step each). The new tab is fitted on its first frame, with
        // them in it.
        if let Some(images) = pending_images
            && let Some(i) = self.tab_of(&path)
        {
            self.insert_image_files(i, &images, Point::new(0.0, 0.0), false);
        }
        if explicit {
            self.recents.visit(&path, now_secs());
            self.gallery.refresh(&self.recents);
        }
        self.quick_open = None;
    }

    /// Shows tab `i`. The tab left behind finishes its text, writes its edits and keeps its view.
    fn activate(&mut self, i: usize) {
        let Some(id) = self.tabs.get(i).map(|d| d.tab) else { return };
        self.active = i;
        if self.shown == Some(id) {
            return;
        }
        if let Some(prev) = self.shown.and_then(|s| self.tabs.iter().position(|d| d.tab == s)) {
            self.leave(prev);
            // A tab opened and left before any frame was drawn still needs fitting.
            self.tabs[prev].view = self.canvas.settled_view();
        }
        self.shown = Some(id);
        self.canvas.switch_to(self.tabs[i].view.take());
    }

    /// A tab goes to the background or closes: a drag in progress is cancelled, text still being
    /// typed counts (and an empty new text is dropped, not saved), and its edits are written now.
    /// Returns whether everything is on disk.
    fn leave(&mut self, i: usize) -> bool {
        self.settle(i);
        self.save_now(i)
    }

    /// Cancels a drag in progress on tab `i` and finishes text still being typed.
    fn settle(&mut self, i: usize) {
        let doc = &mut self.tabs[i];
        if doc.editor.is_dragging() {
            doc.editor.cancel(&mut doc.document);
        }
        doc.editor.finish_text(&mut doc.document);
    }

    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if !self.leave(i) {
            // The notice says why; closing would lose the edits.
            return;
        }
        self.discard_if_empty_draft(i);
        let closed = self.tabs.remove(i);
        if self.shown == Some(closed.tab) {
            self.shown = None;
            self.canvas.forget_frames();
        }
        if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        if !self.tabs.is_empty() {
            self.activate(self.active);
        }
    }

    fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let doc = self.tabs.remove(from);
        self.tabs.insert(to, doc);
        self.active = tab_bar::active_after_move(self.active, from, to);
    }

    /// Starts a drawing at once, as a draft in the drafts folder (autosaved like any file); Save
    /// names it and moves it somewhere else. The draft's path, once it is written and opening.
    fn new_draft(&mut self) -> Option<PathBuf> {
        let Some(dir) = self.config.drafts_dir() else {
            self.notify("Couldn't find a folder for drafts".into(), true);
            return None;
        };
        let path = (1..)
            .map(|n| {
                dir.join(if n == 1 { "Untitled.excalidraw".to_string() } else { format!("Untitled {n}.excalidraw") })
            })
            .find(|p| !p.exists())
            .expect("a free name");
        let result = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|()| Document::new().to_bytes().map_err(|e| e.to_string()))
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                let path = canonical(&path);
                self.config.own_drafts.push(path.clone());
                self.config.save();
                self.open(&path, true);
                Some(path)
            }
            Err(e) => {
                self.notify(format!("Couldn't start a drawing in {}: {e}", dir.display()), true);
                None
            }
        }
    }

    /// Whether `path` is in the drafts folder: Save names it first, and dialogs start elsewhere.
    /// Not proof the app made it (see [`Self::is_own_draft`]).
    fn is_draft(&self, path: &Path) -> bool {
        self.config.drafts_dir().is_some_and(|dir| path.starts_with(canonical(&dir)))
    }

    /// Whether tab `i`'s file is a draft New Drawing made and still holds only what the app last
    /// read or wrote, so removing it can't lose anything of anyone else's.
    fn is_own_draft(&self, i: usize) -> bool {
        let doc = &self.tabs[i];
        self.config.own_drafts.contains(&doc.path) && doc.disk_is_ours() == Some(true)
    }

    fn forget_own_draft(&mut self, path: &Path) {
        let before = self.config.own_drafts.len();
        self.config.own_drafts.retain(|p| p != path);
        if self.config.own_drafts.len() != before {
            self.config.save();
        }
    }

    /// A draft closed with nothing drawn in it isn't worth keeping.
    fn discard_if_empty_draft(&mut self, i: usize) {
        let doc = &self.tabs[i];
        if doc.document.elements().iter().any(|e| !e.is_deleted) || !self.is_own_draft(i) {
            return;
        }
        let path = doc.path.clone();
        let _ = std::fs::remove_file(&path);
        self.forget_own_draft(&path);
        self.recents.remove(&path);
        self.gallery.refresh(&self.recents);
    }

    /// Asks where to save the active drawing; the answer comes back as [`Event::SaveAs`].
    fn ask_save_as(&mut self) {
        let Some(doc) = self.doc() else { return };
        let tab = doc.tab;
        let name = format!("{}{}", display_stem(&doc.path), drawing_extension(&doc.path));
        // A draft's folder is the app's own; start where real drawings live.
        let start = if self.is_draft(&doc.path) {
            let drafts = self.config.drafts_dir().map(|d| canonical(&d));
            self.recents
                .entries()
                .iter()
                .filter_map(|e| e.path.parent())
                .find(|dir| drafts.as_deref() != Some(*dir) && dir.is_dir())
                .map(Path::to_path_buf)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents")))
        } else {
            self.dialog_folder()
        };
        self.ask_for_file(
            move || {
                let dialog = rfd::FileDialog::new()
                    .set_title("Save Drawing")
                    .set_file_name(name)
                    .add_filter("Excalidraw drawing", &["excalidraw"]);
                start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).save_file()
            },
            move |target| Event::SaveAs { tab, target },
        );
    }

    /// Writes tab `tab`'s drawing, as the tab shows it, to `target` (the dialog already asked
    /// before replacing a file); the tab then edits the new file. A draft the app made moves
    /// there; any other file stays, with the latest edits written to it first, unless it changed
    /// on disk under them (a conflict), when it's left as the outside version.
    fn save_as(&mut self, tab: u64, target: PathBuf) {
        let target = new_drawing_path(target);
        let Some(i) = self.tabs.iter().position(|d| d.tab == tab) else { return };
        if canonical(&target) == self.tabs[i].path {
            self.leave(i);
            return;
        }
        self.settle(i);
        // Another tab showing the file being replaced would reload it as ours anyway.
        if let Some(j) = self.tab_of(&canonical(&target)) {
            self.close_tab(j);
        }
        let Some(i) = self.tabs.iter().position(|d| d.tab == tab) else { return };
        let from = self.tabs[i].path.clone();
        let own_draft = self.config.own_drafts.contains(&from);
        if !own_draft && !self.tabs[i].conflict {
            // Best effort: the edits are going to `target` anyway, and a failure here (or an
            // outside change found now) mustn't stop that.
            self.save(i, false);
        }
        let doc = &mut self.tabs[i];
        let bytes = match doc.document.save(&target) {
            Ok(bytes) => bytes,
            Err(e) => return self.notify(format!("Couldn't save {}: {e}", file_name(&target)), true),
        };
        let to = canonical(&target);
        if own_draft {
            // Only if it still holds what the app wrote; otherwise someone else's version stays.
            if self.is_own_draft(i) {
                let _ = std::fs::remove_file(&from);
                self.recents.rename(&from, &to);
            }
            self.forget_own_draft(&from);
        }
        self.recents.visit(&to, now_secs());
        let watcher = self.watch(&to);
        let doc = &mut self.tabs[i];
        doc.path = to.clone();
        doc._watcher = watcher;
        doc.on_disk = hash(&bytes);
        doc.seen_revision = doc.document.revision();
        doc.save_at = None;
        doc.reload_at = None;
        doc.conflict = false;
        doc.copied_revision = None;
        self.gallery.refresh(&self.recents);
        self.notify(format!("Saved as {}", file_name(&to)), false);
    }

    /// Copies the drawing next to itself as "name copy" and lists the copy first.
    fn duplicate(&mut self, path: &Path) {
        let copy = duplicate_path(path);
        match std::fs::copy(path, &copy) {
            Ok(_) => {
                self.recents.visit(&canonical(&copy), now_secs());
                self.gallery.refresh(&self.recents);
                self.notify(format!("Duplicated as {}", file_name(&copy)), false);
            }
            Err(e) => self.notify(format!("Couldn't duplicate {}: {e}", file_name(path)), true),
        }
    }

    /// Renames the file to `name`, keeping its drawing extension; an open tab follows it.
    fn rename(&mut self, from: &Path, name: &str) {
        let Some(to) = renamed_path(from, name) else {
            return self.notify(format!("\"{name}\" isn't a valid file name"), true);
        };
        if to == from {
            return;
        }
        // On a case-insensitive disk a change of case alone finds the file itself.
        if to.exists() && canonical(&to) != canonical(from) {
            return self.notify(format!("{} already exists", file_name(&to)), true);
        }
        if let Err(e) = std::fs::rename(from, &to) {
            return self.notify(format!("Couldn't rename {}: {e}", file_name(from)), true);
        }
        let to = canonical(&to);
        self.recents.rename(from, &to);
        // Still the app's draft, by another name. An open tab's expected bytes are unchanged.
        if let Some(own) = self.config.own_drafts.iter_mut().find(|p| p.as_path() == from) {
            *own = to.clone();
            self.config.save();
        }
        if let Some(i) = self.tab_of(from) {
            let watcher = self.watch(&to);
            let doc = &mut self.tabs[i];
            doc.path = to;
            doc._watcher = watcher;
        }
        self.gallery.refresh(&self.recents);
    }

    /// Watches `path`'s folder, since editors often save by replacing the file.
    fn watch(&self, path: &Path) -> Option<RecommendedWatcher> {
        let name = path.file_name()?.to_owned();
        let (tx, ctx, path_sent) = (self.events_tx.clone(), self.ctx.clone(), path.to_path_buf());
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // Reading the file raises access events; reacting to those would loop.
            let Ok(event) = event else { return };
            if matches!(event.kind, EventKind::Access(_)) || !event.paths.iter().any(|p| p.file_name() == Some(&name)) {
                return;
            }
            let _ = tx.send(Event::FileChanged(path_sent.clone()));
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

    /// The folder file dialogs start in: the open drawing's, else the last one opened's.
    fn dialog_folder(&self) -> Option<PathBuf> {
        self.doc()
            .map(|d| d.path.as_path())
            .or_else(|| self.recents.entries().first().map(|e| e.path.as_path()))
            .and_then(Path::parent)
            .filter(|dir| dir.is_dir())
            .map(Path::to_path_buf)
    }

    fn run(&mut self, ctx: &Context, command: Command) {
        match command {
            Command::NewDrawing => {
                self.new_draft();
            }
            Command::Save => match self.doc() {
                Some(doc) if self.is_draft(&doc.path) => self.ask_save_as(),
                Some(_) => {
                    let doc = &mut self.tabs[self.active];
                    doc.editor.finish_text(&mut doc.document);
                    self.save_now(self.active);
                }
                None => {}
            },
            Command::SaveAs => self.ask_save_as(),
            Command::Settings => self.settings_open = true,
            Command::CheckForUpdates => {
                self.settings_open = true;
                crate::updates::check();
            }
            Command::InstallUpdate => self.install_update(),
            Command::Open => {
                let start = self.dialog_folder();
                self.ask_for_file(
                    move || {
                        let dialog = rfd::FileDialog::new().add_filter("Excalidraw drawing", &["excalidraw", "md"]);
                        start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).pick_file()
                    },
                    Event::Picked,
                );
            }
            Command::LinkOrQuickOpen => {
                if let Some(doc) = self.tabs.get_mut(self.active)
                    && self.quick_open.is_none()
                {
                    // Already editing the link: Cmd+K does nothing (the field swallows it on
                    // excalidraw.com).
                    if doc.editor.is_editing_link() || doc.editor.open_link_editor(&mut doc.document) {
                        return;
                    }
                }
                self.run(ctx, Command::QuickOpen);
            }
            Command::QuickOpen => {
                self.quick_open = match self.quick_open {
                    Some(_) => None,
                    None => {
                        let mut picker = Picker::new(&self.recents);
                        picker.drafts = self.gallery.drafts.clone();
                        Some(picker)
                    }
                };
            }
            Command::Reload => {
                // Edits are written first (to a copy during a conflict), so the reload may replace
                // them; if they couldn't be, nothing is reloaded (the notice says why).
                if let Some(path) = self.doc().map(|d| d.path.clone())
                    && self.leave(self.active)
                {
                    self.load(&path, false, true);
                }
            }
            Command::Export => self.export(),
            Command::ZoomIn => self.canvas.zoom_by(ZOOM_STEP),
            Command::ZoomOut => self.canvas.zoom_by(1.0 / ZOOM_STEP),
            Command::Fit => self.canvas.fit(),
            Command::NextTab | Command::PreviousTab if !self.tabs.is_empty() => {
                let n = self.tabs.len();
                let step = if command == Command::NextTab { 1 } else { n - 1 };
                self.activate((self.active + step) % n);
            }
            Command::NextTab | Command::PreviousTab => {}
            // As in browsers: ⌘1–8 show that tab, ⌘9 the last one.
            Command::ShowTab(i) if !self.tabs.is_empty() => self.activate(i.min(self.tabs.len() - 1)),
            Command::ShowTab(_) => {}
            Command::CloseTab if !self.tabs.is_empty() => self.close_tab(self.active),
            // Saving happens when the close request comes back (see `handle_close_request`), the
            // same as for the window's close button.
            Command::CloseTab | Command::CloseWindow | Command::Quit => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                ctx.request_repaint();
            }
        }
    }

    /// Installs the downloaded update and relaunches, once every tab is written. A tab that can't be
    /// saved keeps the app open (its notice says why) and the update waits for the next quit.
    fn install_update(&mut self) {
        if !self.save_all() {
            return;
        }
        for i in (0..self.tabs.len()).rev() {
            self.discard_if_empty_draft(i);
        }
        self.config.save();
        crate::updates::install_now();
    }

    /// Finishes text being typed and writes every tab's edits. Returns whether all were written.
    fn save_all(&mut self) -> bool {
        let mut saved = true;
        for i in 0..self.tabs.len() {
            saved &= self.leave(i);
        }
        saved
    }

    /// The window is asked to close (its close button, Quit, ⌘⇧W): every tab is saved first, and
    /// the window stays open if something couldn't be (the notice says what).
    fn handle_close_request(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.save_all() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }

    /// Asks where to save; the answer comes back as [`Event::ExportTo`].
    fn export(&mut self) {
        let Some(doc) = self.doc() else { return };
        let (name, start) = (format!("{}.png", display_stem(&doc.path)), doc.path.parent().map(Path::to_path_buf));
        // The drawing as it is now: the answer may come back after a tab switch (off macOS).
        let scene = doc.document.snapshot();
        self.ask_for_file(
            move || {
                let dialog = rfd::FileDialog::new()
                    .set_file_name(name)
                    .add_filter("PNG image", &["png"])
                    .add_filter("SVG image", &["svg"]);
                start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).save_file()
            },
            move |target| Event::ExportTo(target, scene),
        );
    }

    /// Exports `scene` to `target`: SVG or PNG (at 2×), by its extension.
    fn export_to(&mut self, mut target: PathBuf, scene: Arc<Scene>) {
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
    fn ask_for_file(
        &self,
        ask: impl FnOnce() -> Option<PathBuf> + Send + 'static,
        event: impl FnOnce(PathBuf) -> Event + Send + 'static,
    ) {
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

    /// Every drawing dropped opens in a tab. Dropped images go into the drawing in front, where
    /// they were dropped (`handleAppOnDrop`), or into a new drawing if none is open. Other files
    /// are refused.
    fn handle_drops(&mut self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>());
        if dropped.is_empty() {
            return;
        }
        let drawings: Vec<&PathBuf> = dropped.iter().filter(|p| is_supported(p)).collect();
        let images: Vec<PathBuf> = dropped.iter().filter(|p| image_input::is_image_path(p)).cloned().collect();
        if drawings.is_empty() && images.is_empty() {
            let name = file_name(&dropped[0]);
            return self.notify(format!("{name} isn't an Excalidraw file or a PNG or JPEG image"), true);
        }
        if !images.is_empty() {
            match self.tabs.is_empty() {
                true => self.new_draft_with_images(&images, ctx.content_rect().height()),
                false => {
                    let at = drop_position(ctx).and_then(|p| self.canvas.scene_at(p));
                    let at = at.unwrap_or_else(|| self.view_centre(self.active));
                    self.insert_image_files(self.active, &images, at, true);
                }
            }
        }
        for path in drawings {
            self.open(path, true);
        }
    }

    /// Inserts image files into tab `i`, centred on `at`, each selected in turn. Says what went
    /// wrong in a notice. The id of the last image inserted.
    fn insert_image_files(&mut self, i: usize, paths: &[PathBuf], at: Point, into_frame: bool) -> Option<String> {
        // Before the canvas is first laid out, the window's height stands in.
        let height = match self.canvas.height() {
            h if h > 0.0 => h,
            _ => f64::from(self.ctx.content_rect().height()),
        };
        let mut inserted = None;
        for path in paths {
            let doc = &mut self.tabs[i];
            let result = std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| {
                let source = ImageSource::File(&bytes);
                doc.editor.insert_image(&mut doc.document, source, at, height, into_frame).map_err(|e| e.to_string())
            });
            match result {
                Ok(id) => inserted = id.or(inserted),
                Err(e) => self.notify(format!("{}: {e}", file_name(path)), true),
            }
        }
        inserted
    }

    /// The middle of tab `i`'s view in scene coordinates.
    fn view_centre(&self, i: usize) -> Point {
        if self.shown == Some(self.tabs[i].tab) {
            return self.canvas.centre_in_scene();
        }
        let doc = &self.tabs[i];
        let size = self.ctx.content_rect().size();
        let view = doc.view.unwrap_or_else(|| crate::canvas::fit_view(doc.document.scene(), size));
        let p = view.canvas_to_scene((size / 2.0).to_pos2());
        Point::new(f64::from(p.x), f64::from(p.y))
    }

    /// Images dropped on the start screen start a new drawing with them in it. The draft starts
    /// empty and the images go in once its tab is open, the way a drop into an open drawing does,
    /// so each is a step Undo takes back. A draft is made only if at least one image will go in;
    /// otherwise the notices say why none did.
    fn new_draft_with_images(&mut self, paths: &[PathBuf], canvas_height: f32) {
        let mut scratch = Document::new();
        let place = ImagePlacement {
            at: Point::new(0.0, 0.0),
            canvas_height: f64::from(canvas_height),
            zoom: 1.0,
            into_frame: false,
        };
        let errors: Vec<String> = paths
            .iter()
            .filter_map(|path| {
                let result = std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| {
                    scratch.insert_image(ImageSource::File(&bytes), place).map_err(|e| e.to_string())
                });
                result.err().map(|e| format!("{}: {e}", file_name(path)))
            })
            .collect();
        if errors.len() == paths.len() {
            // Nothing will go in: no draft, just why.
            for error in errors {
                self.notify(error, true);
            }
            return;
        }
        // The broken ones are reported again when they fail in the tab.
        if let Some(draft) = self.new_draft() {
            self.pending_images.push((draft, paths.to_vec()));
        }
    }

    /// Opens the image tool's file dialog for the drawing in front.
    fn ask_for_image(&self) {
        let Some(tab) = self.doc().map(|d| d.tab) else { return };
        let start = self.dialog_folder();
        self.ask_for_file(
            move || {
                let dialog = rfd::FileDialog::new().set_title("Insert Image").add_filter("Image", &IMAGE_EXTENSIONS);
                start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).pick_file()
            },
            move |path| Event::ImagePicked { tab, path },
        );
    }

    /// Looks at each changed file once it has been quiet for [`RELOAD_DEBOUNCE`]: our own writes
    /// are ignored, an outside change is loaded unless there are unsaved edits, which win.
    fn reload_when_due(&mut self, ctx: &Context) {
        let now = Instant::now();
        for i in 0..self.tabs.len() {
            let doc = &mut self.tabs[i];
            let Some(due) = doc.reload_at else { continue };
            if now < due {
                ctx.request_repaint_after(due - now);
                continue;
            }
            doc.reload_at = None;
            // Our own save raises file events too: recognise it by the bytes.
            if doc.disk_is_ours() == Some(true) {
                continue;
            }
            if doc.has_unsaved_edits() {
                doc.conflict = true;
                doc.save_at = None;
                continue;
            }
            let path = doc.path.clone();
            self.open(&path, false);
        }
    }

    /// Notices edits and writes them to the file shortly after the last one, once no gesture or
    /// text editor is open.
    fn autosave(&mut self, ctx: &Context) {
        let now = Instant::now();
        for i in 0..self.tabs.len() {
            let doc = &mut self.tabs[i];
            if doc.document.revision() != doc.seen_revision {
                doc.seen_revision = doc.document.revision();
                doc.save_at = Some(now + AUTOSAVE_DEBOUNCE);
            }
            if doc.conflict {
                doc.save_at = None;
                continue;
            }
            let Some(due) = doc.save_at else { continue };
            if now < due {
                ctx.request_repaint_after(due - now);
            } else if doc.editor.is_busy(&doc.document) {
                ctx.request_repaint_after(AUTOSAVE_DEBOUNCE / 3);
            } else {
                // A conflict found now pauses autosave; the copy is written when the tab is left.
                self.save(i, false);
            }
        }
    }

    /// Writes tab `i`'s document if it has unsaved edits. Atomic; remembers the bytes written.
    /// During a conflict the file on disk is someone else's, so the edits go to a copy next to it.
    /// Returns whether the edits are safe on disk; a failed write is tried again later.
    fn save_now(&mut self, i: usize) -> bool {
        self.save(i, true)
    }

    /// [`Self::save_now`], except that during a conflict, `copy: false` leaves the edits unsaved
    /// (and returns false) instead of writing the "(my edits)" copy. A file that changed on disk
    /// since the app last read or wrote it is never replaced: that starts a conflict. A file
    /// that's gone (deleted or moved away) is written again.
    fn save(&mut self, i: usize, copy: bool) -> bool {
        let Some(doc) = self.tabs.get_mut(i) else { return true };
        doc.save_at = None;
        if !doc.document.is_dirty() {
            return true;
        }
        if !doc.conflict && doc.disk_is_ours() == Some(false) {
            doc.conflict = true;
        }
        if doc.conflict && !copy {
            return false;
        }
        if doc.conflict {
            if doc.copied_revision == Some(doc.document.revision()) {
                return true;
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
            return match result {
                Ok(()) => {
                    self.notify(format!("Your edits were saved to {}", file_name(&copy)), false);
                    true
                }
                Err(e) => {
                    doc.copied_revision = None;
                    self.notify(format!("Couldn't save your edits to {}: {e}", file_name(&copy)), true);
                    false
                }
            };
        }
        match doc.document.save(&doc.path) {
            Ok(bytes) => {
                doc.on_disk = hash(&bytes);
                true
            }
            Err(e) => {
                doc.save_at = Some(Instant::now() + SAVE_RETRY);
                let name = file_name(&doc.path);
                self.notify(format!("Couldn't save {name}: {e}"), true);
                false
            }
        }
    }

    /// Conflict resolved in favour of our edits: overwrite the outside version.
    fn keep_mine(&mut self) {
        let Some(doc) = self.doc_mut() else { return };
        doc.conflict = false;
        // The outside version is the one to replace now.
        if let Ok(bytes) = std::fs::read(&doc.path) {
            doc.on_disk = hash(&bytes);
        }
        self.save_now(self.active);
    }

    /// Conflict resolved in favour of the file on disk: drop our unsaved edits and reload.
    fn load_theirs(&mut self) {
        let Some(doc) = self.doc_mut() else { return };
        doc.conflict = false;
        doc.save_at = None;
        let path = doc.path.clone();
        self.load(&path, false, true);
    }

    fn update_title(&mut self, ctx: &Context) {
        let wanted = self.doc().map_or_else(|| APP_NAME.to_string(), |d| file_name(&d.path));
        if wanted != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(wanted.clone()));
            self.title = wanted;
        }
    }

    /// Remembers the window's size and position once they settle.
    fn track_window(&mut self, ctx: &Context) {
        if !self.config.settings.remember_window {
            return;
        }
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

    /// Puts the settings into effect: theme, ellipse ends (redrawing what showed them), drafts label.
    fn apply_settings(&mut self, ctx: &Context) {
        self.canvas.set_rendering(ctx, self.config.settings.rendering);
        ctx.set_theme(self.config.settings.appearance.theme());
        if excalidraw_render::ellipse_hooks() != self.config.settings.ellipse_hooks {
            excalidraw_render::set_ellipse_hooks(self.config.settings.ellipse_hooks);
            // Draw the open drawing again, and the thumbnails (their cache name carries it).
            self.canvas.forget_frames();
            self.gallery.refresh(&self.recents);
        }
        self.gallery.drafts = self.config.drafts_dir().map(|d| canonical(&d));
        self.config.save();
    }

    fn show_settings(&mut self, ctx: &Context, palette: &Palette) {
        if !self.settings_open {
            return;
        }
        let drafts = self.config.drafts_dir();
        let updates = crate::updates::available().then(crate::updates::status);
        let out = crate::settings::show(ctx, palette, &mut self.config.settings, drafts.as_deref(), updates.as_ref());
        if out.check_updates {
            crate::updates::check();
        }
        if out.install_update {
            self.install_update();
        }
        if out.changed {
            self.apply_settings(ctx);
        }
        if out.choose_drafts {
            let start = drafts.filter(|d| d.is_dir());
            self.ask_for_file(
                move || {
                    let dialog = rfd::FileDialog::new().set_title("Folder for Drafts");
                    start.map_or(dialog.clone(), |dir| dialog.set_directory(dir)).pick_folder()
                },
                Event::DraftsFolder,
            );
        }
        if out.close {
            self.settings_open = false;
        }
    }

    /// Keeps the open tabs in the config, to reopen them next launch. Not while loads are in
    /// flight (reopening the last session, say), when the tabs aren't all there yet.
    fn remember_session(&mut self) {
        if !self.loading.is_empty() || !self.finished.is_empty() {
            return;
        }
        let session = crate::config::Session {
            tabs: self.tabs.iter().map(|d| d.path.clone()).collect(),
            active: self.active.min(self.tabs.len().saturating_sub(1)),
        };
        if session != self.config.session {
            self.config.session = session;
            self.config.save();
        }
    }

    fn show_tab_bar(&mut self, ctx: &Context, palette: &Palette) {
        let labels: Vec<tab_bar::Label> = self
            .tabs
            .iter()
            .map(|d| tab_bar::Label {
                id: d.tab,
                title: display_stem(&d.path),
                path: d.path.clone(),
                unsaved: d.conflict,
            })
            .collect();
        let action = TopBottomPanel::top(Id::new("tabs"))
            .exact_height(tab_bar::HEIGHT)
            .frame(Frame::NONE)
            .show_separator_line(false)
            .show(ctx, |ui| {
                let update = match crate::updates::status() {
                    crate::updates::Status::Ready(version) => Some(version),
                    _ => None,
                };
                tab_bar::show(ui, &labels, self.active, &mut self.tab_scroll, palette, update.as_deref())
            })
            .inner;
        match action {
            Some(tab_bar::Action::Select(i)) => self.activate(i),
            Some(tab_bar::Action::Close(i)) => self.close_tab(i),
            Some(tab_bar::Action::CloseOthers(keep)) => {
                for i in (0..self.tabs.len()).rev().filter(|&i| i != keep) {
                    self.close_tab(i);
                }
            }
            Some(tab_bar::Action::Reveal(i)) => {
                if let Some(doc) = self.tabs.get(i) {
                    reveal(&doc.path);
                }
            }
            // Dragging a tab selects it, as in browsers.
            Some(tab_bar::Action::Move { from, to }) => {
                self.move_tab(from, to);
                self.activate(to);
            }
            Some(tab_bar::Action::Run(command)) => self.run(ctx, command),
            None => {}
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
            .doc()
            .filter(|d| d.conflict)
            .map(|d| format!("{} changed on disk while you were editing. Autosave is paused.", file_name(&d.path)));
        if self.notice.is_none() && conflict.is_none() {
            return;
        }
        let banner = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
            crate::ui::chrome::banner_frame(palette).show(ui, |ui| {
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
                        use crate::ui::chrome::Button;
                        keep = ui
                            .add(Button::primary("Keep mine"))
                            .on_hover_text("Overwrite the file with your edits")
                            .clicked();
                        theirs = ui
                            .add(Button::secondary("Load theirs"))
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
        // Images go into the drawing (some platforms don't say what is being dragged until the drop).
        let images = ctx
            .input(|i| i.raw.hovered_files.iter().all(|f| f.path.as_deref().is_some_and(image_input::is_image_path)));
        let text = if images && !self.tabs.is_empty() { "Drop to insert" } else { "Drop to open" };
        let painter = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::new("drop_hint")));
        let rect = ctx.content_rect();
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(90));
        painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(22.0), palette.text);
        painter.rect_stroke(
            rect.shrink(6.0),
            CornerRadius::same(10),
            Stroke::new(2.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
}

/// The drawing extension of `path`: `.excalidraw.md` or `.excalidraw`.
fn drawing_extension(path: &Path) -> &'static str {
    if file_name(path).to_lowercase().ends_with(".excalidraw.md") { ".excalidraw.md" } else { ".excalidraw" }
}

/// `drawing.excalidraw` -> `drawing copy.excalidraw`, numbered if that exists.
fn duplicate_path(path: &Path) -> PathBuf {
    let (stem, ext) = (display_stem(path), drawing_extension(path));
    (1..)
        .map(|n| {
            let suffix = if n == 1 { " copy".to_string() } else { format!(" copy {n}") };
            path.with_file_name(format!("{stem}{suffix}{ext}"))
        })
        .find(|p| !p.exists())
        .expect("a free name")
}

/// Where renaming `from` to `name` puts it: same folder and drawing extension (typed or not).
/// `None` if `name` can't be a file name.
fn renamed_path(from: &Path, name: &str) -> Option<PathBuf> {
    let ext = drawing_extension(from);
    let name = name.trim();
    let cut = name.len().checked_sub(ext.len()).filter(|&i| name.is_char_boundary(i));
    let stem = match cut {
        Some(i) if name[i..].eq_ignore_ascii_case(ext) => &name[..i],
        _ => name,
    };
    let stem = stem.trim();
    if stem.is_empty() || stem == "." || stem == ".." || stem.contains(['/', '\\', '\0']) {
        return None;
    }
    Some(from.with_file_name(format!("{stem}{ext}")))
}

/// Clickable controls get the pointing hand, as on excalidraw.com (egui keeps the arrow, and its
/// `interact_cursor` setting isn't applied in 0.33). Widgets that chose a cursor themselves keep it,
/// and so do ones you also drag (the canvas, tabs, text fields), whose cursor means something else.
fn point_at_buttons(ctx: &Context) {
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default {
        return;
    }
    let hovered: Vec<Id> = ctx.interaction_snapshot(|i| i.hovered.iter().copied().collect());
    let clickable = hovered
        .into_iter()
        .filter_map(|id| ctx.read_response(id))
        .any(|r| r.sense.senses_click() && !r.sense.senses_drag() && r.enabled());
    if clickable {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// Shows `path` in Finder (selected), or opens its folder elsewhere.
fn reveal(path: &Path) {
    let result = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()
    };
    if let Err(e) = result {
        eprintln!("Couldn't show {}: {e}", path.display());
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
        let pixmap = excalidraw_render::render_to_pixmap(scene, &opts).map_err(|e| e.to_string())?;
        pixmap.save_png(target).map_err(|e| e.to_string())
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw_input: &mut egui::RawInput) {
        if let Some(autopilot) = &mut self.autopilot {
            autopilot.feed(ctx, &self.canvas.view, self.canvas.origin, raw_input, &mut self.canvas.render_ms);
        }
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.frame(ctx);
    }

    fn on_exit(&mut self) {
        self.save_all();
        for i in (0..self.tabs.len()).rev() {
            self.discard_if_empty_draft(i);
        }
        self.config.save();
    }
}

impl App {
    /// One frame of the window: what [`eframe::App::update`] does, callable without a window.
    fn frame(&mut self, ctx: &Context) {
        let started = Instant::now();
        #[cfg(target_os = "macos")]
        for path in crate::finder::take() {
            self.open(&path, true);
        }
        self.handle_events();
        self.reload_when_due(ctx);
        self.handle_close_request(ctx);

        let mut commands = Vec::new();
        #[cfg(target_os = "macos")]
        commands.extend(crate::menu::take());
        // Scripted keys enter egui after AppKit's menu dispatch. Route zoom
        // through the same canvas commands instead of resizing the entire UI.
        #[cfg(target_os = "macos")]
        if self.autopilot.is_some() {
            ctx.input_mut(|input| {
                for (key, command) in [
                    (egui::Key::Comma, Command::Settings),
                    (egui::Key::Equals, Command::ZoomIn),
                    (egui::Key::Plus, Command::ZoomIn),
                    (egui::Key::Minus, Command::ZoomOut),
                    (egui::Key::Num0, Command::Fit),
                ] {
                    if input.consume_key(egui::Modifiers::COMMAND, key) {
                        commands.push(command);
                    }
                }
            });
        }
        #[cfg(not(target_os = "macos"))]
        commands.extend(
            SHORTCUTS.iter().filter(|(_, s)| ctx.input_mut(|i| i.consume_shortcut(s))).map(|(command, _)| *command),
        );
        // Ctrl+Tab cycles tabs everywhere, as in browsers.
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab) {
                commands.push(Command::PreviousTab);
            } else if i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab) {
                commands.push(Command::NextTab);
            }
        });
        for command in commands {
            self.run(ctx, command);
        }
        self.handle_drops(ctx);

        let palette = theme::palette(ctx.style().visuals.dark_mode);
        // The canvas, its islands and the thumbnails follow the appearance too; a change (in
        // Settings, or of the system's under "System") redraws them on this frame.
        self.gallery.set_dark(palette.dark);
        self.show_tab_bar(ctx, &palette);
        let now = now_secs();
        let mut action = None;
        let mut start_action = None;
        if self.tabs.is_empty() && !self.gallery_shown {
            self.gallery.refresh(&self.recents);
        }
        self.gallery_shown = self.tabs.is_empty();
        if !self.gallery_shown {
            self.gallery.release();
        }
        let frame = Frame::new().fill(palette.content);
        let canvas_top = CentralPanel::default()
            .frame(frame)
            .show(ctx, |ui| {
                let top = ui.max_rect().top();
                match self.tabs.get_mut(self.active) {
                    Some(doc) => self.canvas.show(ui, &mut doc.document, &mut doc.editor, doc.generation),
                    None => start_action = self.gallery.show(ui, &palette, now, SHORTCUT_HINTS),
                }
                top
            })
            .inner;
        if let Some(error) = self.canvas.error.take() {
            self.notify(error, true);
        }
        self.toolbar.top = canvas_top;
        if let Some(quick_open) = &mut self.quick_open {
            action = quick_open.palette(ctx, &palette, now).or(action);
        }
        match action {
            Some(picker::Action::Open(path)) => self.open(&path, true),
            Some(picker::Action::Remove(path)) => {
                self.recents.remove(&path);
                self.gallery.refresh(&self.recents);
                if let Some(quick_open) = &mut self.quick_open {
                    quick_open.refresh(&self.recents);
                }
            }
            Some(picker::Action::Dismiss) => self.quick_open = None,
            None => {}
        }
        match start_action {
            Some(gallery::Action::Open(path)) => self.open(&path, true),
            Some(gallery::Action::New) => self.run(ctx, Command::NewDrawing),
            Some(gallery::Action::OpenDialog) => self.run(ctx, Command::Open),
            Some(gallery::Action::Remove(path)) => {
                self.recents.remove(&path);
                self.gallery.refresh(&self.recents);
            }
            Some(gallery::Action::Reveal(path)) => reveal(&path),
            Some(gallery::Action::Duplicate(path)) => self.duplicate(&path),
            Some(gallery::Action::Rename { from, name }) => self.rename(&from, &name),
            None => {}
        }

        let mut bar = crate::style_bar::Output::default();
        let mut image_tool = false;
        if let Some(doc) = self.tabs.get_mut(self.active) {
            // The toolbar floats on the drawing, in Excalidraw's theme matching the canvas.
            let colors = crate::ui::island::Colors::new(palette.dark);
            let editor = &mut doc.editor;
            let hint = tool::hint(&editor.hint_context(&doc.document));
            self.toolbar.clear_left = self.style_bar.panel_rect.map_or(0.0, |r| r.right());
            let out = self.toolbar.show(ctx, &colors, editor.tool, editor.tool_lock, hint.as_deref());
            self.style_bar.canvas_top = canvas_top;
            self.style_bar.toolbar = out.rect;
            if let Some(tool) = out.picked {
                editor.set_tool(&mut doc.document, tool);
            }
            if out.toggle_lock {
                editor.tool_lock = !editor.tool_lock;
            }
            // The image tool (button or `9`) is a dialog, not a mode.
            image_tool = editor.tool == Tool::Image;
            if image_tool {
                editor.set_tool(&mut doc.document, Tool::Selection);
            }
            let editing = editor.editing_text_id().map(str::to_string);
            let zoom = self.canvas.view.zoom;
            bar = self.style_bar.show(
                ctx,
                &colors,
                &mut doc.document,
                editor.tool,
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
        if image_tool {
            self.ask_for_image();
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
            // New elements in every tab use the style picked last.
            for doc in &mut self.tabs {
                doc.document.set_creation_style(self.config.style.clone());
            }
            self.config.save();
        }
        self.autosave(ctx);
        self.show_settings(ctx, &palette);
        self.remember_session();
        self.show_notice(ctx, &palette);
        self.show_drop_hint(ctx, &palette);
        point_at_buttons(ctx);
        self.update_title(ctx);
        self.track_window(ctx);
        if let Some(autopilot) = &mut self.autopilot {
            autopilot.schedule_resume(ctx);
            autopilot.cpu_ms.push(started.elapsed().as_secs_f32() * 1000.0);
        }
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
        new_app(Config::default(), files)
    }

    /// `App::new` sets the process-wide ellipse setting, so it waits for tests that flip it.
    fn new_app(config: Config, files: Vec<PathBuf>) -> App {
        let _guard = crate::render::tests::ELLIPSE_HOOKS.lock().unwrap_or_else(|p| p.into_inner());
        App::new(&Context::default(), config, Recents::default(), files, None)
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
        app.doc().map_or(0, |d| d.generation)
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
        let notes = dir.0.join("notes.txt");
        std::fs::write(&notes, "hi").unwrap();
        let mut app = app_with(vec![]);

        drop_files(&mut app, vec![notes.clone()]);
        let notice = app.notice.as_ref().expect("told why");
        let expected = "notes.txt isn't an Excalidraw file or a PNG or JPEG image";
        assert!(notice.error && notice.text == expected, "{}", notice.text);
        assert!(app.loading.is_empty());

        // The drawing is found among other files dropped with it.
        drop_files(&mut app, vec![notes, drawing]);
        pump(&mut app, |a| a.doc().is_some());
        assert_eq!(app.doc().map(|d| file_name(&d.path)).as_deref(), Some("dropped.excalidraw"));
        assert!(app.notice.is_none());
    }

    /// A 160x100 PNG: the one in the `images` fixture.
    fn png_bytes() -> Vec<u8> {
        let text = include_str!("../../tests/fixtures/synthetic/images.excalidraw");
        let scene = excalidraw_render::load_str(text).unwrap();
        let url = scene.files["png1"].data_url.clone().unwrap();
        excalidraw_render::decode_data_url(&url).unwrap().1.bytes.to_vec()
    }

    fn live_images(app: &App) -> Vec<String> {
        let doc = app.doc().unwrap();
        doc.document.elements().iter().filter(|e| e.kind == "image" && !e.is_deleted).map(|e| e.id.clone()).collect()
    }

    #[test]
    fn dropped_images_go_into_the_drawing_or_start_one() {
        let dir = TempDir::new("drop-image");
        let photo = dir.0.join("photo.png");
        std::fs::write(&photo, png_bytes()).unwrap();
        let broken = dir.0.join("broken.png");
        std::fs::write(&broken, "png").unwrap();

        // Nothing open, and nothing that can go in: no drawing, just why.
        let mut app = app_with_drafts(&dir);
        drop_files(&mut app, vec![broken.clone()]);
        assert!(app.loading.is_empty() && app.pending_images.is_empty(), "no draft started");
        assert_eq!(app.notice.as_ref().map(|n| n.text.as_str()), Some("broken.png: Unsupported file type."));

        // Nothing open: a new drawing with the image in it, which Undo takes out again.
        drop_files(&mut app, vec![photo.clone(), broken.clone()]);
        pump(&mut app, |a| a.doc().is_some());
        assert!(app.is_draft(&app.doc().unwrap().path));
        assert_eq!(live_images(&app).len(), 1);
        assert!(app.notice.as_ref().is_some_and(|n| n.text.starts_with("broken.png")), "the broken one is reported");
        let Doc { document, editor, .. } = app.doc_mut().unwrap();
        editor.command(document, crate::editor::Command::Undo);
        assert!(live_images(&app).is_empty(), "the insertion is one undo step");
        let Doc { document, editor, .. } = app.doc_mut().unwrap();
        editor.command(document, crate::editor::Command::Redo);
        assert_eq!(live_images(&app).len(), 1);

        // A drawing open: inserted into it, selected, and a broken one is reported.
        drop_files(&mut app, vec![photo, broken]);
        let images = live_images(&app);
        assert_eq!(images.len(), 2);
        assert_eq!(app.doc().unwrap().document.selection(), &images[1..]);
        let notice = app.notice.as_ref().expect("the broken file is reported");
        assert_eq!(notice.text, "broken.png: Unsupported file type.", "the bytes decide, not the name");
    }

    #[test]
    fn the_image_tool_inserts_the_picked_file_and_selects_it() {
        let dir = TempDir::new("image-tool");
        let drawing = dir.0.join("d.excalidraw");
        std::fs::write(&drawing, DRAWING).unwrap();
        let photo = dir.0.join("photo.png");
        std::fs::write(&photo, png_bytes()).unwrap();
        let mut app = app_with(vec![drawing]);
        pump(&mut app, |a| a.doc().is_some());
        let tab = app.doc().unwrap().tab;
        app.events_tx.send(Event::ImagePicked { tab, path: photo }).unwrap();
        app.handle_events();
        let [id] = &live_images(&app)[..] else { panic!("one image inserted") };
        let doc = app.doc().unwrap();
        assert_eq!(doc.document.selection(), std::slice::from_ref(id));
        assert_eq!(doc.editor.tool, Tool::Selection);
        assert_eq!(doc.document.element(id).unwrap().width, 160.0);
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
        pump(&mut app, |a| a.doc().is_some());
        let doc = app.doc().expect("loaded");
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
        pump(&mut app, |a| a.doc().is_some());

        let bad = dir.0.join("bad.excalidraw");
        std::fs::write(&bad, "not json").unwrap();
        app.open(&bad, true);
        pump(&mut app, |a| a.notice.is_some());
        assert_eq!(app.doc().unwrap().path, std::fs::canonicalize(&good).unwrap());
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
        pump(&mut app, |a| a.doc().is_some());
        let first = scene_id(&app);
        let view = app.canvas.view;

        std::fs::write(&path, "{ \"elements\": [").unwrap();
        app.open(&path, false);
        pump(&mut app, |a| a.notice.is_some());
        assert_eq!(scene_id(&app), first, "the good scene is kept");
        assert_eq!(app.doc().unwrap().document.elements().len(), 1);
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
        pump(&mut app, |a| a.doc().is_some());
        assert!(app.doc().unwrap()._watcher.is_some());
        let first = scene_id(&app);

        // Editors save by writing a temporary file and renaming it over the original.
        let temp = dir.0.join(".watched.excalidraw.swp");
        std::fs::write(&temp, DRAWING.replace("\"x\":0", "\"x\":900")).unwrap();
        std::fs::rename(&temp, &path).unwrap();
        pump(&mut app, |a| scene_id(a) != first);
        assert!(scene_id(&app) > first, "the change was picked up");
        assert_eq!(app.doc().unwrap().document.elements()[0].x, 900.0);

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
        pump(&mut app, |a| a.doc().is_some());

        // No extension: PNG is the default.
        let scene = app.doc().unwrap().document.snapshot();
        app.events_tx.send(Event::ExportTo(dir.0.join("shot"), scene)).unwrap();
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
        pump(&mut app, |a| a.doc().is_some());
        (app, dir, path)
    }

    fn nudge(app: &mut App, dx: f64) {
        let Doc { document, editor, .. } = app.doc_mut().unwrap();
        editor.command(document, crate::editor::Command::SelectAll);
        editor.command(document, crate::editor::Command::Nudge { dx, dy: 0.0 });
    }

    fn file_x(path: &Path) -> f64 {
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        json["elements"][0]["x"].as_f64().unwrap()
    }

    #[test]
    fn an_edit_is_saved_to_the_file_after_the_debounce() {
        let (mut app, _dir, path) = open_drawing("autosave");
        nudge(&mut app, 5.0);
        assert!(app.doc().unwrap().document.is_dirty());
        assert_eq!(file_x(&path), 0.0, "nothing is written right away");
        pump(&mut app, |a| !a.doc().unwrap().document.is_dirty());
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
        pump(&mut app, |a| !a.doc().unwrap().document.is_dirty());
        // The file watcher reports our write (and for a while after); nothing reloads.
        app.events_tx.send(Event::FileChanged(app.doc().unwrap().path.clone())).unwrap();
        pump_for(&mut app, Duration::from_millis(600), |_| false);
        assert_eq!(scene_id(&app), generation, "our own write is ignored");
        // Undo history survives our own save.
        let Doc { document, editor, .. } = app.doc_mut().unwrap();
        editor.command(document, crate::editor::Command::Undo);
        assert_eq!(document.elements()[0].x, 0.0);

        // An edit from outside is picked up once there is nothing pending.
        pump(&mut app, |a| !a.doc().unwrap().document.is_dirty());
        let temp = dir.0.join(".edit.swp");
        std::fs::write(&temp, DRAWING.replace("\"x\":0", "\"x\":321")).unwrap();
        std::fs::rename(&temp, &path).unwrap();
        pump(&mut app, |a| scene_id(a) != generation);
        assert_eq!(app.doc().unwrap().document.elements()[0].x, 321.0);
    }

    /// Opens a drawing, makes an unsaved edit, and has the file change on disk underneath it.
    fn conflicted(name: &str) -> (App, TempDir, PathBuf, u64) {
        let (mut app, dir, path) = open_drawing(name);
        let generation = scene_id(&app);
        nudge(&mut app, 3.0);
        app.autosave(&Context::default());
        assert!(app.doc().unwrap().save_at.is_some(), "a save is pending");
        std::fs::write(&path, DRAWING.replace("\"x\":0", "\"x\":500")).unwrap();
        app.doc_mut().unwrap().reload_at = Some(Instant::now());
        app.reload_when_due(&Context::default());
        (app, dir, path, generation)
    }

    #[test]
    fn an_outside_edit_under_unsaved_changes_pauses_autosave() {
        let (mut app, _dir, path, generation) = conflicted("conflict");
        assert_eq!(scene_id(&app), generation, "no reload");
        assert_eq!(app.doc().unwrap().document.elements()[0].x, 3.0);
        assert!(app.doc().unwrap().conflict, "the conflict banner shows");
        // Further edits don't overwrite the outside version.
        nudge(&mut app, 1.0);
        app.autosave(&Context::default());
        assert!(app.doc().unwrap().save_at.is_none(), "autosave is paused");
        assert_eq!(file_x(&path), 500.0);
    }

    #[test]
    fn a_reload_that_lands_after_a_new_edit_keeps_the_edit() {
        let (mut app, _dir, path) = open_drawing("late-reload");
        std::fs::write(&path, DRAWING.replace("\"x\":0", "\"x\":500")).unwrap();
        app.open(&path, false); // the watcher saw the doc clean and started a reload...
        nudge(&mut app, 3.0); // ...and the user edits before it finishes
        pump(&mut app, |a| a.loading.is_empty());
        let doc = app.doc().unwrap();
        assert_eq!(doc.document.elements()[0].x, 3.0, "the edit survives");
        assert!(doc.conflict, "and the user gets to choose");
    }

    #[test]
    fn keep_mine_overwrites_the_outside_version() {
        let (mut app, _dir, path, _) = conflicted("keep-mine");
        app.keep_mine();
        assert_eq!(file_x(&path), 3.0);
        assert!(!app.doc().unwrap().conflict);
    }

    #[test]
    fn load_theirs_discards_our_edits() {
        let (mut app, _dir, path, generation) = conflicted("load-theirs");
        app.load_theirs();
        pump(&mut app, |a| scene_id(a) != generation);
        assert_eq!(app.doc().unwrap().document.elements()[0].x, 500.0);
        assert_eq!(file_x(&path), 500.0);
    }

    #[test]
    fn quitting_during_a_conflict_saves_our_edits_to_a_copy() {
        let (mut app, _dir, path, _) = conflicted("quit-conflict");
        app.save_now(app.active);
        assert_eq!(file_x(&path), 500.0, "the outside version is untouched");
        let copy = path.with_file_name("edit (my edits).excalidraw");
        assert_eq!(file_x(&copy), 3.0);
        app.save_now(app.active); // e.g. Cmd+W, then on_exit
        assert!(!path.with_file_name("edit (my edits 2).excalidraw").exists(), "the copy is written once");
        assert_eq!(conflict_copy_path(&path), path.with_file_name("edit (my edits 2).excalidraw"));
        let md = Path::new("/n/a.excalidraw.md");
        assert_eq!(conflict_copy_path(md), Path::new("/n/a (my edits).excalidraw.md"));
    }

    #[test]
    fn a_save_never_replaces_an_outside_change_it_has_not_seen() {
        let (mut app, _dir, path) = open_drawing("save-race");
        nudge(&mut app, 3.0);
        app.autosave(&Context::default());
        // Changed outside, and the autosave comes due before the watcher's debounce has run.
        std::fs::write(&path, DRAWING.replace("\"x\":0", "\"x\":500")).unwrap();
        app.doc_mut().unwrap().save_at = Some(Instant::now());
        app.autosave(&Context::default());
        assert_eq!(file_x(&path), 500.0, "the outside version is kept");
        assert!(app.doc().unwrap().conflict, "and the user gets to choose");
    }

    #[test]
    fn save_as_during_a_conflict_saves_what_the_tab_shows() {
        let (mut app, dir, path, _) = conflicted("save-as-conflict");
        let tab = app.doc().unwrap().tab;
        app.save_as(tab, dir.0.join("Mine"));
        let saved = std::fs::canonicalize(dir.0.join("Mine.excalidraw")).unwrap();
        assert_eq!(file_x(&saved), 3.0, "our edits, not the outside version");
        assert_eq!(file_x(&path), 500.0, "which stays where it was");
        assert!(!path.with_file_name("edit (my edits).excalidraw").exists(), "no copy needed");
        let doc = app.doc().unwrap();
        assert_eq!(doc.path, saved);
        assert!(!doc.conflict);
    }

    #[test]
    fn closing_saves_pending_edits_at_once() {
        let (mut app, _dir, path) = open_drawing("save-on-close");
        nudge(&mut app, 9.0);
        app.save_now(app.active);
        assert_eq!(file_x(&path), 9.0);
        assert!(!app.doc().unwrap().document.is_dirty());
    }

    #[test]
    fn an_edit_is_not_saved_in_the_middle_of_a_gesture() {
        let (mut app, _dir, path) = open_drawing("busy");
        let Doc { document: doc, editor, .. } = app.doc_mut().unwrap();
        // Pressed on the rectangle's stroke and dragging: the move isn't committed yet.
        editor.pointer_down(doc, excalidraw_edit::Point::new(0.0, 25.0), excalidraw_edit::Modifiers::default(), 1.0);
        editor.pointer_drag(doc, excalidraw_edit::Point::new(40.0, 25.0), excalidraw_edit::Modifiers::default(), None);
        app.autosave(&Context::default());
        app.doc_mut().unwrap().save_at = Some(Instant::now());
        app.autosave(&Context::default());
        assert_eq!(file_x(&path), 0.0, "still dragging: not written");
        let Doc { document: doc, editor, .. } = app.doc_mut().unwrap();
        editor.pointer_up(doc, excalidraw_edit::Point::new(40.0, 25.0), excalidraw_edit::Modifiers::default(), 2.0);
        pump(&mut app, |a| !a.doc().unwrap().document.is_dirty());
        assert_eq!(file_x(&path), 40.0);
    }

    fn write_drawing(dir: &TempDir, name: &str) -> PathBuf {
        let path = dir.0.join(name);
        std::fs::write(&path, DRAWING).unwrap();
        std::fs::canonicalize(&path).unwrap()
    }

    fn tab_names(app: &App) -> Vec<String> {
        app.tabs.iter().map(|d| file_name(&d.path)).collect()
    }

    #[test]
    fn each_file_opens_in_its_own_tab_and_reopening_switches_to_it() {
        let dir = TempDir::new("tabs");
        let (a, b) = (write_drawing(&dir, "a.excalidraw"), write_drawing(&dir, "b.excalidraw"));
        let mut app = app_with(vec![a.clone(), b.clone()]);
        pump(&mut app, |a| a.tabs.len() == 2);
        assert_eq!(app.doc().unwrap().path, b, "the last one opened is shown");

        // Opening an open file shows its tab instead of loading it again.
        app.canvas.view.zoom = 3.0;
        app.open(&a, true);
        assert!(app.loading.is_empty());
        assert_eq!((app.tabs.len(), app.active), (2, 0));
        // Each tab keeps its own view.
        app.open(&b, true);
        assert_eq!(app.canvas.view.zoom, 3.0);
        app.run(&Context::default(), Command::PreviousTab);
        assert_eq!(app.active, 0);
        app.run(&Context::default(), Command::PreviousTab);
        assert_eq!(app.active, 1, "wraps around");
        app.run(&Context::default(), Command::ShowTab(0));
        assert_eq!(app.active, 0);
        app.run(&Context::default(), Command::ShowTab(usize::MAX));
        assert_eq!(app.active, 1, "⌘9 shows the last tab");
    }

    #[test]
    fn cmd_k_edits_the_selected_elements_link_and_otherwise_opens_recent_files() {
        let dir = TempDir::new("cmd-k");
        let a = write_drawing(&dir, "a.excalidraw");
        let mut app = app_with(vec![a]);
        pump(&mut app, |a| a.tabs.len() == 1);
        let ctx = Context::default();
        // Nothing selected: recent files, as before.
        app.run(&ctx, Command::LinkOrQuickOpen);
        assert!(app.quick_open.is_some());
        app.run(&ctx, Command::LinkOrQuickOpen);
        assert!(app.quick_open.is_none(), "and again closes it");

        // One element selected: the link editor (`actionLink`).
        app.doc_mut().unwrap().document.set_selection(&["a".into()]);
        app.run(&ctx, Command::LinkOrQuickOpen);
        assert!(app.quick_open.is_none());
        assert!(app.doc().unwrap().editor.is_editing_link());
        // Pressed again while editing: nothing (not the palette either).
        app.run(&ctx, Command::LinkOrQuickOpen);
        assert!(app.quick_open.is_none() && app.doc().unwrap().editor.is_editing_link());
        // The menu's Recent files item is always recent files.
        app.run(&ctx, Command::QuickOpen);
        assert!(app.quick_open.is_some());
    }

    #[test]
    fn switching_tabs_saves_the_one_left_behind() {
        let dir = TempDir::new("tab-switch-save");
        let (a, b) = (write_drawing(&dir, "a.excalidraw"), write_drawing(&dir, "b.excalidraw"));
        let mut app = app_with(vec![a.clone(), b]);
        pump(&mut app, |a| a.tabs.len() == 2);
        nudge(&mut app, 4.0);
        app.run(&Context::default(), Command::NextTab);
        assert_eq!(app.active, 0);
        assert_eq!(file_x(&dir.0.join("b.excalidraw")), 4.0, "written at once, not after the debounce");
        assert_eq!(file_x(&a), 0.0);
    }

    #[test]
    fn closing_tabs_saves_them_and_shows_a_neighbour_then_the_start_screen() {
        let dir = TempDir::new("tab-close");
        let paths: Vec<PathBuf> =
            ["a", "b", "c"].iter().map(|n| write_drawing(&dir, &format!("{n}.excalidraw"))).collect();
        let mut app = app_with(paths.clone());
        pump(&mut app, |a| a.tabs.len() == 3);
        app.activate(1);
        nudge(&mut app, 6.0);
        app.run(&Context::default(), Command::CloseTab);
        assert_eq!(file_x(&paths[1]), 6.0, "closing wrote the edit");
        assert_eq!(tab_names(&app), ["a.excalidraw", "c.excalidraw"]);
        assert_eq!(app.doc().unwrap().path, paths[2], "the tab to the right takes its place");
        app.close_tab(1);
        assert_eq!(app.doc().unwrap().path, paths[0], "the last tab's left neighbour");
        app.close_tab(0);
        assert!(app.doc().is_none(), "the start screen");
        assert_eq!(app.shown, None);
    }

    #[test]
    fn moving_a_tab_keeps_the_active_drawing() {
        let dir = TempDir::new("tab-move");
        let paths: Vec<PathBuf> =
            ["a", "b", "c"].iter().map(|n| write_drawing(&dir, &format!("{n}.excalidraw"))).collect();
        let mut app = app_with(paths.clone());
        pump(&mut app, |a| a.tabs.len() == 3);
        app.activate(1);
        app.move_tab(0, 2);
        assert_eq!(tab_names(&app), ["b.excalidraw", "c.excalidraw", "a.excalidraw"]);
        assert_eq!(app.doc().unwrap().path, paths[1]);
    }

    #[test]
    fn a_background_tab_reloads_when_its_file_changes() {
        let dir = TempDir::new("tab-reload");
        let (a, b) = (write_drawing(&dir, "a.excalidraw"), write_drawing(&dir, "b.excalidraw"));
        let mut app = app_with(vec![a.clone(), b]);
        pump(&mut app, |a| a.tabs.len() == 2);
        std::fs::write(&a, DRAWING.replace("\"x\":0", "\"x\":77")).unwrap();
        pump(&mut app, |app| app.tabs[0].document.elements()[0].x == 77.0);
        assert_eq!(app.tabs[0].document.elements()[0].x, 77.0);
        assert_eq!(app.active, 1, "the reload doesn't switch tabs");
    }

    /// An app whose drafts go to a folder in `dir`.
    fn app_with_drafts(dir: &TempDir) -> App {
        let mut config = Config::default();
        config.settings.drafts_folder = Some(dir.0.join("drafts"));
        new_app(config, vec![])
    }

    #[test]
    fn a_new_drawing_opens_at_once_as_a_draft() {
        let dir = TempDir::new("new-draft");
        let mut app = app_with_drafts(&dir);
        app.run(&Context::default(), Command::NewDrawing);
        app.run(&Context::default(), Command::NewDrawing);
        pump(&mut app, |a| a.tabs.len() == 2);
        assert_eq!(tab_names(&app), ["Untitled.excalidraw", "Untitled 2.excalidraw"]);
        let doc = app.doc().unwrap();
        assert!(app.is_draft(&doc.path));
        assert!(doc.document.elements().is_empty());
        assert_eq!(new_drawing_path(PathBuf::from("/x/n.excalidraw")), Path::new("/x/n.excalidraw"));
        assert_eq!(new_drawing_path(PathBuf::from("/x/n.excalidraw.md")), Path::new("/x/n.excalidraw.md"));
        assert_eq!(new_drawing_path(PathBuf::from("/x/n.json")), Path::new("/x/n.json.excalidraw"));
    }

    #[test]
    fn saving_a_draft_moves_it_where_the_dialog_said() {
        let dir = TempDir::new("save-draft");
        let mut app = app_with_drafts(&dir);
        app.run(&Context::default(), Command::NewDrawing);
        pump(&mut app, |a| a.tabs.len() == 1);
        let draft = app.doc().unwrap().path.clone();
        let Doc { document, editor, .. } = app.doc_mut().unwrap();
        editor.set_tool(document, crate::tool::Tool::Rectangle);
        let mods = excalidraw_edit::Modifiers::default();
        editor.pointer_down(document, excalidraw_edit::Point::new(0.0, 0.0), mods, 1.0);
        editor.pointer_drag(document, excalidraw_edit::Point::new(50.0, 40.0), mods, None);
        editor.pointer_up(document, excalidraw_edit::Point::new(50.0, 40.0), mods, 2.0);
        assert_eq!(app.doc().unwrap().document.elements().len(), 1);

        let tab = app.doc().unwrap().tab;
        app.events_tx.send(Event::SaveAs { tab, target: dir.0.join("Plan") }).unwrap();
        pump(&mut app, |a| !a.is_draft(&a.doc().unwrap().path));
        let saved = std::fs::canonicalize(dir.0.join("Plan.excalidraw")).unwrap();
        assert_eq!(app.doc().unwrap().path, saved, "the tab now edits the saved file");
        assert!(!draft.exists(), "the draft moved");
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&saved).unwrap()).unwrap();
        assert_eq!(json["elements"].as_array().unwrap().len(), 1, "with what was drawn");
        assert_eq!(app.recents.entries()[0].path, saved);
        assert_eq!(app.recents.entries().len(), 1, "the draft's entry became the saved file's");
    }

    #[test]
    fn an_empty_draft_is_deleted_when_closed_but_a_drawn_one_stays() {
        let dir = TempDir::new("empty-draft");
        let mut app = app_with_drafts(&dir);
        app.run(&Context::default(), Command::NewDrawing);
        pump(&mut app, |a| a.tabs.len() == 1);
        let empty = app.doc().unwrap().path.clone();
        app.run(&Context::default(), Command::CloseTab);
        assert!(!empty.exists());
        assert!(app.recents.entries().is_empty());
    }

    #[test]
    fn only_the_app_s_own_unchanged_drafts_are_deleted_when_closed_empty() {
        let dir = TempDir::new("foreign-draft");
        let mut app = app_with_drafts(&dir);
        // The drafts folder can be any folder: a file the user put there is theirs.
        std::fs::create_dir_all(dir.0.join("drafts")).unwrap();
        let note = dir.0.join("drafts/Note.excalidraw");
        std::fs::write(&note, r#"{"elements":[],"appState":{"note":"mine"}}"#).unwrap();
        app.open(&note, true);
        pump(&mut app, |a| a.tabs.len() == 1);
        assert_eq!(app.tabs.len(), 1);
        app.close_tab(0);
        assert!(note.exists(), "not made by the app: kept");

        // A draft the app made, but changed on disk since, is kept too.
        app.run(&Context::default(), Command::NewDrawing);
        pump(&mut app, |a| a.tabs.len() == 1);
        let draft = app.doc().unwrap().path.clone();
        std::fs::write(&draft, r#"{"elements":[],"appState":{"note":"theirs"}}"#).unwrap();
        app.close_tab(0);
        assert!(draft.exists());
    }

    #[test]
    fn the_last_session_s_tabs_reopen_with_the_same_one_showing() {
        let dir = TempDir::new("session");
        let (a, b) = (write_drawing(&dir, "a.excalidraw"), write_drawing(&dir, "b.excalidraw"));
        let mut config = Config::default();
        config.session =
            crate::config::Session { tabs: vec![a.clone(), dir.0.join("gone.excalidraw"), b.clone()], active: 0 };
        let mut app = new_app(config, vec![]);
        pump(&mut app, |a| a.tabs.len() == 2 && a.restore_active.is_none());
        assert_eq!(tab_names(&app), ["a.excalidraw", "b.excalidraw"], "files that are gone are skipped");
        assert_eq!(app.doc().unwrap().path, a);
        app.remember_session();
        assert_eq!(app.config.session.tabs, [a, b]);
    }

    #[test]
    fn renaming_keeps_the_extension_and_an_open_tab_follows() {
        let dir = TempDir::new("rename");
        let path = write_drawing(&dir, "old.excalidraw");
        let mut app = app_with(vec![path.clone()]);
        pump(&mut app, |a| a.tabs.len() == 1);
        app.rename(&path, "New name.excalidraw");
        let renamed = std::fs::canonicalize(dir.0.join("New name.excalidraw")).unwrap();
        assert!(!path.exists());
        assert_eq!(app.doc().unwrap().path, renamed, "the tab follows");
        assert_eq!(app.recents.entries()[0].path, renamed, "and so does the recent entry");
        // The tab still saves to the new file.
        nudge(&mut app, 2.0);
        app.save_now(app.active);
        assert_eq!(file_x(&renamed), 2.0);

        // Taken names and bad names are refused.
        write_drawing(&dir, "taken.excalidraw");
        app.rename(&renamed, "taken");
        assert!(app.notice.as_ref().unwrap().text.contains("already exists"));
        assert!(renamed.exists());
        assert_eq!(renamed_path(Path::new("/x/a.excalidraw.md"), "b"), Some(PathBuf::from("/x/b.excalidraw.md")));
        assert_eq!(
            renamed_path(Path::new("/x/a.excalidraw"), " b.EXCALIDRAW "),
            Some(PathBuf::from("/x/b.excalidraw"))
        );
        assert_eq!(renamed_path(Path::new("/x/a.excalidraw"), "../b"), None);
        assert_eq!(renamed_path(Path::new("/x/a.excalidraw"), "  "), None);
    }

    #[test]
    fn duplicating_copies_next_to_it_and_lists_the_copy_first() {
        let dir = TempDir::new("duplicate");
        let path = write_drawing(&dir, "plan.excalidraw");
        let mut app = app_with(vec![]);
        app.duplicate(&path);
        app.duplicate(&path);
        let copy = std::fs::canonicalize(dir.0.join("plan copy.excalidraw")).unwrap();
        let second = std::fs::canonicalize(dir.0.join("plan copy 2.excalidraw")).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), DRAWING);
        let listed: Vec<&Path> = app.recents.entries().iter().map(|e| e.path.as_path()).collect();
        assert_eq!(listed, [second.as_path(), copy.as_path()]);
        assert_eq!(duplicate_path(Path::new("/n/a.excalidraw.md")), Path::new("/n/a copy.excalidraw.md"));
    }

    #[test]
    fn tabs_opened_together_are_each_fitted_when_first_shown() {
        let dir = TempDir::new("tabs-fit");
        let (a, b) = (write_drawing(&dir, "a.excalidraw"), write_drawing(&dir, "b.excalidraw"));
        let mut app = app_with(vec![a, b]);
        pump(&mut app, |a| a.tabs.len() == 2);
        // Both loads landed before any frame: the first tab was never drawn, so it keeps no view.
        assert_eq!(app.tabs[0].view, None, "fitted when first shown, not stuck at a default view");
    }

    #[test]
    fn a_tab_whose_edits_cant_be_saved_stays_open() {
        let dir = TempDir::new("tab-save-fails");
        let sub = dir.0.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let path = sub.join("a.excalidraw");
        std::fs::write(&path, DRAWING).unwrap();
        let mut app = app_with(vec![path]);
        pump(&mut app, |a| a.tabs.len() == 1);
        nudge(&mut app, 1.0);
        std::fs::remove_dir_all(&sub).unwrap();
        app.run(&Context::default(), Command::CloseTab);
        assert_eq!(app.tabs.len(), 1, "closing would lose the edit");
        assert!(app.notice.as_ref().is_some_and(|n| n.error));
        assert!(app.doc().unwrap().save_at.is_some(), "and it's tried again");

        // Reload would replace the edit with the file: not while it isn't saved.
        app.run(&Context::default(), Command::Reload);
        assert!(app.loading.is_empty());
        assert_eq!(app.doc().unwrap().document.elements()[0].x, 1.0);
    }

    #[test]
    fn leaving_a_tab_mid_drag_cancels_the_drag() {
        let dir = TempDir::new("tab-leave-drag");
        let (a, b) = (write_drawing(&dir, "a.excalidraw"), write_drawing(&dir, "b.excalidraw"));
        let mut app = app_with(vec![a, b.clone()]);
        pump(&mut app, |a| a.tabs.len() == 2);
        let Doc { document, editor, .. } = app.doc_mut().unwrap();
        let mods = excalidraw_edit::Modifiers::default();
        editor.pointer_down(document, excalidraw_edit::Point::new(0.0, 25.0), mods, 1.0);
        editor.pointer_drag(document, excalidraw_edit::Point::new(40.0, 25.0), mods, None);
        app.run(&Context::default(), Command::NextTab);
        let left = &app.tabs[1];
        assert!(!left.editor.is_dragging());
        assert_eq!(left.document.elements()[0].x, 0.0, "the half-done move is undone");
        assert_eq!(file_x(&b), 0.0);
    }

    #[test]
    fn buttons_get_the_pointing_hand_but_draggable_areas_dont() {
        let ctx = Context::default();
        let cursor_at = |at: egui::Pos2| {
            let mut cursor = egui::CursorIcon::Default;
            // Two passes: hover uses the widget rects of the pass before.
            for _ in 0..2 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))),
                    events: vec![egui::Event::PointerMoved(at)],
                    ..Default::default()
                };
                let out = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.put(
                            egui::Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(80.0, 30.0)),
                            egui::Button::new("Go"),
                        );
                        let area = egui::Rect::from_min_size(egui::pos2(10.0, 100.0), vec2(200.0, 100.0));
                        ui.interact(area, Id::new("canvas"), egui::Sense::click_and_drag());
                    });
                    point_at_buttons(ctx);
                });
                cursor = out.platform_output.cursor_icon;
            }
            cursor
        };
        assert_eq!(cursor_at(egui::pos2(40.0, 25.0)), egui::CursorIcon::PointingHand);
        assert_eq!(cursor_at(egui::pos2(100.0, 150.0)), egui::CursorIcon::Default);
        assert_eq!(cursor_at(egui::pos2(300.0, 25.0)), egui::CursorIcon::Default);
    }

    /// Under "System", egui follows the system theme each frame (`RawInput::system_theme`); the
    /// canvas, its islands and the thumbnails read it every frame too, so a live change of the
    /// system's theme redraws them all.
    #[test]
    fn a_system_theme_change_redraws_the_canvas_and_thumbnails() {
        let dir = TempDir::new("system-theme");
        let path = write_drawing(&dir, "a.excalidraw");
        let mut app = app_with(vec![path]);
        pump(&mut app, |a| a.tabs.len() == 1);
        assert_eq!(app.config.settings.appearance, crate::config::Appearance::System);
        let ctx = Context::default();
        crate::ui::install_fonts(&ctx);
        ctx.set_theme(app.config.settings.appearance.theme());
        for (system, dark) in [(egui::Theme::Light, false), (egui::Theme::Dark, true), (egui::Theme::Light, false)] {
            for _ in 0..2 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 700.0))),
                    system_theme: Some(system),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| app.frame(ctx));
            }
            assert_eq!(ctx.style().visuals.dark_mode, dark, "the chrome and the islands ({system:?})");
            let theme = if dark { excalidraw_render::Theme::Dark } else { excalidraw_render::Theme::Light };
            assert_eq!(app.canvas.themes(), (dark, Some(theme)), "the canvas is drawn anew in it");
            assert_eq!(app.gallery.is_dark(), dark, "the thumbnails");
        }
    }

    #[test]
    fn settings_apply_at_once_and_closing_keeps_them() {
        let mut app = app_with(vec![]);
        let _guard = crate::render::tests::ELLIPSE_HOOKS.lock().unwrap_or_else(|p| p.into_inner());
        let was = excalidraw_render::ellipse_hooks();
        let ctx = Context::default();
        crate::ui::install_fonts(&ctx);
        app.run(&ctx, Command::Settings);
        let hooks = !app.config.settings.ellipse_hooks;
        app.config.settings.ellipse_hooks = hooks;
        app.apply_settings(&ctx);
        let palette = theme::palette(true);
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [vec![], vec![escape]] {
            let raw = egui::RawInput { events, ..Default::default() };
            let _ = ctx.run(raw, |ctx| app.show_settings(ctx, &palette));
        }
        assert!(!app.settings_open, "Escape closes it");
        excalidraw_render::set_ellipse_hooks(was);
        assert_eq!(app.config.settings.ellipse_hooks, hooks, "and keeps the change");
    }
}
