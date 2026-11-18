//! The editing state machine: which tool is active, what the pointer is doing, and what the
//! keyboard commands do. It calls the editing core ([`excalidraw_edit::Document`]) for everything
//! about the document and draws nothing itself; the canvas turns egui input into the calls here and
//! [`crate::overlay`] draws what this state describes.
//!
//! The behaviour follows Excalidraw's `App.tsx` pointer handlers (`handleCanvasPointerDown`,
//! `onPointerMoveFromPointerDownHandler`, `onPointerUpFromPointerDownHandler`,
//! `handleCanvasDoubleClick`, `handleTextOnPointerDown`) for the 0.18 line.

use std::collections::HashSet;

use eframe::egui::CursorIcon;
use excalidraw_edit::{
    CreateGesture, Document, HandleKind, HoverTarget, Modifiers, MoveGesture, Point, PointDragGesture, Rect,
    ResizeGesture, RotateGesture, ShapeTool, TextEdit, TextTarget,
};

use crate::cursors::{self, Handle};
use crate::tool::{HintContext, Tool};

/// Arrows and lines only start once the pointer moved this far (`DRAGGING_THRESHOLD`, scene units),
/// so a click that wobbles doesn't leave a tiny arrow.
const LINE_START_THRESHOLD: f64 = 10.0;
/// Two clicks this close in time (seconds) and space (screen points) make a double click.
const DOUBLE_CLICK_TIME: f64 = 0.45;
const DOUBLE_CLICK_DISTANCE: f64 = 8.0;

/// What the pointer is doing between a press and the release.
#[derive(Debug)]
enum Gesture {
    None,
    /// Pressed on something selectable (or the selection box): becomes a move once the pointer
    /// moves, otherwise it's a click that may change the selection on release.
    Press {
        down: Point,
        hit: Option<String>,
        was_selected: bool,
        shift: bool,
        alt: bool,
        moved: Option<MoveGesture>,
    },
    BoxSelect {
        start: Point,
        current: Point,
        base: Vec<String>,
        additive: bool,
    },
    Resize {
        g: ResizeGesture,
        handle: HandleKind,
    },
    Rotate(RotateGesture),
    PointDrag {
        g: PointDragGesture,
        highlight: Option<String>,
    },
    Create {
        g: CreateGesture,
        tool: Tool,
        down: Point,
        started: bool,
        highlight: Option<String>,
    },
    /// Eraser: elements the pointer has passed over, deleted on release.
    Erase {
        last: Point,
        hits: Vec<String>,
    },
}

/// An open text editor.
#[derive(Debug)]
pub struct TextSession {
    pub edit: TextEdit,
    /// The editor's current content.
    pub text: String,
    /// What was last handed to the document.
    applied: String,
    /// Just opened: the overlay still has to take the keyboard focus.
    pub fresh: bool,
}

/// Keyboard commands the editor understands. The canvas decides when a key press is one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Delete,
    Duplicate,
    SelectAll,
    Undo,
    Redo,
    Nudge {
        dx: f64,
        dy: f64,
    },
    /// Escape: cancels what's going on, else leaves the tool, else deselects.
    Escape,
    /// Enter: edit the text of the selected shape.
    Enter,
    SetTool(Tool),
    ToggleLock,
}

/// What the mouse cursor should look like.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor {
    Icon(CursorIcon),
    /// The eraser: no system cursor, a small circle is drawn instead.
    Eraser,
}

pub struct Editor {
    pub tool: Tool,
    pub tool_lock: bool,
    gesture: Gesture,
    /// What's under the pointer, for the cursor (updated on every move without a button).
    hover: HoverTarget,
    pub text: Option<TextSession>,
    /// The canvas zoom, set before each batch of events; thresholds scale with it.
    pub zoom: f64,
    last_click: Option<(f64, Point)>,
    /// The last pointer position in scene units.
    pub pointer: Option<Point>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            tool: Tool::Selection,
            tool_lock: false,
            gesture: Gesture::None,
            hover: HoverTarget::Nothing,
            text: None,
            zoom: 1.0,
            last_click: None,
            pointer: None,
        }
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn shape_tool(tool: Tool) -> Option<ShapeTool> {
    Some(match tool {
        Tool::Rectangle => ShapeTool::Rectangle,
        Tool::Diamond => ShapeTool::Diamond,
        Tool::Ellipse => ShapeTool::Ellipse,
        Tool::Arrow => ShapeTool::Arrow,
        Tool::Line => ShapeTool::Line,
        Tool::Freedraw => ShapeTool::Freedraw,
        _ => return None,
    })
}

fn is_container_kind(kind: &str) -> bool {
    matches!(kind, "rectangle" | "diamond" | "ellipse" | "arrow")
}

impl Editor {
    /// Whether a pointer gesture (press to release) is in progress.
    pub fn is_dragging(&self) -> bool {
        !matches!(self.gesture, Gesture::None)
    }

    /// Whether the document has changes that aren't committed yet (a drag in progress): don't save.
    pub fn is_busy(&self, doc: &Document) -> bool {
        self.is_dragging() || self.text.is_some() || doc.has_pending_changes()
    }

    pub fn is_editing_text(&self) -> bool {
        self.text.is_some()
    }

    /// The selection rectangle being dragged, in scene units.
    pub fn box_select(&self) -> Option<Rect> {
        match &self.gesture {
            Gesture::BoxSelect { start, current, .. } => Some(Rect::from_corners(*start, *current)),
            _ => None,
        }
    }

    /// The element an arrow end would bind to if released now (draws the binding highlight).
    pub fn binding_highlight(&self) -> Option<&str> {
        match &self.gesture {
            Gesture::PointDrag { highlight, .. } | Gesture::Create { highlight, .. } => highlight.as_deref(),
            _ => None,
        }
    }

    /// Elements the eraser has marked for deletion.
    pub fn erasing(&self) -> &[String] {
        match &self.gesture {
            Gesture::Erase { hits, .. } => hits,
            _ => &[],
        }
    }

    /// The element to outline because the pointer is over it.
    pub fn hovered_element(&self) -> Option<&str> {
        match (&self.hover, &self.gesture) {
            (HoverTarget::Element(id), Gesture::None) if self.tool == Tool::Selection => Some(id),
            _ => None,
        }
    }

    /// The tool picked from the toolbar or a key. Drawing tools deselect, like Excalidraw.
    pub fn set_tool(&mut self, doc: &mut Document, tool: Tool) {
        if self.text.is_some() {
            self.finish_text(doc);
        }
        self.cancel(doc);
        if tool != Tool::Selection && tool != self.tool {
            doc.clear_selection();
        }
        self.tool = tool;
        self.hover = HoverTarget::Nothing;
    }

    /// Forgets any gesture and text session after the document was replaced by a reload.
    pub fn reset_after_reload(&mut self) {
        self.gesture = Gesture::None;
        self.text = None;
        self.hover = HoverTarget::Nothing;
    }

    /// Abandons the gesture in progress, rolling back its changes.
    pub fn cancel(&mut self, doc: &mut Document) {
        if !matches!(self.gesture, Gesture::None) {
            doc.cancel_gesture();
        }
        self.gesture = Gesture::None;
    }

    // ---- pointer ----

    /// A primary button press at `p`. `time` is in seconds.
    pub fn pointer_down(&mut self, doc: &mut Document, p: Point, m: Modifiers, time: f64) {
        self.pointer = Some(p);
        if self.text.is_some() {
            self.finish_text(doc);
        }
        let double = self.last_click.take().is_some_and(|(t, at)| {
            time - t <= DOUBLE_CLICK_TIME && distance(at, p) * self.zoom <= DOUBLE_CLICK_DISTANCE
        });
        match self.tool {
            Tool::Hand => {}
            Tool::Selection if double => self.double_click(doc, p),
            Tool::Selection => self.select_down(doc, p, m),
            Tool::Text => self.text_tool_down(doc, p),
            Tool::Eraser => {
                let mut hits = Vec::new();
                add_unique(&mut hits, doc.elements_hit_by_segment(p, p, self.zoom));
                self.gesture = Gesture::Erase { last: p, hits };
            }
            tool => {
                if let Some(shape) = shape_tool(tool) {
                    doc.clear_selection();
                    let g = doc.begin_create(shape, p, self.zoom, m);
                    self.gesture = Gesture::Create { g, tool, down: p, started: false, highlight: None };
                }
            }
        }
    }

    fn select_down(&mut self, doc: &mut Document, p: Point, m: Modifiers) {
        match doc.hover_target(p, self.zoom) {
            HoverTarget::Handle(HandleKind::Rotation) => {
                if let Some(g) = doc.begin_rotate(p) {
                    self.gesture = Gesture::Rotate(g);
                }
            }
            HoverTarget::Handle(handle) => {
                if let Some(g) = doc.begin_resize(handle, p) {
                    self.gesture = Gesture::Resize { g, handle };
                }
            }
            HoverTarget::LinearPoint { element, index } => {
                if let Some(g) = doc.begin_point_drag(&element, index, p) {
                    self.gesture = Gesture::PointDrag { g, highlight: None };
                }
            }
            HoverTarget::Element(id) => {
                let was_selected = doc.selection().contains(&id);
                if !was_selected {
                    if m.shift {
                        doc.toggle_selected(&id);
                    } else {
                        doc.set_selection(std::slice::from_ref(&id));
                    }
                }
                self.gesture =
                    Gesture::Press { down: p, hit: Some(id), was_selected, shift: m.shift, alt: m.alt, moved: None };
            }
            HoverTarget::SelectionBox => {
                self.gesture =
                    Gesture::Press { down: p, hit: None, was_selected: true, shift: m.shift, alt: m.alt, moved: None };
            }
            HoverTarget::Nothing => {
                if !m.shift {
                    doc.clear_selection();
                }
                self.gesture =
                    Gesture::BoxSelect { start: p, current: p, base: doc.selection().to_vec(), additive: m.shift };
            }
        }
    }

    /// The pointer moved with the primary button down. `pressure` is 0 to 1 when the device reports it.
    pub fn pointer_drag(&mut self, doc: &mut Document, p: Point, m: Modifiers, pressure: Option<f64>) {
        self.pointer = Some(p);
        let zoom = self.zoom;
        match &mut self.gesture {
            Gesture::None => {}
            Gesture::Press { down, alt, moved, .. } => {
                if moved.is_none() {
                    if *alt {
                        let ids = doc.selection().to_vec();
                        doc.duplicate(&ids, Point::new(0.0, 0.0));
                    }
                    *moved = doc.begin_move(*down);
                }
                if let Some(g) = moved {
                    doc.move_selection(g, p, m);
                }
            }
            Gesture::BoxSelect { start, current, base, additive } => {
                *current = p;
                let mut ids = if *additive { base.clone() } else { Vec::new() };
                add_unique(&mut ids, doc.elements_in_box(Rect::from_corners(*start, p)));
                doc.set_selection(&ids);
            }
            Gesture::Resize { g, .. } => doc.resize(g, p, m),
            Gesture::Rotate(g) => doc.rotate(g, p, m),
            Gesture::PointDrag { g, highlight } => *highlight = doc.drag_point(g, p, zoom, m),
            Gesture::Create { g, tool, down, started, highlight } => {
                // Arrows and lines wait for a real drag.
                if !*started && matches!(tool, Tool::Arrow | Tool::Line) && distance(*down, p) < LINE_START_THRESHOLD {
                    return;
                }
                *started = true;
                *highlight = doc.update_create(g, p, pressure, zoom, m);
            }
            Gesture::Erase { last, hits } => {
                add_unique(hits, doc.elements_hit_by_segment(*last, p, zoom));
                *last = p;
            }
        }
    }

    /// The primary button was released at `p`. `time` is in seconds.
    pub fn pointer_up(&mut self, doc: &mut Document, p: Point, m: Modifiers, time: f64) {
        self.pointer = Some(p);
        let zoom = self.zoom;
        match std::mem::replace(&mut self.gesture, Gesture::None) {
            Gesture::None => {}
            Gesture::BoxSelect { start, current, .. } => {
                if start == current {
                    self.last_click = Some((time, p));
                }
            }
            Gesture::Press { hit, was_selected, shift, moved, .. } => match moved {
                Some(g) => {
                    doc.finish_move(g);
                }
                None => {
                    // A click, not a drag: it may change the selection after all.
                    if let Some(id) = hit {
                        if shift && was_selected {
                            doc.toggle_selected(&id);
                        } else if !shift && was_selected && doc.selection().len() > 1 {
                            doc.set_selection(&[id]);
                        }
                    }
                    self.last_click = Some((time, p));
                }
            },
            Gesture::Resize { g, .. } => {
                doc.finish_resize(g);
            }
            Gesture::Rotate(g) => {
                doc.finish_rotate(g);
            }
            Gesture::PointDrag { g, .. } => {
                doc.finish_point_drag(g, zoom, m);
            }
            Gesture::Create { g, tool, .. } => {
                let kept = doc.finish_create(g, zoom, m);
                if kept.is_some() && !self.tool_lock && tool != Tool::Freedraw {
                    self.tool = Tool::Selection;
                }
            }
            Gesture::Erase { hits, .. } => {
                if !hits.is_empty() {
                    doc.delete(&hits);
                }
            }
        }
    }

    /// The pointer moved with no button down.
    pub fn pointer_hover(&mut self, doc: &Document, p: Point) {
        self.pointer = Some(p);
        self.hover = match self.tool {
            Tool::Selection | Tool::Text => doc.hover_target(p, self.zoom),
            _ => HoverTarget::Nothing,
        };
    }

    /// The pointer left the canvas.
    pub fn pointer_left(&mut self) {
        self.pointer = None;
        self.hover = HoverTarget::Nothing;
    }

    // ---- double click, text ----

    fn double_click(&mut self, doc: &mut Document, p: Point) {
        let hit = doc.element_at(p, self.zoom, false);
        self.edit_text_at(doc, hit, p);
    }

    /// Opens the text editor for what is at `p`: existing text, a shape or arrow's label, or a
    /// new standalone text.
    fn edit_text_at(&mut self, doc: &mut Document, hit: Option<String>, p: Point) {
        let Some(id) = hit else {
            self.begin_text(doc, TextTarget::New { at: p });
            return;
        };
        let kind = doc.element(&id).map(|e| e.kind.clone()).unwrap_or_default();
        let opened = if kind == "text" {
            self.begin_text(doc, TextTarget::Existing(id))
        } else {
            is_container_kind(&kind) && self.begin_text(doc, TextTarget::InContainer(id))
        };
        if !opened {
            self.begin_text(doc, TextTarget::New { at: p });
        }
    }

    fn text_tool_down(&mut self, doc: &mut Document, p: Point) {
        let hit = doc.element_at(p, self.zoom, false);
        self.edit_text_at(doc, hit, p);
    }

    /// Opens a text session. Returns whether the target could hold text.
    pub fn begin_text(&mut self, doc: &mut Document, target: TextTarget) -> bool {
        match doc.begin_text_edit(target) {
            Some(edit) => {
                let text = doc.text_edit_content(&edit);
                self.text = Some(TextSession { edit, applied: text.clone(), text, fresh: true });
                self.gesture = Gesture::None;
                true
            }
            None => false,
        }
    }

    /// Hands the editor's content to the document when it changed.
    pub fn sync_text(&mut self, doc: &mut Document) {
        if let Some(session) = &mut self.text
            && session.text != session.applied
        {
            doc.update_text_edit(&session.edit, &session.text);
            session.applied.clone_from(&session.text);
        }
    }

    /// Ends the text session, committing its content (empty text removes the element).
    pub fn finish_text(&mut self, doc: &mut Document) {
        let Some(session) = self.text.take() else { return };
        match doc.finish_text_edit(session.edit, &session.text) {
            Some(id) => doc.set_selection(&[id]),
            None => doc.clear_selection(),
        }
        if !self.tool_lock {
            self.tool = Tool::Selection;
        }
    }

    // ---- keyboard ----

    pub fn command(&mut self, doc: &mut Document, command: Command) {
        match command {
            Command::SetTool(tool) => self.set_tool(doc, tool),
            Command::ToggleLock => self.tool_lock = !self.tool_lock,
            Command::Escape => {
                if self.text.is_some() {
                    self.finish_text(doc);
                } else if self.is_dragging() {
                    self.cancel(doc);
                } else if self.tool != Tool::Selection {
                    self.set_tool(doc, Tool::Selection);
                } else {
                    doc.clear_selection();
                }
            }
            _ if self.is_dragging() || self.text.is_some() => {}
            Command::Delete => {
                doc.delete_selection();
            }
            Command::Duplicate => {
                doc.duplicate_selection();
            }
            Command::SelectAll => {
                if self.tool == Tool::Selection {
                    doc.select_all();
                }
            }
            Command::Undo => {
                doc.undo();
            }
            Command::Redo => {
                doc.redo();
            }
            Command::Nudge { dx, dy } => {
                doc.nudge(dx, dy);
            }
            Command::Enter => {
                if let [id] = doc.selection() {
                    let id = id.clone();
                    let kind = doc.element(&id).map(|e| e.kind.clone()).unwrap_or_default();
                    if kind == "text" {
                        self.begin_text(doc, TextTarget::Existing(id));
                    } else if is_container_kind(&kind) {
                        self.begin_text(doc, TextTarget::InContainer(id));
                    }
                }
            }
        }
    }

    // ---- presentation ----

    /// What the toolbar's hint line needs to know.
    pub fn hint_context(&self, doc: &Document) -> HintContext {
        let selected = doc.selection().len();
        let kind = match doc.selection() {
            [id] => doc.element(id).map(|e| e.kind.as_str()),
            _ => None,
        };
        let resizing_two_point_line = match doc.selection() {
            [id] => doc.element(id).is_some_and(|e| matches!(e.kind.as_str(), "line" | "arrow") && e.points.len() == 2),
            _ => false,
        };
        HintContext {
            tool: self.tool,
            multi_point: false,
            resizing: matches!(self.gesture, Gesture::Resize { .. } | Gesture::PointDrag { .. }),
            rotating: matches!(self.gesture, Gesture::Rotate(_)),
            editing_text: self.text.is_some(),
            selected,
            selected_is_text: kind == Some("text"),
            selected_is_linear: matches!(kind, Some("line" | "arrow")),
            selected_is_container: kind.is_some_and(|k| matches!(k, "rectangle" | "diamond" | "ellipse")),
            resizing_two_point_line,
            box_selecting: matches!(self.gesture, Gesture::BoxSelect { .. }),
            dragging: matches!(self.gesture, Gesture::Press { moved: Some(_), .. }),
            creating: matches!(self.gesture, Gesture::Create { .. }),
        }
    }

    /// The mouse cursor for the current tool, hover and gesture (`setCursorForShape` and the hover
    /// code in `App.tsx`). `ctrl` is whether Cmd/Ctrl is held, which suppresses the move cursor.
    pub fn cursor(&self, doc: &Document, ctrl: bool) -> Cursor {
        let handle_cursor = |kind: HandleKind| {
            let handle = match kind {
                HandleKind::N => Handle::N,
                HandleKind::S => Handle::S,
                HandleKind::E => Handle::E,
                HandleKind::W => Handle::W,
                HandleKind::NE => Handle::NE,
                HandleKind::NW => Handle::NW,
                HandleKind::SE => Handle::SE,
                HandleKind::SW => Handle::SW,
                HandleKind::Rotation => Handle::Rotation,
            };
            let (angle, flipped) = match doc.selection() {
                [id] => doc.element(id).map_or((0.0, false), |e| (e.angle, e.width * e.height < 0.0)),
                _ => (0.0, false),
            };
            Cursor::Icon(cursors::for_handle(handle, angle, flipped))
        };
        match &self.gesture {
            Gesture::Resize { handle, .. } => return handle_cursor(*handle),
            Gesture::Rotate(_) => return Cursor::Icon(CursorIcon::Grabbing),
            Gesture::Press { moved: Some(_), .. } => return Cursor::Icon(CursorIcon::Move),
            Gesture::Erase { .. } => return Cursor::Eraser,
            Gesture::Create { .. } => return Cursor::Icon(CursorIcon::Crosshair),
            _ => {}
        }
        match self.tool {
            Tool::Hand => Cursor::Icon(CursorIcon::Grab),
            Tool::Eraser => Cursor::Eraser,
            Tool::Selection => match &self.hover {
                HoverTarget::Handle(kind) => handle_cursor(*kind),
                HoverTarget::LinearPoint { .. } => Cursor::Icon(CursorIcon::PointingHand),
                HoverTarget::Element(_) | HoverTarget::SelectionBox if !ctrl => Cursor::Icon(CursorIcon::Move),
                _ => Cursor::Icon(CursorIcon::Default),
            },
            Tool::Text => match &self.hover {
                HoverTarget::Element(id) if doc.element(id).is_some_and(|e| e.kind == "text") => {
                    Cursor::Icon(CursorIcon::Text)
                }
                _ => Cursor::Icon(CursorIcon::Crosshair),
            },
            _ => Cursor::Icon(CursorIcon::Crosshair),
        }
    }
}

fn add_unique(into: &mut Vec<String>, more: Vec<String>) {
    let seen: HashSet<String> = into.iter().cloned().collect();
    into.extend(more.into_iter().filter(|id| !seen.contains(id)));
}
