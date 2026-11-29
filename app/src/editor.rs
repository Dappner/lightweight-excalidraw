//! The editing state machine: which tool is active, what the pointer is doing, and what the
//! keyboard commands do. It calls the editing core ([`excalidraw_edit::Document`]) for everything
//! about the document and draws nothing itself; the canvas turns egui input into the calls here and
//! [`crate::overlay`] draws what this state describes.
//!
//! The behaviour follows Excalidraw's `App.tsx` pointer handlers (`handleCanvasPointerDown`,
//! `onPointerMoveFromPointerDownHandler`, `onPointerUpFromPointerDownHandler`,
//! `handleCanvasDoubleClick`, `handleTextOnPointerDown`, `handleSelectionOnPointerDown`) for the
//! 0.18 line. Groups are selected whole; a double-click (or Cmd/Ctrl-click) enters a group so its
//! members can be picked one level at a time (see `excalidraw_edit::groups`); dragged with
//! Cmd/Ctrl held from the press, it box-selects instead of moving anything. Right-click selects
//! like `handleCanvasContextMenu`; a press on an element's link icon follows the link on release
//! (`redirectToLink`), and hovering the selected element shows its link (`Hyperlink.tsx`).

use std::collections::HashSet;

use eframe::egui::CursorIcon;
use excalidraw_edit::{
    CreateGesture, Document, HandleKind, HoverTarget, ImageError, ImagePlacement, ImageSource, Modifiers, MoveGesture,
    Point, PointDragGesture, Rect, ResizeGesture, RotateGesture, ShapeTool, TextEdit, TextTarget,
};

use crate::context_menu::MenuKind;
use crate::cursors::{self, Handle};
use crate::frame_name::FrameNameSession;
use crate::tool::{HintContext, Tool};

/// Arrows and lines only start once the pointer moved this far (`DRAGGING_THRESHOLD`, scene units),
/// so a click that wobbles doesn't leave a tiny arrow.
const LINE_START_THRESHOLD: f64 = 10.0;
/// Two clicks this close in time (seconds) and space (screen points) make a double click.
const DOUBLE_CLICK_TIME: f64 = 0.45;
const DOUBLE_CLICK_DISTANCE: f64 = 8.0;
/// `DRAGGING_THRESHOLD` (screen points): a press on a link icon that moved further is not a click.
const DRAGGING_THRESHOLD: f64 = 10.0;

/// What the pointer is doing between a press and the release.
#[derive(Debug)]
enum Gesture {
    None,
    /// Pressed on something selectable (or the selection box): becomes a move once the pointer
    /// moves, otherwise it's a click that may change the selection on release.
    Press {
        down: Point,
        hit: Option<String>,
        /// The press already put `hit` into the selection (`wasAddedToSelection`), so the
        /// release leaves the selection alone.
        added: bool,
        shift: bool,
        alt: bool,
        /// Cmd/Ctrl was held at the press (`withCmdOrCtrl`): the selection is not dragged, moving
        /// the pointer box-selects from the press instead.
        no_drag: bool,
        /// The press was inside the box of a multi-selection, as it was before the press
        /// (`hasHitCommonBoundingBoxOfSelectedElements`).
        in_selection_box: bool,
        moved: Option<MoveGesture>,
        /// The frame under the pointer while the selection is dragged (`frameToHighlight`).
        frame_highlight: Option<String>,
    },
    BoxSelect {
        start: Point,
        current: Point,
        /// Started by a Cmd/Ctrl press on an element or inside the selection box
        /// ([`Gesture::Press`] with `no_drag`).
        cmd: bool,
        /// The element that Cmd/Ctrl press was on (`pointerDownState.hit.element`).
        hit: Option<String>,
        /// The Cmd/Ctrl press was inside the box of a multi-selection, as it was before the press
        /// (`hasHitCommonBoundingBoxOfSelectedElements`).
        in_selection_box: bool,
        /// A move after a Cmd/Ctrl press went through the drag branch, which moves nothing but
        /// sets `drag.hasOccurred` (see [`Document::finish_cmd_box_select_at`]).
        dragged: bool,
        /// After a Cmd/Ctrl press, the frame under the pointer (`frameToHighlight`, set in the
        /// drag branch even though nothing is dragged).
        frame_highlight: Option<String>,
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
    /// Pressed on the link icon of `element`: released there without dragging, the link is
    /// followed.
    LinkPress {
        element: String,
        down: Point,
    },
}

/// The link popover of the one selected element (`showHyperlinkPopup`): showing its link
/// (`"info"`) or editing it (`"editor"`).
#[derive(Debug)]
pub struct LinkSession {
    pub element: String,
    pub editing: bool,
    /// The field's content while editing.
    pub text: String,
    /// Just opened for editing: the field still has to take the keyboard focus.
    pub fresh: bool,
    /// When the shown link hides, the pointer having moved away (seconds, egui time).
    pub hide_at: Option<f64>,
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
    /// Cmd+G.
    Group,
    /// Cmd+Shift+G.
    Ungroup,
    /// Cmd+Shift+L: lock or unlock the selection.
    ToggleElementLock,
    /// Cmd+K (or the context menu): add or edit the selected element's link.
    EditLink,
    /// Cmd+' (or the context menu): grid mode on or off.
    ToggleGrid,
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
    /// A frame's name being renamed (double-click on the name).
    pub frame_name: Option<FrameNameSession>,
    /// The canvas zoom, set before each batch of events; thresholds scale with it.
    pub zoom: f64,
    last_click: Option<(f64, Point)>,
    /// The press in progress is the second of a double click: it acts when released as a click.
    pending_double: bool,
    /// The last pointer position in scene units.
    pub pointer: Option<Point>,
    /// The element whose link icon is under the pointer.
    hover_link: Option<String>,
    /// The link popover, if open.
    pub link: Option<LinkSession>,
    /// An element whose link was clicked: the canvas follows it.
    pub follow: Option<String>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            tool: Tool::Selection,
            tool_lock: false,
            gesture: Gesture::None,
            hover: HoverTarget::Nothing,
            text: None,
            frame_name: None,
            zoom: 1.0,
            last_click: None,
            pending_double: false,
            pointer: None,
            hover_link: None,
            link: None,
            follow: None,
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
        Tool::Frame => ShapeTool::Frame,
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
        self.is_dragging() || self.text.is_some() || self.frame_name.is_some() || doc.has_pending_changes()
    }

    /// Ends renaming a frame, keeping what was typed.
    pub fn finish_frame_name(&mut self, doc: &mut Document) {
        if let Some(session) = self.frame_name.take() {
            doc.rename_frame(&session.frame, &session.text);
        }
    }

    pub fn is_editing_text(&self) -> bool {
        self.text.is_some()
    }

    /// The text element open in the editor, so the style panel can show its properties.
    pub fn editing_text_id(&self) -> Option<&str> {
        self.text.as_ref().map(|s| s.edit.id())
    }

    /// The selection rectangle being dragged, in scene units.
    pub fn box_select(&self) -> Option<Rect> {
        match &self.gesture {
            Gesture::BoxSelect { start, current, .. } => Some(Rect::from_corners(*start, *current)),
            _ => None,
        }
    }

    /// The frame the dragged selection would join if dropped now (draws the frame highlight).
    pub fn frame_highlight(&self) -> Option<&str> {
        match &self.gesture {
            Gesture::Press { moved: Some(_), frame_highlight, .. } | Gesture::BoxSelect { frame_highlight, .. } => {
                frame_highlight.as_deref()
            }
            _ => None,
        }
    }

    /// The frame being drawn, whose would-be children are highlighted (`elementsToHighlight`).
    pub fn frame_being_drawn(&self) -> Option<&str> {
        match &self.gesture {
            Gesture::Create { g, tool: Tool::Frame, started: true, .. } => Some(g.id()),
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
    #[cfg(test)]
    pub fn erasing(&self) -> &[String] {
        match &self.gesture {
            Gesture::Erase { hits, .. } => hits,
            _ => &[],
        }
    }

    /// The tool picked from the toolbar or a key. Drawing tools deselect, like Excalidraw.
    pub fn set_tool(&mut self, doc: &mut Document, tool: Tool) {
        if self.text.is_some() {
            self.finish_text(doc);
        }
        self.finish_frame_name(doc);
        if tool != Tool::Selection {
            // The popover hides when another tool is picked.
            self.finish_link(doc);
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
        self.frame_name = None;
        self.hover = HoverTarget::Nothing;
        self.hover_link = None;
        self.link = None;
        self.follow = None;
    }

    /// Abandons the gesture in progress, rolling back its changes.
    pub fn cancel(&mut self, doc: &mut Document) {
        if matches!(self.gesture, Gesture::Erase { .. }) {
            doc.set_erase_preview(&[]);
        }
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
        self.finish_frame_name(doc);
        self.finish_link(doc);
        let double = self.last_click.take().is_some_and(|(t, at)| {
            time - t <= DOUBLE_CLICK_TIME && distance(at, p) * self.zoom <= DOUBLE_CLICK_DISTANCE
        });
        match self.tool {
            Tool::Hand => {}
            Tool::Selection => {
                // Like the browser's `dblclick`, it fires on release, so press-and-drag after a click
                // still drags.
                self.pending_double = double;
                self.select_down(doc, p, m);
            }
            Tool::Text => self.text_tool_down(doc, p),
            Tool::Eraser => {
                let mut hits = Vec::new();
                add_unique(&mut hits, doc.with_outermost_groups(&doc.elements_hit_by_segment(p, p, self.zoom)));
                doc.set_erase_preview(&hits);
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
        let target = doc.hover_target(p, self.zoom);
        // A link icon (only unselected elements have one, so never over a handle of the selection).
        if !matches!(target, HoverTarget::Handle(_) | HoverTarget::LinearPoint { .. })
            && let Some(element) = doc.link_at(p, self.zoom)
        {
            self.pending_double = false;
            self.gesture = Gesture::LinkPress { element, down: p };
            return;
        }
        match target {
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
                // `handleSelectionOnPointerDown`
                let was_selected = doc.selection().contains(&id);
                let some_hit_selected = doc.hits_selected_element(p, self.zoom);
                let in_selection_box = doc.hits_selection_box(p, self.zoom);
                if !some_hit_selected && !m.shift && !in_selection_box {
                    doc.clear_selection_for_hit(Some(&id));
                }
                let mut added = false;
                if m.ctrl {
                    // Cmd/Ctrl drills down to the element, whatever its groups.
                    added = !was_selected;
                    doc.edit_group_for_element(&id);
                } else if !was_selected {
                    if doc
                        .editing_group()
                        .is_some_and(|g| doc.element(&id).is_some_and(|e| !e.group_ids.iter().any(|x| x == g)))
                    {
                        doc.clear_selection();
                    }
                    if !some_hit_selected && !in_selection_box {
                        doc.add_to_selection(&id);
                        added = true;
                    }
                }
                self.gesture = Gesture::Press {
                    down: p,
                    hit: Some(id),
                    added,
                    shift: m.shift,
                    alt: m.alt,
                    no_drag: m.ctrl,
                    in_selection_box,
                    moved: None,
                    frame_highlight: None,
                };
            }
            HoverTarget::SelectionBox => {
                self.gesture = Gesture::Press {
                    down: p,
                    hit: None,
                    added: false,
                    shift: m.shift,
                    alt: m.alt,
                    no_drag: m.ctrl,
                    in_selection_box: true,
                    moved: None,
                    frame_highlight: None,
                };
            }
            HoverTarget::Nothing => {
                if !m.shift {
                    doc.clear_selection();
                }
                self.gesture = Gesture::BoxSelect {
                    start: p,
                    current: p,
                    cmd: false,
                    hit: None,
                    in_selection_box: false,
                    dragged: false,
                    frame_highlight: None,
                };
            }
        }
    }

    /// The pointer moved with the primary button down. `pressure` is 0 to 1 when the device reports it.
    pub fn pointer_drag(&mut self, doc: &mut Document, p: Point, m: Modifiers, pressure: Option<f64>) {
        self.pointer = Some(p);
        let zoom = self.zoom;
        if let Gesture::Press { no_drag: true, down, hit, in_selection_box, .. } = &self.gesture {
            // `onPointerMoveFromPointerDownHandler`: with Cmd/Ctrl held at the press the drag
            // branch moves nothing ("prevent dragging even if we're no longer holding cmd/ctrl")
            // and does not return, so the `selectionElement` that every selection press creates
            // grows into a box selection from the press point.
            self.gesture = Gesture::BoxSelect {
                start: *down,
                current: *down,
                cmd: true,
                hit: hit.clone(),
                in_selection_box: *in_selection_box,
                dragged: false,
                frame_highlight: None,
            };
        }
        match &mut self.gesture {
            Gesture::None | Gesture::LinkPress { .. } => {}
            Gesture::Press { down, alt, moved, frame_highlight, .. } => {
                if moved.is_none() {
                    if *alt {
                        let ids = doc.selection().to_vec();
                        doc.duplicate(&ids, Point::new(0.0, 0.0));
                    }
                    *moved = doc.begin_move(*down, zoom);
                }
                if let Some(g) = moved {
                    doc.move_selection(g, p, m);
                    *frame_highlight = doc.frame_to_highlight(p);
                }
            }
            Gesture::BoxSelect { start, current, cmd, hit, in_selection_box, dragged, frame_highlight } => {
                *current = p;
                // The drag branch: entered while the press point is on a selected element or the
                // press was inside the selection box, before this move's box selection changes
                // the selection.
                if *cmd && (*in_selection_box || doc.hits_selected_element(*start, zoom)) {
                    *frame_highlight = doc.frame_to_highlight(p);
                    *dragged = true;
                }
                // The box selection, worked out from the selection as the previous move left it
                // (`prevState`), so with Shift what a box once took stays selected as it shrinks.
                // `shouldReuseSelection`: Shift, or nothing selected, keeps the selection; a
                // Cmd/Ctrl press on an element starts again from that element (with its groups)
                // on every move; otherwise the box alone decides.
                let mut reuse = true;
                if !m.shift && !doc.selection().is_empty() {
                    match hit.as_deref() {
                        Some(hit) => doc.set_selection(&[hit.to_string()]),
                        None => reuse = false,
                    }
                }
                let within = doc.elements_in_box(Rect::from_corners(*start, p));
                let mut ids = if reuse { doc.selection().to_vec() } else { Vec::new() };
                let boxed_something = !within.is_empty();
                add_unique(&mut ids, within);
                if let Some(hit) = hit.as_deref() {
                    // "if using ctrl/cmd, select the hitElement only if we haven't box-selected
                    // anything else" (it is dropped even if the box holds it).
                    if boxed_something {
                        ids.retain(|id| id != hit);
                    } else if !ids.iter().any(|id| id == hit) {
                        ids.push(hit.to_string());
                    }
                }
                if !reuse {
                    // Not reusing the selection also leaves the group being edited.
                    doc.clear_selection();
                }
                // `selectGroupsForSelectedElements`: whole groups, below the one being edited.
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
                // Groups are (un)erased whole.
                let touched = doc.with_outermost_groups(&doc.elements_hit_by_segment(*last, p, zoom));
                if m.alt {
                    // Alt takes elements back out of the marked set ("hold Alt to revert").
                    hits.retain(|id| !touched.contains(id));
                } else {
                    add_unique(hits, touched);
                }
                doc.set_erase_preview(hits);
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
            Gesture::BoxSelect { start, current, dragged, .. } => {
                if dragged {
                    doc.finish_cmd_box_select_at(p, zoom);
                }
                if start == current {
                    self.clicked(doc, p, time);
                }
            }
            Gesture::Press { hit, added, shift, moved, .. } => match moved {
                Some(g) => {
                    doc.finish_move_at(g, p);
                }
                None => {
                    // A click, not a drag: it may change the selection after all.
                    if let Some(id) = hit
                        && !added
                    {
                        if shift {
                            doc.toggle_selected(&id);
                        } else {
                            doc.set_selection(&[id]);
                        }
                    }
                    self.clicked(doc, p, time);
                }
            },
            Gesture::Resize { g, .. } => {
                doc.finish_resize(g, zoom);
            }
            Gesture::Rotate(g) => {
                doc.finish_rotate(g, zoom);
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
                doc.set_erase_preview(&[]);
                if !hits.is_empty() {
                    doc.delete(&hits);
                }
            }
            Gesture::LinkPress { element, down } => {
                // `redirectToLink`: pressed and released on the icon, without dragging.
                if distance(down, p) * zoom <= DRAGGING_THRESHOLD && doc.link_at(p, zoom).as_deref() == Some(&element) {
                    self.follow = Some(element);
                }
            }
        }
    }

    /// A press and release without dragging: the second of two quick ones is a double click.
    fn clicked(&mut self, doc: &mut Document, p: Point, time: f64) {
        if std::mem::take(&mut self.pending_double) {
            self.double_click(doc, p);
        } else {
            self.last_click = Some((time, p));
        }
    }

    /// The pointer moved with no button down.
    pub fn pointer_hover(&mut self, doc: &Document, p: Point) {
        self.pointer = Some(p);
        self.hover = match self.tool {
            Tool::Selection | Tool::Text => doc.hover_target(p, self.zoom),
            _ => HoverTarget::Nothing,
        };
        self.hover_link = if self.tool == Tool::Selection { doc.link_at(p, self.zoom) } else { None };
        // `handleCanvasPointerMove`: hovering the selected element that has a link shows it.
        if self.hover_link.is_none()
            && self.link.is_none()
            && self.tool == Tool::Selection
            && let Some(id) = doc.link_subject()
            && doc.element(&id).is_some_and(|e| e.link.as_deref().is_some_and(|l| !l.is_empty()))
            && doc.element_at(p, self.zoom, false).as_deref() == Some(id.as_str())
        {
            self.link =
                Some(LinkSession { element: id, editing: false, text: String::new(), fresh: false, hide_at: None });
        }
    }

    /// The pointer left the canvas.
    pub fn pointer_left(&mut self) {
        self.pointer = None;
        self.hover = HoverTarget::Nothing;
        self.hover_link = None;
    }

    /// The element whose link icon is under the pointer.
    pub fn hovered_link(&self) -> Option<&str> {
        self.hover_link.as_deref()
    }

    // ---- context menu ----

    /// A right-click at `p` (`handleCanvasContextMenu`): an element there (locked ones too) that
    /// isn't selected becomes the selection, with its groups; then the element menu is for that
    /// element or a press inside the selection, the canvas menu otherwise. `None` (no menu) during
    /// a drag.
    pub fn context_menu_at(&mut self, doc: &mut Document, p: Point) -> Option<MenuKind> {
        if self.is_dragging() {
            return None;
        }
        if self.text.is_some() {
            self.finish_text(doc);
        }
        self.finish_frame_name(doc);
        self.finish_link(doc);
        self.pointer = Some(p);
        let hit = doc.context_menu_target(p, self.zoom);
        let in_selection = !doc.selection().is_empty() && doc.hits_selection_box(p, self.zoom);
        if let Some(id) = &hit
            && !doc.selection().contains(id)
        {
            doc.set_selection(std::slice::from_ref(id));
        }
        Some(if hit.is_some() || in_selection { MenuKind::Element } else { MenuKind::Canvas })
    }

    // ---- links ----

    /// Opens the link editor for the one selected element (`actionLink`). Returns whether it
    /// did: not with zero or several elements selected, while text is edited or dragged, or when
    /// it is open already.
    pub fn open_link_editor(&mut self, doc: &mut Document) -> bool {
        if self.is_dragging() || self.text.is_some() || self.link.as_ref().is_some_and(|l| l.editing) {
            return false;
        }
        self.finish_frame_name(doc);
        let Some(element) = doc.link_subject() else { return false };
        let text = doc.element(&element).and_then(|e| e.link.clone()).unwrap_or_default();
        self.link = Some(LinkSession { element, editing: true, text, fresh: true, hide_at: None });
        true
    }

    /// Whether the link editor is open.
    pub fn is_editing_link(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.editing)
    }

    /// Keeps what was typed into the link editor (`handleSubmit`) and goes back to showing the
    /// link (`showHyperlinkPopup: "info"`).
    pub fn commit_link(&mut self, doc: &mut Document) {
        if let Some(session) = &mut self.link
            && session.editing
        {
            doc.set_link(&session.element, &session.text);
            session.editing = false;
            session.hide_at = None;
        }
    }

    /// Leaves the link editor without changing the link.
    pub fn cancel_link_edit(&mut self) {
        if let Some(session) = &mut self.link {
            session.editing = false;
            session.hide_at = None;
        }
    }

    /// Closes the popover, keeping what was typed into the editor (Excalidraw submits when the
    /// editor goes away).
    pub fn finish_link(&mut self, doc: &mut Document) {
        self.commit_link(doc);
        self.link = None;
    }

    /// The popover's Remove button (`handleRemove`): `link: null`, and the popover closes.
    pub fn remove_link(&mut self, doc: &mut Document) {
        if let Some(session) = self.link.take() {
            doc.set_link(&session.element, "");
        }
    }

    // ---- double click, text ----

    /// `handleCanvasDoubleClick`: on a member of a selected group, enter the group; else edit
    /// text there.
    fn double_click(&mut self, doc: &mut Document, p: Point) {
        // The name label of a frame: rename it (the label's own `onDoubleClick`).
        if let Some(frame) = doc.frame_name_at(p, self.zoom) {
            self.frame_name = FrameNameSession::new(doc, &frame);
            return;
        }
        if doc.enter_group_at(p, self.zoom) {
            return;
        }
        self.edit_text_at(doc, p);
    }

    /// Opens the text editor for what is at `p`, the way Excalidraw's `handleCanvasDoubleClick` and
    /// `handleTextOnPointerDown` do: existing text, else the label of the shape or arrow there
    /// (`getTextBindableContainerAtPosition`), else a new standalone text.
    fn edit_text_at(&mut self, doc: &mut Document, p: Point) {
        if let Some(id) = doc.element_at(p, self.zoom, false)
            && doc.element(&id).is_some_and(|e| e.kind == "text")
        {
            self.begin_text(doc, TextTarget::Existing(id));
            return;
        }
        let opened = match container_at(doc, p, self.zoom) {
            Some(container) => self.begin_text(doc, TextTarget::InContainer(container)),
            None => false,
        };
        if !opened {
            self.begin_text(doc, TextTarget::New { at: p });
        }
    }

    fn text_tool_down(&mut self, doc: &mut Document, p: Point) {
        self.edit_text_at(doc, p);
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
            _ if self.is_dragging() || self.text.is_some() || self.frame_name.is_some() => {}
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
            Command::Group => {
                doc.group_selection();
            }
            Command::Ungroup => {
                doc.ungroup_selection();
            }
            Command::ToggleElementLock => {
                doc.toggle_lock_selection();
            }
            Command::EditLink => {
                self.open_link_editor(doc);
            }
            Command::ToggleGrid => {
                doc.toggle_grid_mode();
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

    // ---- clipboard ----

    /// The selection as clipboard text (Cmd+C). `None` if there is nothing to copy just now.
    pub fn copy(&self, doc: &Document) -> Option<String> {
        if self.is_dragging() || self.text.is_some() {
            return None;
        }
        doc.copy_selection()
    }

    /// Copies the selection and deletes it (Cmd+X).
    pub fn cut(&mut self, doc: &mut Document) -> Option<String> {
        if self.is_dragging() || self.text.is_some() {
            return None;
        }
        doc.cut_selection()
    }

    /// Pastes clipboard text (Cmd+V) under the pointer, or at `fallback` (the middle of the
    /// canvas) when the pointer is elsewhere, and switches to the selection tool like Excalidraw.
    /// `plain` is Cmd+Shift+V: text stays one element.
    pub fn paste(&mut self, doc: &mut Document, clipboard: &str, fallback: Point, visible_width: f64, plain: bool) {
        if self.is_dragging() || self.text.is_some() {
            return;
        }
        let at = self.pointer.unwrap_or(fallback);
        if doc.paste(clipboard, at, visible_width, plain) && self.tool != Tool::Selection {
            let pasted = doc.selection().to_vec();
            self.set_tool(doc, Tool::Selection);
            doc.set_selection(&pasted);
        }
    }

    /// Pastes the clipboard's image under the pointer, or at `fallback` (the middle of the canvas).
    /// Like the image branch of `pasteFromClipboard`, the tool stays as it is. `Ok(false)` if
    /// nothing could be pasted just now.
    pub fn paste_image(
        &mut self,
        doc: &mut Document,
        source: ImageSource<'_>,
        fallback: Point,
        canvas_height: f64,
    ) -> Result<bool, ImageError> {
        if self.is_dragging() || self.text.is_some() {
            return Ok(false);
        }
        let at = self.pointer.unwrap_or(fallback);
        self.insert_image(doc, source, at, canvas_height, true).map(|id| id.is_some())
    }

    /// Inserts an image centred on `at` (a drop, or the image tool) and selects it; an open text
    /// editor is closed first. `into_frame`: join the frame under `at`. The new element's id, or
    /// `None` during a drag.
    pub fn insert_image(
        &mut self,
        doc: &mut Document,
        source: ImageSource<'_>,
        at: Point,
        canvas_height: f64,
        into_frame: bool,
    ) -> Result<Option<String>, ImageError> {
        if self.is_dragging() {
            return Ok(None);
        }
        self.finish_text(doc);
        let place = ImagePlacement { at, canvas_height, zoom: self.zoom, into_frame };
        doc.insert_image(source, place).map(Some)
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
            Tool::Selection if self.hover_link.is_some() => Cursor::Icon(CursorIcon::PointingHand),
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

/// `getTextBindableContainerAtPosition`: the one selected shape or arrow if exactly one is selected,
/// else the topmost shape whose bounding box holds `p` (even where it's transparent) or arrow
/// whose stroke is at `p`.
fn container_at(doc: &Document, p: Point, zoom: f64) -> Option<String> {
    if let [id] = doc.selection() {
        return doc.element(id).filter(|e| is_container_kind(&e.kind)).map(|e| e.id.clone());
    }
    for e in doc.elements().iter().rev().filter(|e| !e.is_deleted) {
        let hit = if e.kind == "arrow" {
            doc.hits_element(&e.id, p, zoom)
        } else {
            // Undo the element's rotation, then test its box.
            let (cx, cy) = (e.x + e.width / 2.0, e.y + e.height / 2.0);
            let (sin, cos) = (-e.angle).sin_cos();
            let (dx, dy) = (p.x - cx, p.y - cy);
            let (rx, ry) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
            rx > e.x && rx < e.x + e.width && ry > e.y && ry < e.y + e.height
        };
        if hit {
            return is_container_kind(&e.kind).then(|| e.id.clone());
        }
    }
    None
}

fn add_unique(into: &mut Vec<String>, more: Vec<String>) {
    let seen: HashSet<String> = into.iter().cloned().collect();
    into.extend(more.into_iter().filter(|id| !seen.contains(id)));
}

#[cfg(test)]
mod tests {
    use excalidraw_edit::Element;

    use super::*;

    const NONE: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };
    const SHIFT: Modifiers = Modifiers { shift: true, alt: false, ctrl: false };
    const ALT: Modifiers = Modifiers { shift: false, alt: true, ctrl: false };

    /// A drawing of filled 100 x 100 squares at the given x positions, ids "a", "b", ...
    pub(crate) fn drawing(xs: &[f64]) -> Document {
        drawing_with(xs, "#ffc9c9")
    }

    fn drawing_with(xs: &[f64], background: &str) -> Document {
        let elements: Vec<String> = xs
            .iter()
            .enumerate()
            .map(|(i, x)| {
                format!(
                    r##"{{"id":"{id}","type":"rectangle","x":{x},"y":0,"width":100,"height":100,"angle":0,
                    "strokeColor":"#1e1e1e","backgroundColor":"{background}","fillStyle":"solid","strokeWidth":2,
                    "strokeStyle":"solid","roughness":0,"opacity":100,"groupIds":[],"frameId":null,
                    "roundness":null,"seed":{seed},"version":1,"versionNonce":1,"isDeleted":false,
                    "boundElements":null,"updated":1,"link":null,"locked":false}}"##,
                    id = (b'a' + i as u8) as char,
                    background = background,
                    seed = i + 1
                )
            })
            .collect();
        let json =
            format!(r#"{{"type":"excalidraw","version":2,"elements":[{}],"appState":{{}}}}"#, elements.join(","));
        Document::load_str(&json).expect("test drawing parses")
    }

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    struct Rig {
        ed: Editor,
        doc: Document,
        time: f64,
        /// Seconds between presses.
        step: f64,
    }

    impl Rig {
        fn new(xs: &[f64]) -> Self {
            Self { ed: Editor::default(), doc: drawing(xs), time: 0.0, step: 1.0 }
        }

        fn down(&mut self, p: Point, m: Modifiers) {
            self.time += self.step;
            self.ed.pointer_down(&mut self.doc, p, m, self.time);
        }

        fn up(&mut self, p: Point, m: Modifiers) {
            self.ed.pointer_up(&mut self.doc, p, m, self.time);
        }

        fn click(&mut self, p: Point, m: Modifiers) {
            self.down(p, m);
            self.up(p, m);
        }

        fn drag(&mut self, from: Point, to: Point, m: Modifiers) {
            self.down(from, m);
            let mid = at((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
            self.ed.pointer_drag(&mut self.doc, mid, m, None);
            self.ed.pointer_drag(&mut self.doc, to, m, None);
            self.up(to, m);
        }

        fn selected(&self) -> Vec<String> {
            let mut ids = self.doc.selection().to_vec();
            ids.sort();
            ids
        }

        fn live(&self) -> Vec<&Element> {
            self.doc.elements().iter().filter(|e| !e.is_deleted).collect()
        }

        fn x_of(&self, id: &str) -> f64 {
            self.doc.element(id).unwrap().x
        }

        /// The centre of a transform handle of the current selection.
        fn handle(&self, kind: HandleKind) -> Point {
            let overlay = self.doc.selection_overlay(self.ed.zoom);
            let h = overlay.handles.handles.iter().find(|h| h.kind == kind).expect("handle shown");
            at(h.x + h.width / 2.0, h.y + h.height / 2.0)
        }
    }

    #[test]
    fn click_selects_the_element_and_shift_click_toggles() {
        let mut r = Rig::new(&[0.0, 200.0]);
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.selected(), ["a"]);
        r.click(at(250.0, 50.0), SHIFT);
        assert_eq!(r.selected(), ["a", "b"]);
        // Shift-click on a selected element deselects it on release.
        r.click(at(50.0, 50.0), SHIFT);
        assert_eq!(r.selected(), ["b"]);
        // A plain click on a selected element of a multi selection narrows it down.
        r.click(at(50.0, 50.0), SHIFT);
        r.click(at(250.0, 50.0), NONE);
        assert_eq!(r.selected(), ["b"]);
        // Empty canvas deselects.
        r.click(at(500.0, 500.0), NONE);
        assert!(r.selected().is_empty());
    }

    #[test]
    fn box_select_takes_fully_contained_elements_and_shift_adds() {
        let mut r = Rig::new(&[0.0, 200.0, 400.0]);
        r.drag(at(-20.0, -20.0), at(320.0, 120.0), NONE);
        assert_eq!(r.selected(), ["a", "b"]);
        assert!(!r.ed.is_dragging());
        // Partly covered doesn't count.
        r.drag(at(-20.0, -20.0), at(50.0, 120.0), NONE);
        assert!(r.selected().is_empty());
        r.click(at(450.0, 50.0), NONE);
        r.drag(at(-20.0, -20.0), at(120.0, 120.0), SHIFT);
        assert_eq!(r.selected(), ["a", "c"]);
    }

    #[test]
    fn dragging_moves_the_selection_and_is_one_undo_step() {
        let mut r = Rig::new(&[0.0]);
        r.drag(at(50.0, 50.0), at(150.0, 80.0), NONE);
        assert_eq!(r.x_of("a"), 100.0);
        assert_eq!(r.doc.element("a").unwrap().y, 30.0);
        assert!(r.doc.is_dirty());
        r.ed.command(&mut r.doc, Command::Undo);
        assert_eq!(r.x_of("a"), 0.0);
        r.ed.command(&mut r.doc, Command::Redo);
        assert_eq!(r.x_of("a"), 100.0);
    }

    #[test]
    fn cmd_click_selects_without_dragging() {
        let mut r = Rig::new(&[0.0]);
        let cmd = Modifiers { ctrl: true, ..NONE };
        r.drag(at(50.0, 50.0), at(250.0, 50.0), cmd);
        assert_eq!(r.selected(), ["a"]);
        assert_eq!(r.x_of("a"), 0.0, "held Cmd: the press only selects");
    }

    #[test]
    fn a_click_without_movement_changes_nothing() {
        let mut r = Rig::new(&[0.0]);
        let before = r.doc.revision();
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.doc.revision(), before, "selecting is not an edit");
        assert!(!r.doc.can_undo());
    }

    #[test]
    fn escape_cancels_a_drag() {
        let mut r = Rig::new(&[0.0]);
        r.down(at(50.0, 50.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(150.0, 50.0), NONE, None);
        assert_eq!(r.x_of("a"), 100.0);
        r.ed.command(&mut r.doc, Command::Escape);
        assert_eq!(r.x_of("a"), 0.0);
        assert!(!r.ed.is_dragging());
        // The release after the escape does nothing.
        r.up(at(150.0, 50.0), NONE);
        assert_eq!(r.x_of("a"), 0.0);
    }

    #[test]
    fn alt_drag_duplicates_and_moves_the_copy() {
        let mut r = Rig::new(&[0.0]);
        r.drag(at(50.0, 50.0), at(250.0, 50.0), ALT);
        assert_eq!(r.live().len(), 2);
        assert_eq!(r.x_of("a"), 0.0, "the original stays");
        assert_eq!(r.selected().len(), 1);
        assert_ne!(r.selected()[0], "a");
        assert_eq!(r.x_of(&r.selected()[0]), 200.0);
        r.ed.command(&mut r.doc, Command::Undo);
        assert_eq!(r.live().len(), 1, "one undo removes the copy");
    }

    #[test]
    fn dragging_a_handle_resizes() {
        let mut r = Rig::new(&[0.0]);
        r.click(at(50.0, 50.0), NONE);
        let se = r.handle(HandleKind::SE);
        r.drag(se, at(se.x + 50.0, se.y + 30.0), NONE);
        let a = r.doc.element("a").unwrap();
        assert_eq!((a.x, a.y), (0.0, 0.0));
        assert!((a.width - 150.0).abs() < 1e-6 && (a.height - 130.0).abs() < 1e-6, "{}x{}", a.width, a.height);
        // Shift keeps the aspect ratio.
        r.ed.command(&mut r.doc, Command::Undo);
        r.click(at(50.0, 50.0), NONE);
        let se = r.handle(HandleKind::SE);
        r.drag(se, at(se.x + 100.0, se.y + 10.0), SHIFT);
        let a = r.doc.element("a").unwrap();
        assert!((a.width / a.height - 1.0).abs() < 1e-6, "{}x{}", a.width, a.height);
    }

    #[test]
    fn dragging_the_rotation_handle_rotates() {
        let mut r = Rig::new(&[0.0]);
        r.click(at(50.0, 50.0), NONE);
        let rot = r.handle(HandleKind::Rotation);
        // The handle is above the centre (50, 50): move it to the right of the centre, a quarter turn.
        r.drag(rot, at(50.0 + 200.0, 50.0), NONE);
        let angle = r.doc.element("a").unwrap().angle;
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-6, "{angle}");
        // Shift snaps to 15 degrees.
        r.ed.command(&mut r.doc, Command::Undo);
        r.click(at(50.0, 50.0), NONE);
        let rot = r.handle(HandleKind::Rotation);
        r.drag(rot, at(50.0 + 200.0, 50.0 - 40.0), SHIFT);
        let degrees = r.doc.element("a").unwrap().angle.to_degrees();
        assert!((degrees / 15.0 - (degrees / 15.0).round()).abs() < 1e-6, "{degrees}");
    }

    fn drag_with(r: &mut Rig, tool: Tool, from: Point, to: Point) {
        r.ed.command(&mut r.doc, Command::SetTool(tool));
        r.drag(from, to, NONE);
    }

    #[test]
    fn every_shape_tool_creates_its_element_and_returns_to_selection() {
        let mut r = Rig::new(&[]);
        for (tool, kind) in [
            (Tool::Rectangle, "rectangle"),
            (Tool::Diamond, "diamond"),
            (Tool::Ellipse, "ellipse"),
            (Tool::Arrow, "arrow"),
            (Tool::Line, "line"),
        ] {
            let before = r.live().len();
            drag_with(&mut r, tool, at(10.0, 10.0), at(140.0, 90.0));
            assert_eq!(r.live().len(), before + 1, "{kind}");
            let made = r.live().last().unwrap().kind.clone();
            assert_eq!(made, kind);
            assert_eq!(r.ed.tool, Tool::Selection, "back to selection after {kind}");
            assert_eq!(r.selected().len(), 1, "the new element is selected");
        }
        // One undo step per element.
        r.ed.command(&mut r.doc, Command::Undo);
        assert_eq!(r.live().len(), 4);
    }

    #[test]
    fn freedraw_stays_active_and_records_points() {
        let mut r = Rig::new(&[]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Freedraw));
        r.down(at(10.0, 10.0), NONE);
        for i in 1..20 {
            r.ed.pointer_drag(
                &mut r.doc,
                at(10.0 + f64::from(i) * 5.0, 10.0 + f64::from(i % 4) * 6.0),
                NONE,
                Some(0.5),
            );
        }
        r.up(at(105.0, 10.0), NONE);
        let stroke = r.live().last().cloned().expect("a stroke");
        assert_eq!(stroke.kind, "freedraw");
        assert!(stroke.points.len() > 10);
        assert_eq!(r.ed.tool, Tool::Freedraw);
    }

    #[test]
    fn tool_lock_keeps_the_tool() {
        let mut r = Rig::new(&[]);
        r.ed.command(&mut r.doc, Command::ToggleLock);
        drag_with(&mut r, Tool::Rectangle, at(0.0, 0.0), at(50.0, 50.0));
        assert_eq!(r.ed.tool, Tool::Rectangle);
        r.drag(at(100.0, 0.0), at(150.0, 50.0), NONE);
        assert_eq!(r.live().len(), 2);
    }

    #[test]
    fn a_click_with_a_shape_tool_makes_nothing() {
        let mut r = Rig::new(&[]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Rectangle));
        r.click(at(30.0, 30.0), NONE);
        assert!(r.live().is_empty());
        assert_eq!(r.ed.tool, Tool::Rectangle, "the tool stays: nothing was drawn");
        // A wobbly click with the arrow doesn't leave a stub either.
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Arrow));
        r.down(at(30.0, 30.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(33.0, 31.0), NONE, None);
        r.up(at(33.0, 31.0), NONE);
        assert!(r.live().is_empty());
    }

    #[test]
    fn the_text_tool_places_text_and_empty_text_leaves_nothing() {
        let mut r = Rig::new(&[]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Text));
        r.click(at(40.0, 60.0), NONE);
        assert!(r.ed.is_editing_text());
        r.ed.text.as_mut().unwrap().text = "Hello".into();
        r.ed.sync_text(&mut r.doc);
        r.ed.finish_text(&mut r.doc);
        assert!(!r.ed.is_editing_text());
        let live = r.live();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].kind, "text");
        assert_eq!(live[0].text, "Hello");
        assert_eq!((live[0].x, live[0].y), (40.0, 60.0));
        assert_eq!(r.ed.tool, Tool::Selection);
        assert_eq!(r.selected().len(), 1);

        // Nothing typed: nothing created.
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Text));
        r.click(at(300.0, 300.0), NONE);
        r.ed.finish_text(&mut r.doc);
        assert_eq!(r.live().len(), 1);
    }

    #[test]
    fn double_click_on_empty_canvas_creates_text_and_on_a_shape_labels_it() {
        let mut r = Rig::new(&[0.0]);
        r.step = 0.1;
        r.click(at(400.0, 400.0), NONE);
        r.click(at(400.0, 400.0), NONE);
        assert!(r.ed.is_editing_text(), "double click on empty canvas");
        r.ed.text.as_mut().unwrap().text = "Free".into();
        r.ed.finish_text(&mut r.doc);
        assert_eq!(r.live().iter().filter(|e| e.kind == "text").count(), 1);

        r.ed.command(&mut r.doc, Command::Escape);
        r.step = 1.0;
        r.click(at(500.0, 500.0), NONE);
        r.step = 0.1;
        r.click(at(50.0, 50.0), NONE);
        r.click(at(50.0, 50.0), NONE);
        assert!(r.ed.is_editing_text(), "double click on a shape");
        r.ed.text.as_mut().unwrap().text = "Label".into();
        r.ed.sync_text(&mut r.doc);
        r.ed.finish_text(&mut r.doc);
        let label = r.doc.bound_text("a").expect("the shape got a bound label");
        assert_eq!(label.text.replace('\n', " "), "Label");
        assert_eq!(r.selected(), ["a"], "the container is selected afterwards");
    }

    #[test]
    fn double_click_inside_an_empty_shape_labels_it_too() {
        let mut r = Rig::new(&[]);
        r.doc = drawing_with(&[0.0], "transparent");
        r.step = 0.1;
        // The middle of a transparent rectangle isn't a hit for selecting...
        r.click(at(50.0, 50.0), NONE);
        assert!(r.selected().is_empty());
        // ...but a double click there still puts the text inside the shape, as in Excalidraw.
        r.ed.finish_text(&mut r.doc);
        r.step = 1.0;
        r.click(at(300.0, 300.0), NONE);
        r.step = 0.1;
        r.click(at(50.0, 50.0), NONE);
        r.click(at(50.0, 50.0), NONE);
        assert!(r.ed.is_editing_text());
        r.ed.text.as_mut().unwrap().text = "In".into();
        r.ed.sync_text(&mut r.doc);
        r.ed.finish_text(&mut r.doc);
        assert!(r.doc.bound_text("a").is_some());
        assert_eq!(r.live().iter().filter(|e| e.kind == "text").count(), 1);
    }

    #[test]
    fn enter_edits_the_selected_shapes_text() {
        let mut r = Rig::new(&[0.0]);
        r.click(at(50.0, 50.0), NONE);
        r.ed.command(&mut r.doc, Command::Enter);
        assert!(r.ed.is_editing_text());
        r.ed.command(&mut r.doc, Command::Escape);
        assert!(!r.ed.is_editing_text(), "Escape commits and closes the editor");
    }

    #[test]
    fn delete_duplicate_nudge_and_undo() {
        let mut r = Rig::new(&[0.0, 200.0]);
        r.click(at(50.0, 50.0), NONE);
        r.ed.command(&mut r.doc, Command::Nudge { dx: 1.0, dy: 0.0 });
        r.ed.command(&mut r.doc, Command::Nudge { dx: 5.0, dy: 0.0 });
        assert_eq!(r.x_of("a"), 6.0);
        r.ed.command(&mut r.doc, Command::Duplicate);
        assert_eq!(r.live().len(), 3);
        assert_eq!(r.selected().len(), 1, "the copy is selected");
        r.ed.command(&mut r.doc, Command::Delete);
        assert_eq!(r.live().len(), 2);
        assert!(r.selected().is_empty());
        r.ed.command(&mut r.doc, Command::Undo);
        assert_eq!(r.live().len(), 3, "undo brings the copy back");
        r.ed.command(&mut r.doc, Command::Undo);
        assert_eq!(r.live().len(), 2, "undo removes the duplicate");
        r.ed.command(&mut r.doc, Command::Redo);
        assert_eq!(r.live().len(), 3);
    }

    #[test]
    fn select_all_and_escape() {
        let mut r = Rig::new(&[0.0, 200.0, 400.0]);
        r.ed.command(&mut r.doc, Command::SelectAll);
        assert_eq!(r.selected(), ["a", "b", "c"]);
        r.ed.command(&mut r.doc, Command::Escape);
        assert!(r.selected().is_empty());
        // Escape with a drawing tool goes back to the selection tool first.
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Ellipse));
        r.ed.command(&mut r.doc, Command::Escape);
        assert_eq!(r.ed.tool, Tool::Selection);
    }

    #[test]
    fn the_eraser_marks_while_dragging_and_deletes_on_release() {
        let mut r = Rig::new(&[0.0, 200.0, 400.0]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Eraser));
        r.down(at(50.0, 50.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(250.0, 50.0), NONE, None);
        assert_eq!(r.ed.erasing().len(), 2, "marked, not yet deleted");
        assert_eq!(r.live().len(), 3);
        r.up(at(250.0, 50.0), NONE);
        assert_eq!(r.live().len(), 1);
        assert_eq!(r.live()[0].id, "c");
        r.ed.command(&mut r.doc, Command::Undo);
        assert_eq!(r.live().len(), 3, "one undo for the whole stroke");
    }

    #[test]
    fn alt_while_erasing_unmarks_elements() {
        let mut r = Rig::new(&[0.0, 200.0, 400.0]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Eraser));
        r.down(at(50.0, 50.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(450.0, 50.0), NONE, None);
        assert_eq!(r.ed.erasing().len(), 3);
        // Going back with Alt held takes what it passes over (the last and the middle one) out again.
        r.ed.pointer_drag(&mut r.doc, at(250.0, 50.0), ALT, None);
        assert_eq!(r.ed.erasing(), ["a"]);
        r.up(at(250.0, 50.0), ALT);
        let ids: Vec<_> = r.live().iter().map(|e| e.id.clone()).collect();
        assert_eq!(ids, ["b", "c"]);
    }

    #[test]
    fn dragging_an_arrow_end_point_moves_only_that_end() {
        let mut r = Rig::new(&[]);
        drag_with(&mut r, Tool::Arrow, at(0.0, 0.0), at(200.0, 0.0));
        let id = r.selected()[0].clone();
        let end = r.doc.selection_overlay(1.0).linear_handles.last().expect("end handle").point;
        assert!((end.x - 200.0).abs() < 1.0);
        r.drag(end, at(200.0, 120.0), NONE);
        let arrow = r.doc.element(&id).unwrap();
        let last = arrow.points.last().unwrap();
        assert!((arrow.x + last[0] - 200.0).abs() < 1.0 && (arrow.y + last[1] - 120.0).abs() < 1.0, "{last:?}");
        r.ed.command(&mut r.doc, Command::Undo);
        let arrow = r.doc.element(&id).unwrap();
        assert!((arrow.points.last().unwrap()[1]).abs() < 1.0, "undone");
    }

    #[test]
    fn dropping_an_arrow_end_on_a_shape_binds_it_and_the_arrow_follows() {
        let mut r = Rig::new(&[300.0]);
        drag_with(&mut r, Tool::Arrow, at(0.0, 50.0), at(200.0, 50.0));
        let id = r.selected()[0].clone();
        let end = r.doc.selection_overlay(1.0).linear_handles.last().unwrap().point;
        r.drag(end, at(290.0, 50.0), NONE);
        let bound = r.doc.element(&id).unwrap().end_binding.clone();
        assert_eq!(bound.map(|b| b.element_id), Some("a".to_string()));
        // Move the rectangle: the arrow end follows.
        r.click(at(350.0, 50.0), NONE);
        r.drag(at(350.0, 50.0), at(350.0, 250.0), NONE);
        let arrow = r.doc.element(&id).unwrap();
        let last = arrow.points.last().unwrap();
        assert!(arrow.y + last[1] > 150.0, "the arrow's end moved down with the shape: {last:?}");
    }

    #[test]
    fn the_hand_tool_never_touches_the_document() {
        let mut r = Rig::new(&[0.0]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Hand));
        r.drag(at(50.0, 50.0), at(150.0, 50.0), NONE);
        assert_eq!(r.x_of("a"), 0.0);
        assert!(!r.doc.is_dirty());
    }

    #[test]
    fn choosing_a_drawing_tool_deselects() {
        let mut r = Rig::new(&[0.0]);
        r.click(at(50.0, 50.0), NONE);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Rectangle));
        assert!(r.selected().is_empty());
    }

    #[test]
    fn cursors_follow_the_hover_and_the_tool() {
        let mut r = Rig::new(&[0.0]);
        r.ed.pointer_hover(&r.doc, at(50.0, 50.0));
        assert_eq!(r.ed.cursor(&r.doc, false), Cursor::Icon(CursorIcon::Move));
        assert_eq!(r.ed.cursor(&r.doc, true), Cursor::Icon(CursorIcon::Default), "Cmd suppresses the move cursor");
        r.ed.pointer_hover(&r.doc, at(500.0, 500.0));
        assert_eq!(r.ed.cursor(&r.doc, false), Cursor::Icon(CursorIcon::Default));
        r.click(at(50.0, 50.0), NONE);
        let se = r.handle(HandleKind::SE);
        r.ed.pointer_hover(&r.doc, se);
        assert_eq!(r.ed.cursor(&r.doc, false), Cursor::Icon(CursorIcon::ResizeNwSe));
        let rot = r.handle(HandleKind::Rotation);
        r.ed.pointer_hover(&r.doc, rot);
        assert_eq!(r.ed.cursor(&r.doc, false), Cursor::Icon(CursorIcon::Grab));
        for (tool, icon) in [
            (Tool::Rectangle, Cursor::Icon(CursorIcon::Crosshair)),
            (Tool::Text, Cursor::Icon(CursorIcon::Crosshair)),
            (Tool::Hand, Cursor::Icon(CursorIcon::Grab)),
            (Tool::Eraser, Cursor::Eraser),
        ] {
            r.ed.command(&mut r.doc, Command::SetTool(tool));
            assert_eq!(r.ed.cursor(&r.doc, false), icon, "{tool:?}");
        }
    }

    /// Squares at `xs` (ids "a", "b", ...) where the first `n` share group "g" (inside "outer"
    /// when `nested`).
    fn grouped(xs: &[f64], n: usize, nested: bool) -> Rig {
        let mut r = Rig::new(xs);
        let groups = if nested { r#"["g","outer"]"# } else { r#"["g"]"# };
        let mut json = r.doc.serialize().unwrap();
        for i in 0..n {
            let id = (b'a' + i as u8) as char;
            let start = json.find(&format!(r#""id":"{id}""#)).unwrap();
            let at = start + json[start..].find(r#""groupIds":[]"#).unwrap();
            json.replace_range(at..at + r#""groupIds":[]"#.len(), &format!(r#""groupIds":{groups}"#));
        }
        r.doc = Document::load_str(&json).unwrap();
        r
    }

    #[test]
    fn clicking_a_grouped_element_selects_and_drags_the_whole_group() {
        let mut r = grouped(&[0.0, 200.0, 400.0], 2, false);
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.selected(), ["a", "b"]);
        r.drag(at(250.0, 50.0), at(250.0, 150.0), NONE);
        assert_eq!((r.doc.element("a").unwrap().y, r.doc.element("b").unwrap().y), (100.0, 100.0));
        assert_eq!(r.doc.element("c").unwrap().y, 0.0);
        // Box selecting part of a group takes all of it.
        r.click(at(800.0, 800.0), NONE);
        r.drag(at(-20.0, -20.0), at(120.0, 220.0), NONE);
        assert_eq!(r.selected(), ["a", "b"]);
    }

    #[test]
    fn double_click_enters_the_group_and_a_click_outside_leaves_it() {
        let mut r = grouped(&[0.0, 200.0, 400.0], 2, true);
        r.step = 0.1;
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.selected(), ["a", "b"]);
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.doc.editing_group(), Some("outer"), "first level");
        assert!(!r.ed.is_editing_text(), "the double click entered the group instead of adding text");
        assert_eq!(r.selected(), ["a", "b"], "`g`, one level down, is selected");
        // Another double click goes one more level down.
        r.click(at(50.0, 50.0), NONE);
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.doc.editing_group(), Some("g"));
        assert_eq!(r.selected(), ["a"]);
        r.step = 1.0;
        // Another member of the edited group is picked on its own, and can be dragged alone.
        r.click(at(250.0, 50.0), NONE);
        assert_eq!(r.selected(), ["b"]);
        assert_eq!(r.doc.editing_group(), Some("g"));
        r.drag(at(250.0, 50.0), at(250.0, 80.0), NONE);
        assert_eq!((r.doc.element("a").unwrap().y, r.doc.element("b").unwrap().y), (0.0, 30.0));
        // Clicking outside the group leaves it.
        r.click(at(450.0, 50.0), NONE);
        assert_eq!(r.doc.editing_group(), None);
        assert_eq!(r.selected(), ["c"]);
        r.click(at(50.0, 50.0), NONE);
        assert_eq!(r.selected(), ["a", "b"]);
    }

    #[test]
    fn cmd_click_selects_one_member_of_a_group() {
        let mut r = grouped(&[0.0, 200.0], 2, false);
        r.click(at(50.0, 50.0), Modifiers { ctrl: true, ..NONE });
        assert_eq!(r.selected(), ["a"]);
        assert_eq!(r.doc.editing_group(), Some("g"));
    }

    #[test]
    fn shift_click_toggles_whole_groups() {
        let mut r = grouped(&[0.0, 200.0, 400.0], 2, false);
        r.click(at(450.0, 50.0), NONE);
        r.click(at(50.0, 50.0), SHIFT);
        assert_eq!(r.selected(), ["a", "b", "c"]);
        r.click(at(250.0, 50.0), SHIFT);
        assert_eq!(r.selected(), ["c"]);
    }

    #[test]
    fn group_and_ungroup_commands() {
        let mut r = Rig::new(&[0.0, 200.0, 400.0]);
        r.ed.command(&mut r.doc, Command::SelectAll);
        r.ed.command(&mut r.doc, Command::Group);
        let g = r.doc.element("a").unwrap().group_ids.clone();
        assert_eq!(g.len(), 1);
        r.click(at(800.0, 800.0), NONE);
        r.click(at(450.0, 50.0), NONE);
        assert_eq!(r.selected(), ["a", "b", "c"], "a click selects the new group");
        r.ed.command(&mut r.doc, Command::Ungroup);
        assert!(r.doc.element("a").unwrap().group_ids.is_empty());
        r.click(at(800.0, 800.0), NONE);
        r.click(at(450.0, 50.0), NONE);
        assert_eq!(r.selected(), ["c"]);
    }

    #[test]
    fn the_eraser_takes_the_whole_group() {
        let mut r = grouped(&[0.0, 200.0, 400.0], 2, false);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Eraser));
        r.click(at(50.0, 50.0), NONE);
        let ids: Vec<_> = r.live().iter().map(|e| e.id.clone()).collect();
        assert_eq!(ids, ["c"]);
    }

    #[test]
    fn the_frame_tool_draws_a_frame_around_elements() {
        let mut r = Rig::new(&[50.0, 500.0]);
        r.ed.command(&mut r.doc, Command::SetTool(Tool::Frame));
        r.down(at(0.0, -20.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(200.0, 150.0), NONE, None);
        let drawn = r.ed.frame_being_drawn().map(str::to_string).expect("a frame is being drawn");
        assert_eq!(r.doc.elements_in_resizing_frame(&drawn), ["a"], "highlighted while drawing");
        r.up(at(200.0, 150.0), NONE);
        let frame = r.live().last().map(|e| (*e).clone()).unwrap();
        assert_eq!(frame.kind, "frame");
        assert_eq!(r.ed.tool, Tool::Selection);
        assert_eq!(r.selected(), std::slice::from_ref(&frame.id));
        assert_eq!(r.doc.element("a").unwrap().frame_id.as_deref(), Some(frame.id.as_str()));
        assert_eq!(r.doc.element("b").unwrap().frame_id, None);
        // Dragging `b` in shows the frame highlight and makes it a child.
        r.click(at(550.0, 50.0), NONE);
        r.down(at(550.0, 50.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(150.0, 60.0), NONE, None);
        assert_eq!(r.ed.frame_highlight(), Some(frame.id.as_str()));
        r.up(at(150.0, 60.0), NONE);
        assert_eq!(r.ed.frame_highlight(), None);
        assert_eq!(r.doc.element("b").unwrap().frame_id.as_deref(), Some(frame.id.as_str()));
    }

    #[test]
    fn hints_reflect_the_selection_and_gestures() {
        let mut r = Rig::new(&[0.0]);
        r.click(at(50.0, 50.0), NONE);
        let hint = crate::tool::hint(&r.ed.hint_context(&r.doc));
        assert_eq!(hint.as_deref(), Some("Press enter to add text"));
        let se = r.handle(HandleKind::SE);
        r.down(se, NONE);
        let hint = crate::tool::hint(&r.ed.hint_context(&r.doc));
        assert!(hint.unwrap().contains("hold ALT to resize from the center"));
        r.up(se, NONE);
    }

    #[test]
    fn right_click_selects_like_handle_canvas_context_menu() {
        let mut r = Rig::new(&[0.0, 200.0, 400.0]);
        r.doc.set_selection(&["a".into(), "b".into()]);
        r.doc.group_selection();
        r.doc.clear_selection();
        // On a grouped element: the whole group, and the element menu.
        assert_eq!(r.ed.context_menu_at(&mut r.doc, at(50.0, 50.0)), Some(MenuKind::Element));
        assert_eq!(r.selected(), ["a", "b"]);
        // Inside the selection but on no element: still the element menu, selection kept.
        assert_eq!(r.ed.context_menu_at(&mut r.doc, at(150.0, 50.0)), Some(MenuKind::Element));
        assert_eq!(r.selected(), ["a", "b"]);
        // On another element: it alone.
        assert_eq!(r.ed.context_menu_at(&mut r.doc, at(450.0, 50.0)), Some(MenuKind::Element));
        assert_eq!(r.selected(), ["c"]);
        // On empty canvas: the canvas menu; the selection is left alone.
        assert_eq!(r.ed.context_menu_at(&mut r.doc, at(800.0, 800.0)), Some(MenuKind::Canvas));
        assert_eq!(r.selected(), ["c"]);
        // Not in the middle of a drag.
        r.down(at(450.0, 50.0), NONE);
        assert_eq!(r.ed.context_menu_at(&mut r.doc, at(50.0, 50.0)), None);
        r.up(at(450.0, 50.0), NONE);
    }

    #[test]
    fn a_click_on_a_link_icon_follows_the_link_without_selecting() {
        let mut r = Rig::new(&[0.0]);
        r.doc.set_link("a", "https://excalidraw.com");
        let icon = r.doc.link_icon("a", 1.0).unwrap().rect.center();
        r.ed.pointer_hover(&r.doc, icon);
        assert_eq!(r.ed.hovered_link(), Some("a"));
        assert_eq!(r.ed.cursor(&r.doc, false), Cursor::Icon(CursorIcon::PointingHand));
        r.click(icon, NONE);
        assert_eq!(r.ed.follow.take().as_deref(), Some("a"));
        assert!(r.selected().is_empty());
        // Dragged off the icon: not a click.
        r.drag(icon, at(icon.x + 40.0, icon.y + 40.0), NONE);
        assert_eq!(r.ed.follow, None);
        // Selected, the element has no icon to click (its resize handle is there).
        r.click(at(50.0, 50.0), NONE);
        r.click(icon, NONE);
        assert_eq!(r.ed.follow, None);
    }

    #[test]
    fn the_link_editor_opens_for_one_element_and_commits_or_cancels() {
        let mut r = Rig::new(&[0.0, 200.0]);
        assert!(!r.ed.open_link_editor(&mut r.doc), "nothing selected");
        r.ed.command(&mut r.doc, Command::SelectAll);
        assert!(!r.ed.open_link_editor(&mut r.doc), "two selected");
        r.click(at(50.0, 50.0), NONE);
        r.ed.command(&mut r.doc, Command::EditLink);
        assert!(r.ed.is_editing_link());
        r.ed.link.as_mut().unwrap().text = "excalidraw.com".into();
        r.ed.cancel_link_edit();
        assert_eq!(r.doc.element("a").unwrap().link, None, "cancelled");
        r.ed.command(&mut r.doc, Command::EditLink);
        r.ed.link.as_mut().unwrap().text = "excalidraw.com".into();
        // A press on the canvas keeps what was typed.
        r.click(at(500.0, 500.0), NONE);
        assert_eq!(r.doc.element("a").unwrap().link.as_deref(), Some("excalidraw.com"));
        assert!(r.ed.link.is_none());
    }

    const CMD: Modifiers = Modifiers { shift: false, alt: false, ctrl: true };

    /// `(id, kind, x, y, size, frame)`.
    type Square<'a> = (&'a str, &'a str, f64, f64, f64, Option<&'a str>);

    /// A drawing of squares, back to front; rectangles are filled, frames transparent.
    fn scene(items: &[Square]) -> Rig {
        let elements: Vec<String> = items
            .iter()
            .enumerate()
            .map(|(i, (id, kind, x, y, size, frame))| {
                let background = if *kind == "frame" { "transparent" } else { "#ffc9c9" };
                let frame = frame.map_or("null".to_string(), |f| format!("\"{f}\""));
                format!(
                    r##"{{"id":"{id}","type":"{kind}","x":{x},"y":{y},"width":{size},"height":{size},"angle":0,
                    "strokeColor":"#1e1e1e","backgroundColor":"{background}","fillStyle":"solid","strokeWidth":2,
                    "strokeStyle":"solid","roughness":0,"opacity":100,"groupIds":[],"frameId":{frame},
                    "roundness":null,"seed":{seed},"version":1,"versionNonce":1,"isDeleted":false,
                    "boundElements":null,"updated":1,"link":null,"locked":false,"name":null}}"##,
                    seed = i + 1
                )
            })
            .collect();
        let json =
            format!(r#"{{"type":"excalidraw","version":2,"elements":[{}],"appState":{{}}}}"#, elements.join(","));
        Rig { ed: Editor::default(), doc: Document::load_str(&json).unwrap(), time: 0.0, step: 1.0 }
    }

    #[test]
    fn cmd_drag_on_an_element_box_selects_from_the_press() {
        // Two small squares on a big filled one: a box drawn inside the big one picks them.
        let items = [
            ("big", "rectangle", 0.0, 0.0, 400.0, None),
            ("s1", "rectangle", 50.0, 50.0, 50.0, None),
            ("s2", "rectangle", 150.0, 50.0, 50.0, None),
        ];
        let mut r = scene(&items);
        r.down(at(20.0, 20.0), CMD);
        assert_eq!(r.selected(), ["big"], "the press selects what it is on");
        r.ed.pointer_drag(&mut r.doc, at(120.0, 120.0), CMD, None);
        assert_eq!(r.ed.box_select(), Some(Rect::from_corners(at(20.0, 20.0), at(120.0, 120.0))));
        assert_eq!(r.selected(), ["s1"], "the pressed element leaves once the box holds something");
        // Cmd/Ctrl only matters at the press.
        r.ed.pointer_drag(&mut r.doc, at(220.0, 120.0), NONE, None);
        assert_eq!(r.selected(), ["s1", "s2"]);
        r.up(at(220.0, 120.0), NONE);
        assert_eq!(r.selected(), ["s1", "s2"]);
        assert_eq!((r.x_of("big"), r.x_of("s1"), r.x_of("s2")), (0.0, 50.0, 150.0), "nothing moved");
        assert!(!r.doc.can_undo());

        // A box that holds nothing keeps the pressed element selected.
        r.drag(at(20.0, 20.0), at(30.0, 30.0), CMD);
        assert_eq!(r.selected(), ["big"]);

        // On an already selected element of a multi-selection, the same: no drag, a box.
        r.ed.command(&mut r.doc, Command::SelectAll);
        r.drag(at(60.0, 50.0), at(210.0, 110.0), CMD);
        assert_eq!(r.selected(), ["s2"]);
        assert_eq!((r.x_of("big"), r.x_of("s1"), r.x_of("s2")), (0.0, 50.0, 150.0));
    }

    #[test]
    fn cmd_drag_inside_the_selection_box_box_selects_afresh() {
        let items = [
            ("a", "rectangle", 0.0, 0.0, 100.0, None),
            ("b", "rectangle", 300.0, 300.0, 50.0, None),
            ("c", "rectangle", 600.0, 0.0, 100.0, None),
        ];
        let mut r = scene(&items);
        r.doc.set_selection(&["a".into(), "c".into()]);
        // Between `a` and `c`, on nothing but inside their selection box.
        r.drag(at(250.0, 50.0), at(400.0, 400.0), CMD);
        assert_eq!(r.selected(), ["b"], "not reusing the selection");
        assert_eq!((r.x_of("a"), r.x_of("b"), r.x_of("c")), (0.0, 300.0, 600.0));
    }

    #[test]
    fn cmd_drag_into_a_frame_highlights_it_like_a_drag() {
        let items = [("f", "frame", 300.0, 0.0, 300.0, None), ("a", "rectangle", 0.0, 0.0, 100.0, None)];
        let mut r = scene(&items);
        r.down(at(50.0, 50.0), CMD);
        r.ed.pointer_drag(&mut r.doc, at(400.0, 50.0), CMD, None);
        assert_eq!(r.ed.frame_highlight(), Some("f"));
        r.up(at(400.0, 50.0), CMD);
        assert_eq!(r.ed.frame_highlight(), None);
        assert_eq!(r.x_of("a"), 0.0);
    }

    #[test]
    fn grid_snapping_is_off_while_cmd_is_held_during_a_drag() {
        let mut r = Rig::new(&[0.0]);
        r.doc.toggle_grid_mode();
        r.down(at(50.0, 50.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(57.0, 50.0), NONE, None);
        assert_eq!(r.x_of("a"), 0.0, "snapped to the grid");
        r.ed.pointer_drag(&mut r.doc, at(57.0, 50.0), CMD, None);
        assert_eq!(r.x_of("a"), 7.0, "Cmd/Ctrl pressed mid-drag: off the grid");
        r.up(at(57.0, 50.0), CMD);
        assert_eq!(r.x_of("a"), 7.0);
        // Held from the press, Cmd/Ctrl moves nothing at all.
        r.drag(at(57.0, 50.0), at(90.0, 50.0), CMD);
        assert_eq!(r.x_of("a"), 7.0);
    }

    #[test]
    fn a_child_of_the_selected_frame_is_clicked_then_dragged_out() {
        // Either z-order of frame and child (frames are transparent: only their outline is hit).
        for frame_first in [true, false] {
            let frame = ("f", "frame", 0.0, 0.0, 300.0, None);
            let child = ("c", "rectangle", 50.0, 50.0, 100.0, Some("f"));
            let mut r = scene(&if frame_first { [frame, child] } else { [child, frame] });
            r.doc.set_selection(&["f".into()]);
            // A press on the child hits the selected frame through its selection box: the drag
            // moves the frame, child and all (`someHitElementIsSelected`).
            r.drag(at(100.0, 100.0), at(110.0, 100.0), NONE);
            assert_eq!(r.selected(), ["f"]);
            assert_eq!((r.x_of("f"), r.x_of("c")), (10.0, 60.0));
            // A click there selects the child alone (`getElementAtPosition` is the topmost hit)...
            r.click(at(110.0, 100.0), NONE);
            assert_eq!(r.selected(), ["c"]);
            // ...which then drags out of the frame.
            r.drag(at(110.0, 100.0), at(510.0, 100.0), NONE);
            assert_eq!((r.x_of("f"), r.x_of("c")), (10.0, 460.0));
            assert_eq!(r.doc.element("c").unwrap().frame_id, None, "frame first: {frame_first}");
        }
    }

    /// `onPointerMoveFromPointerDownHandler`'s box selection works from the selection the
    /// previous move left: with Shift what the box once took stays selected when it shrinks back;
    /// without Shift the box alone decides. Shift counts on each move, not only at the press.
    #[test]
    fn shift_box_selection_keeps_what_the_box_once_took() {
        let items = [
            ("a", "rectangle", 0.0, 0.0, 50.0, None),
            ("b", "rectangle", 100.0, 0.0, 50.0, None),
            ("c", "rectangle", 300.0, 0.0, 50.0, None),
        ];
        let mut r = scene(&items);
        r.down(at(-10.0, -10.0), SHIFT);
        r.ed.pointer_drag(&mut r.doc, at(160.0, 60.0), SHIFT, None);
        assert_eq!(r.selected(), ["a", "b"]);
        r.ed.pointer_drag(&mut r.doc, at(60.0, 60.0), SHIFT, None);
        assert_eq!(r.selected(), ["a", "b"], "shrunk off `b` with Shift: `b` stays");
        r.up(at(60.0, 60.0), SHIFT);
        assert_eq!(r.selected(), ["a", "b"]);

        // (Not pressing on the selection's handle.)
        r.doc.clear_selection();
        r.down(at(-10.0, -10.0), NONE);
        r.ed.pointer_drag(&mut r.doc, at(160.0, 60.0), NONE, None);
        assert_eq!(r.selected(), ["a", "b"]);
        r.ed.pointer_drag(&mut r.doc, at(60.0, 60.0), NONE, None);
        assert_eq!(r.selected(), ["a"], "without Shift `b` goes");
        r.up(at(60.0, 60.0), NONE);

        // Pressed with Shift on a selection of `c`: kept while Shift is down, dropped once a
        // move comes without it.
        r.doc.set_selection(&["c".into()]);
        r.down(at(-10.0, -10.0), SHIFT);
        r.ed.pointer_drag(&mut r.doc, at(60.0, 60.0), SHIFT, None);
        assert_eq!(r.selected(), ["a", "c"]);
        r.ed.pointer_drag(&mut r.doc, at(160.0, 60.0), NONE, None);
        assert_eq!(r.selected(), ["a", "b"]);
        r.up(at(160.0, 60.0), NONE);
    }

    /// `selectGroupsForSelectedElements` on every move: a box over part of a group takes the
    /// whole group; inside an entered group, Shift keeps the group entered and picks members one
    /// by one, while a box without Shift leaves it.
    #[test]
    fn box_selection_takes_whole_groups_unless_the_group_is_entered() {
        let items = [
            ("a", "rectangle", 0.0, 0.0, 50.0, None),
            ("b", "rectangle", 100.0, 0.0, 50.0, None),
            ("c", "rectangle", 300.0, 0.0, 50.0, None),
        ];
        let mut r = scene(&items);
        r.doc.set_selection(&["a".into(), "b".into()]);
        assert!(r.doc.group_selection());
        r.doc.clear_selection();
        r.drag(at(-10.0, -10.0), at(60.0, 60.0), NONE);
        assert_eq!(r.selected(), ["a", "b"], "the whole group");

        // Enter the group at `a`.
        r.step = 0.1;
        r.click(at(25.0, 25.0), NONE);
        r.click(at(25.0, 25.0), NONE);
        assert_eq!((r.selected(), r.doc.editing_group().is_some()), (vec!["a".to_string()], true));
        r.step = 1.0;
        r.drag(at(90.0, -10.0), at(160.0, 60.0), SHIFT);
        assert_eq!(r.selected(), ["a", "b"], "members one by one");
        assert!(r.doc.editing_group().is_some(), "still in the group");
        r.drag(at(290.0, -10.0), at(360.0, 60.0), SHIFT);
        assert_eq!(r.selected(), ["a", "b", "c"]);
        assert!(r.doc.editing_group().is_some());
        r.drag(at(90.0, -10.0), at(160.0, 60.0), NONE);
        assert_eq!(r.selected(), ["a", "b"], "the whole group again");
        assert!(r.doc.editing_group().is_none());
    }

    /// The pointer-up handler runs its frame update after a Cmd/Ctrl box selection too
    /// (`drag.hasOccurred` is set although nothing moves), with the selection not being dragged:
    /// released over a frame, the box-selected elements of another frame join it; elements in no
    /// frame stay out.
    #[test]
    fn cmd_box_selection_released_over_a_frame_moves_children_of_other_frames_into_it() {
        let items = [
            ("a", "rectangle", 20.0, 20.0, 40.0, Some("f1")),
            ("b", "rectangle", 100.0, 40.0, 40.0, Some("f1")),
            ("f1", "frame", 0.0, 0.0, 200.0, None),
            ("o", "rectangle", 300.0, 40.0, 40.0, None),
            ("f2", "frame", 400.0, 0.0, 200.0, None),
        ];
        let frame = |r: &Rig, id: &str| r.doc.element(id).unwrap().frame_id.clone();
        // Released over nothing: no change.
        let mut r = scene(&items);
        r.drag(at(30.0, 30.0), at(350.0, 100.0), CMD);
        assert_eq!(r.selected(), ["b", "o"]);
        assert_eq!((frame(&r, "b").as_deref(), frame(&r, "o")), (Some("f1"), None));
        assert!(!r.doc.can_undo());

        // Released over `f2`.
        let mut r = scene(&items);
        r.drag(at(30.0, 30.0), at(450.0, 100.0), CMD);
        assert_eq!(r.selected(), ["b", "o"]);
        assert_eq!((frame(&r, "b").as_deref(), frame(&r, "o")), (Some("f2"), None));
        assert_eq!(frame(&r, "a").as_deref(), Some("f1"), "not selected");
        assert_eq!((r.x_of("b"), r.x_of("o")), (100.0, 300.0), "nothing moved");
        r.doc.undo();
        assert_eq!(frame(&r, "b").as_deref(), Some("f1"));

        // A plain box selection (from empty canvas) has no such pointer-up.
        let mut r = scene(&items);
        r.drag(at(90.0, 30.0), at(450.0, 100.0), NONE);
        assert_eq!(r.selected(), ["b", "o"]);
        assert_eq!(frame(&r, "b").as_deref(), Some("f1"));
    }
}
