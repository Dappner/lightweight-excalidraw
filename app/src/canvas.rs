//! The drawing area: pan and zoom input, the editing tools' pointer and key input, and showing the
//! renderer's frames as a texture with the editing overlay on top.
//!
//! The renderer draws the viewport plus a margin into a pixmap. While you pan inside that
//! margin the same texture is just moved; zooming stretches it until a sharp frame arrives.
//! Nothing repaints continuously: frames are drawn when the view or scene changes.

use eframe::egui::{
    Color32, ColorImage, Context, CursorIcon, Event, Key, Painter, PointerButton, Pos2, Rect, Sense, TextureHandle,
    TextureOptions, Ui, Vec2, pos2, vec2,
};
use excalidraw_edit::{Document, Modifiers, Point};
use excalidraw_render::Scene;

use crate::editor::{Command, Cursor, Editor};
use crate::frame_name;
use crate::image_input::{self, ClipboardImage, ClipboardUnavailable, ClipboardWrite};
use crate::overlay::{self, Mapper};
use crate::render::{MAX_TEXTURE_PIXELS, Renderer, Request, Update};
use crate::text_editor;
use crate::tool::Tool;
use crate::view::{self, View};

/// Points of the scene drawn beyond each edge of the canvas.
const MARGIN: f32 = 96.0;
/// Points moved by an arrow key press.
const ARROW_STEP: f32 = 40.0;
const TEXTURE: TextureOptions = TextureOptions::LINEAR;

pub struct Canvas {
    pub view: View,
    renderer: Renderer,
    texture: Option<TextureHandle>,
    /// The request the texture was drawn for.
    shown: Option<Request>,
    /// The newest request sent to the renderer.
    submitted: Option<Request>,
    /// Canvas size at the last frame, in points.
    size: Vec2,
    /// The canvas' top-left corner in the window at the last frame, in points.
    pub origin: Pos2,
    /// Fit the drawing as soon as the canvas size is known.
    pending_fit: bool,
    /// The view is still the fitted one, so it refits when the canvas is resized (a window
    /// manager often resizes the window just after it opens). Any pan or zoom ends this.
    fit_follows_size: bool,
    /// A pan in progress (space-drag, middle-drag or the hand tool): the button and last position.
    pan: Option<(PointerButton, Pos2)>,
    /// The primary button went down on the canvas and the editor has the gesture.
    captured: bool,
    /// Where the text editor is on screen, while one is open.
    text_rect: Option<Rect>,
    /// How long each frame shown took to draw (ms); the autopilot's `stats` drains it.
    pub render_ms: Vec<f32>,
    /// Reads the clipboard's image for a paste (the system clipboard; tests put in their own).
    pub read_image: Box<dyn FnMut() -> Result<Option<ClipboardImage>, ClipboardUnavailable>>,
    /// Writes copied or cut text to the system clipboard, saying whether it got there (tests put
    /// in their own).
    pub write_text: Box<dyn FnMut(&str) -> ClipboardWrite>,
    /// V (or the Paste key) went down and egui saw it: its release is not a paste.
    paste_key_down: bool,
    /// egui delivered a paste's text; the release of its key is not another paste.
    pasted_text: bool,
    /// Why the last image paste, copy or cut failed, for the app to show.
    pub error: Option<String>,
}

impl Canvas {
    pub fn new(ctx: &Context) -> Self {
        Self {
            view: View::default(),
            renderer: Renderer::new(ctx),
            texture: None,
            shown: None,
            submitted: None,
            size: Vec2::ZERO,
            origin: Pos2::ZERO,
            pending_fit: true,
            fit_follows_size: false,
            pan: None,
            captured: false,
            text_rect: None,
            render_ms: Vec::new(),
            read_image: Box::new(image_input::read_clipboard_image),
            write_text: Box::new(image_input::write_clipboard_text),
            paste_key_down: false,
            pasted_text: false,
            error: None,
        }
    }

    /// The middle of the canvas in scene coordinates.
    pub fn centre_in_scene(&self) -> Point {
        let p = self.view.canvas_to_scene((self.size / 2.0).to_pos2());
        Point::new(f64::from(p.x), f64::from(p.y))
    }

    /// The scene point under a window position, if it is on the canvas.
    pub fn scene_at(&self, pos: Pos2) -> Option<Point> {
        let local = pos - self.origin;
        let inside = local.x >= 0.0 && local.y >= 0.0 && local.x <= self.size.x && local.y <= self.size.y;
        inside.then(|| {
            let p = self.view.canvas_to_scene(local.to_pos2());
            Point::new(f64::from(p.x), f64::from(p.y))
        })
    }

    /// The canvas height in points, which caps how big an inserted image is.
    pub fn height(&self) -> f64 {
        f64::from(self.size.y)
    }

    /// Fits the drawing to the canvas on the next frame.
    pub fn fit(&mut self) {
        self.pending_fit = true;
    }

    /// Zooms by `factor` about the canvas centre.
    pub fn zoom_by(&mut self, factor: f32) {
        self.fit_follows_size = false;
        self.view.zoom_about((self.size / 2.0).to_pos2(), factor);
    }

    /// Sets the zoom to 100% about the canvas centre.
    pub fn actual_size(&mut self) {
        self.fit_follows_size = false;
        self.view.zoom_to((self.size / 2.0).to_pos2(), 1.0);
    }

    /// Shows another document: `view` is where it was left, `None` fits it. Drops what's on screen
    /// and any gesture in progress.
    pub fn switch_to(&mut self, view: Option<View>) {
        self.forget_frames();
        self.pan = None;
        self.captured = false;
        self.text_rect = None;
        match view {
            Some(view) => {
                self.view = view;
                self.pending_fit = false;
                self.fit_follows_size = false;
            }
            None => self.pending_fit = true,
        }
    }

    /// The view, once the drawing has been fitted (or a view restored); `None` before the first
    /// frame of a newly shown drawing, which still needs fitting.
    pub fn settled_view(&self) -> Option<View> {
        (!self.pending_fit).then_some(self.view)
    }

    /// Drops what's on screen so the next scene starts clean: the next frame is a full one, and
    /// frames asked for before are not shown.
    pub fn forget_frames(&mut self) {
        self.texture = None;
        self.shown = None;
        self.submitted = None;
    }

    /// Fills the rest of `ui` with the document: the scene as rendered by the worker, the editing
    /// overlay on top, and the text editor when one is open. `generation` tells documents apart.
    /// Input goes to the pan/zoom handling and, for the pointer and keys, to `editor`.
    pub fn show(&mut self, ui: &mut Ui, doc: &mut Document, editor: &mut Editor, generation: u64) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::CLICK | Sense::DRAG);
        let canvas = rect.size();
        let resized = canvas != self.size;
        self.size = canvas;
        self.origin = rect.min;
        let ppp = ui.ctx().pixels_per_point();
        let scene = doc.snapshot();

        if self.pending_fit || (self.fit_follows_size && resized) {
            self.view = fit_view(&scene, canvas);
            self.pending_fit = false;
            self.fit_follows_size = true;
        }
        editor.zoom = f64::from(self.view.zoom);
        self.interact(ui, &response, rect, doc, editor);

        for frame in self.renderer.poll() {
            if self.texture.is_none() && !frame.request.fresh {
                // Asked for before the texture was dropped: stale, and a partial one has nothing to
                // patch. The full frame asked for since (`Request::fresh`) is on its way.
                continue;
            }
            let size = frame.size;
            match frame.update {
                Update::Full(pixels) => {
                    let image = ColorImage { size, source_size: vec2(size[0] as f32, size[1] as f32), pixels };
                    match &mut self.texture {
                        Some(texture) => texture.set(image, TEXTURE),
                        None => self.texture = Some(ui.ctx().load_texture("canvas", image, TEXTURE)),
                    }
                }
                Update::Partial { pos, size, pixels } => {
                    if let Some(texture) = &mut self.texture
                        && size[0] * size[1] > 0
                    {
                        let image = ColorImage { size, source_size: vec2(size[0] as f32, size[1] as f32), pixels };
                        texture.set_partial(pos, image, TEXTURE);
                    }
                }
            }
            self.render_ms.push(frame.render_ms);
            self.shown = Some(frame.request);
        }

        // The document may have changed while handling input; draw what it is now.
        let scene = doc.snapshot();
        let scene_id = (generation << 32) | (doc.revision() & 0xffff_ffff);
        let margin = margin_for(canvas, ppp);
        let settled = !editor.is_dragging();
        let fresh = self.texture.is_none();
        let want = Request { scene: scene.clone(), scene_id, view: self.view, canvas, margin, ppp, settled, fresh };
        if self.needs_frame(&want) && !self.submitted.as_ref().is_some_and(|s| s.same_as(&want)) {
            self.renderer.submit(want.clone());
            self.submitted = Some(want);
        }

        let painter = ui.painter_at(rect);
        let background = to_color32(scene.background());
        painter.rect_filled(rect, 0.0, background);
        if let (Some(texture), Some(shown)) = (&self.texture, &self.shown) {
            let [w, h] = shown.size_px();
            let mut min = view::texture_rect(&shown.view, &self.view, canvas, shown.margin).min + rect.min.to_vec2();
            if shown.view.zoom == self.view.zoom {
                // Same scale: land on whole device pixels, so the texture isn't blurred by sampling.
                min = pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
            }
            let size = vec2(w as f32, h as f32) / ppp * (self.view.zoom / shown.view.zoom);
            painter.image(
                texture.id(),
                Rect::from_min_size(min, size),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let mapper = Mapper { view: self.view, origin: rect.min.to_vec2() };
        overlay::paint(&painter, &mapper, doc, editor, background);
        if let Some(session) = &mut editor.text {
            if let Some(out) = text_editor::show(ui.ctx(), &mapper, doc, session) {
                self.text_rect = Some(out.rect);
                if out.finish {
                    editor.finish_text(doc);
                    self.text_rect = None;
                }
            } else {
                editor.finish_text(doc);
                self.text_rect = None;
            }
        } else {
            self.text_rect = None;
        }
        if let Some(session) = &mut editor.frame_name {
            let finish = frame_name::show(ui.ctx(), &mapper, doc, session, background).unwrap_or(true);
            if finish {
                editor.finish_frame_name(doc);
            }
        }
        editor.sync_text(doc);

        self.set_cursor(ui, &response, doc, editor, &painter);
    }

    /// The mouse cursor and the eraser's circle.
    fn set_cursor(
        &self,
        ui: &Ui,
        response: &eframe::egui::Response,
        doc: &Document,
        editor: &Editor,
        painter: &Painter,
    ) {
        if !response.hovered() && !response.dragged() && self.pan.is_none() && !editor.is_dragging() {
            return;
        }
        let space = ui.input(|i| i.key_down(Key::Space));
        let ctrl = ui.input(|i| i.modifiers.command);
        let icon = if self.pan.is_some() {
            CursorIcon::Grabbing
        } else if space && !editor.is_dragging() {
            CursorIcon::Grab
        } else {
            match editor.cursor(doc, ctrl) {
                Cursor::Icon(icon) => icon,
                Cursor::Eraser => {
                    if let Some(at) = ui.input(|i| i.pointer.hover_pos()) {
                        overlay::eraser_cursor(painter, at, false); // drawn on the light canvas
                    }
                    CursorIcon::None
                }
            }
        };
        ui.ctx().set_cursor_icon(icon);
    }

    fn interact(
        &mut self,
        ui: &Ui,
        response: &eframe::egui::Response,
        rect: Rect,
        doc: &mut Document,
        editor: &mut Editor,
    ) {
        let ctx = ui.ctx();
        let keyboard_free = !ctx.wants_keyboard_input() && !editor.is_editing_text() && editor.frame_name.is_none();
        let image_paste = self.paste_without_text(ui);
        if keyboard_free {
            self.keys(ui, doc, editor);
            self.clipboard(ui, doc, editor, image_paste);
        }
        let (space, time) = ui.input(|i| (i.key_down(Key::Space), i.time));
        let events = ui.input(|i| i.events.clone());
        let canvas_layer = ui.layer_id();
        let over_canvas =
            |pos: Pos2| rect.contains(pos) && ctx.layer_id_at(pos).is_none_or(|layer| layer == canvas_layer);
        let to_scene = |view: &View, pos: Pos2| {
            let p = view.canvas_to_scene((pos - rect.min).to_pos2());
            Point::new(f64::from(p.x), f64::from(p.y))
        };
        let edit_mods = |m: &eframe::egui::Modifiers| Modifiers { shift: m.shift, alt: m.alt, ctrl: m.command };
        for event in events {
            match event {
                Event::PointerButton { pos, button, pressed: true, modifiers }
                    if self.pan.is_none() && !self.captured && over_canvas(pos) =>
                {
                    let hand = editor.tool == Tool::Hand && !editor.is_editing_text();
                    if button == PointerButton::Middle || (button == PointerButton::Primary && (space || hand)) {
                        self.pan = Some((button, pos));
                        self.fit_follows_size = false;
                    } else if button == PointerButton::Primary {
                        // Clicks inside the text editor are the editor's; the canvas never sees them.
                        let p = to_scene(&self.view, pos);
                        editor.zoom = f64::from(self.view.zoom);
                        editor.pointer_down(doc, p, edit_mods(&modifiers), time);
                        self.captured = true;
                    }
                }
                Event::PointerMoved(pos) => {
                    if let Some((button, last)) = self.pan {
                        self.view.pan_by(pos - last);
                        self.pan = Some((button, pos));
                    } else if self.captured {
                        let m = ui.input(|i| edit_mods(&i.modifiers));
                        editor.pointer_drag(doc, to_scene(&self.view, pos), m, None);
                    } else if over_canvas(pos) {
                        editor.pointer_hover(doc, to_scene(&self.view, pos));
                    } else {
                        editor.pointer_left();
                    }
                }
                Event::PointerButton { pos, button, pressed: false, modifiers } => {
                    if self.pan.is_some_and(|(b, _)| b == button) {
                        self.pan = None;
                    } else if self.captured && button == PointerButton::Primary {
                        editor.pointer_up(doc, to_scene(&self.view, pos), edit_mods(&modifiers), time);
                        self.captured = false;
                    }
                }
                Event::PointerGone if !self.captured => editor.pointer_left(),
                _ => {}
            }
        }

        if response.hovered() || self.pan.is_some() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let anchor = response.hover_pos().map_or(self.size / 2.0, |p| p - rect.min).to_pos2();
            if zoom != 1.0 {
                self.view.zoom_about(anchor, zoom);
                self.fit_follows_size = false;
            }
            if scroll != Vec2::ZERO {
                self.view.pan_by(scroll);
                self.fit_follows_size = false;
            }
        }
    }

    /// Keyboard shortcuts for the tools and editing commands (Excalidraw's `onKeyDown`).
    fn keys(&mut self, ui: &Ui, doc: &mut Document, editor: &mut Editor) {
        let presses: Vec<(Key, eframe::egui::Modifiers)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, m) in presses {
            let plain = !m.command && !m.alt && !m.ctrl;
            if m.command {
                match key {
                    Key::OpenBracket if m.alt || m.shift => {
                        doc.change_z_order(excalidraw_edit::ZOrder::SendToBack);
                    }
                    Key::OpenBracket => {
                        doc.change_z_order(excalidraw_edit::ZOrder::SendBackward);
                    }
                    Key::CloseBracket if m.alt || m.shift => {
                        doc.change_z_order(excalidraw_edit::ZOrder::BringToFront);
                    }
                    Key::CloseBracket => {
                        doc.change_z_order(excalidraw_edit::ZOrder::BringForward);
                    }
                    Key::D if !m.alt => editor.command(doc, Command::Duplicate),
                    Key::G if m.shift && !m.alt => editor.command(doc, Command::Ungroup),
                    Key::G if !m.alt => editor.command(doc, Command::Group),
                    Key::A if !m.alt => editor.command(doc, Command::SelectAll),
                    Key::Z if m.shift && !m.alt => editor.command(doc, Command::Redo),
                    Key::Z if !m.alt => editor.command(doc, Command::Undo),
                    Key::Y if !m.alt => editor.command(doc, Command::Redo),
                    Key::Enter if !m.alt => editor.command(doc, Command::Enter),
                    _ => {}
                }
                continue;
            }
            if !plain {
                continue;
            }
            match key {
                Key::Escape => editor.command(doc, Command::Escape),
                Key::Enter => editor.command(doc, Command::Enter),
                Key::Delete | Key::Backspace => editor.command(doc, Command::Delete),
                Key::Q => editor.command(doc, Command::ToggleLock),
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    let (dx, dy) = match key {
                        Key::ArrowLeft => (-1.0, 0.0),
                        Key::ArrowRight => (1.0, 0.0),
                        Key::ArrowUp => (0.0, -1.0),
                        _ => (0.0, 1.0),
                    };
                    if doc.selection().is_empty() {
                        // Nothing selected: the arrow keys pan, a handy fallback without a trackpad.
                        let step = if m.shift { ARROW_STEP * 4.0 } else { ARROW_STEP };
                        self.view.pan_by(vec2(-dx as f32, -dy as f32) * step);
                        self.fit_follows_size = false;
                    } else {
                        let step = if m.shift { 5.0 } else { 1.0 };
                        editor.command(doc, Command::Nudge { dx: dx * step, dy: dy * step });
                    }
                }
                key => {
                    if let Some(tool) = Tool::from_key(key) {
                        editor.command(doc, Command::SetTool(tool));
                    }
                }
            }
        }
    }

    /// Whether Cmd+V was pressed while the clipboard had no text. egui-winit swallows the paste
    /// shortcut's key press and sends `Event::Paste` only if the clipboard has text, but the key's
    /// release still comes through: a release whose press egui never saw, with no text pasted
    /// since, is such a paste. Watched whether or not the canvas has the keyboard, so V typed
    /// into a text field is never taken for one. The paste happens on the release.
    fn paste_without_text(&mut self, ui: &Ui) -> bool {
        let mut requested = false;
        ui.input(|i| {
            for event in &i.events {
                match event {
                    Event::Paste(_) => self.pasted_text = true,
                    Event::Key { key: Key::V | Key::Paste, pressed: true, .. } => self.paste_key_down = true,
                    Event::Key { key: Key::V | Key::Paste, pressed: false, .. } => {
                        // Short-circuits: a release whose press was seen leaves `pasted_text` alone.
                        let unseen = !std::mem::replace(&mut self.paste_key_down, false);
                        requested |= unseen && !std::mem::take(&mut self.pasted_text);
                    }
                    _ => {}
                }
            }
        });
        requested
    }

    /// Pastes the clipboard's image, if it has one. Returns whether it had one. `only_image`: no
    /// text came with the paste, so if the clipboard can't even be opened the paste did nothing
    /// and the user is told why.
    fn paste_image(&mut self, doc: &mut Document, editor: &mut Editor, only_image: bool) -> bool {
        let image = match (self.read_image)() {
            Ok(Some(image)) => image,
            Ok(None) => return false,
            Err(ClipboardUnavailable) => {
                if only_image {
                    self.error = Some(image_input::NO_IMAGE_CLIPBOARD.into());
                }
                return false;
            }
        };
        let centre = self.centre_in_scene();
        if let Err(e) = editor.paste_image(doc, image.source(), centre, self.height()) {
            self.error = Some(e.to_string());
        }
        true
    }

    /// Puts copied or cut text on the clipboard. Returns false, with `failed` for the app to show,
    /// if the clipboard refused it. Where no clipboard of our own can be opened, egui's write is
    /// all there is and is taken on trust. On success egui writes the same text too, so the
    /// clipboard ends up owned the way it always was (on Wayland, egui's own connection).
    fn put_on_clipboard(&mut self, ui: &Ui, text: String, failed: &str) -> bool {
        match (self.write_text)(&text) {
            ClipboardWrite::Written | ClipboardWrite::Unavailable => {
                ui.ctx().copy_text(text);
                true
            }
            ClipboardWrite::Failed => {
                self.error = Some(failed.into());
                false
            }
        }
    }

    /// Copy, cut and paste. egui turns the platform's shortcuts into these events and reads the
    /// system clipboard's text for the paste; an image is read here. Like `pasteFromClipboard`,
    /// an image on the clipboard wins over text that comes with it.
    fn clipboard(&mut self, ui: &Ui, doc: &mut Document, editor: &mut Editor, image_paste: bool) {
        // egui-winit turns Cmd+V and Cmd+Shift+V alike into `Event::Paste`; Shift tells them apart.
        let plain = ui.input(|i| i.modifiers.shift);
        // The editor remembers the pointer in scene units as of its last move. The view may have
        // scrolled under it since (or it moved earlier in this frame), and a paste goes where the
        // pointer is now, like `pasteFromClipboard` converting the last viewport position.
        if editor.pointer.is_some()
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
        {
            let p = self.view.canvas_to_scene((pos - self.origin).to_pos2());
            editor.pointer = Some(Point::new(f64::from(p.x), f64::from(p.y)));
        }
        let events: Vec<Event> = ui.input(|i| {
            i.events.iter().filter(|e| matches!(e, Event::Copy | Event::Cut | Event::Paste(_))).cloned().collect()
        });
        for event in events {
            match event {
                Event::Copy => {
                    if let Some(text) = editor.copy(doc) {
                        self.put_on_clipboard(ui, text, "Couldn't copy: the clipboard refused it.");
                    }
                }
                // The selection is deleted only once it is known to be on the clipboard.
                Event::Cut => {
                    if let Some(text) = editor.copy(doc)
                        && self.put_on_clipboard(
                            ui,
                            text,
                            "Couldn't cut: the clipboard refused it, so nothing was removed.",
                        )
                    {
                        editor.cut(doc);
                    }
                }
                Event::Paste(text) if !self.paste_image(doc, editor, false) => {
                    let centre = self.centre_in_scene();
                    editor.paste(doc, &text, centre, f64::from(self.size.x / self.view.zoom), plain);
                }
                _ => {}
            }
        }
        if image_paste {
            self.paste_image(doc, editor, true);
        }
    }

    /// Whether the texture on screen is too stale or too small for `want`.
    fn needs_frame(&self, want: &Request) -> bool {
        let Some(shown) = &self.shown else { return true };
        if shown.scene_id != want.scene_id
            || (want.settled && !shown.settled)
            || shown.ppp != want.ppp
            || shown.canvas != want.canvas
            || shown.margin != want.margin
            || shown.view.zoom != want.view.zoom
        {
            return true;
        }
        // Same scale: fine until the canvas gets within half a margin of the texture's edge.
        let covered = view::covered_scene(&shown.view, shown.canvas, shown.margin);
        let slack = want.margin / 2.0 / want.view.zoom;
        !covered.contains_rect(want.view.visible_scene(want.canvas).expand(slack))
    }
}

/// Extra points to draw around a canvas of `canvas` points, within the texture size limit.
fn margin_for(canvas: Vec2, ppp: f32) -> f32 {
    let room = (MAX_TEXTURE_PIXELS as f32 / ppp - canvas.max_elem()) / 2.0;
    MARGIN.min(room).max(0.0)
}

pub(crate) fn fit_view(scene: &Scene, canvas: Vec2) -> View {
    match scene.bounds() {
        Some(b) => View::fit(Rect::from_min_max(pos2(b.min_x, b.min_y), pos2(b.max_x, b.max_y)), canvas),
        None => View { zoom: 1.0, scroll: -canvas / 2.0 },
    }
}

fn to_color32(c: tiny_skia::Color) -> Color32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(byte(c.red()), byte(c.green()), byte(c.blue()), byte(c.alpha()))
}

#[cfg(test)]
mod tests {
    use eframe::egui::{CentralPanel, Frame, Modifiers as EguiModifiers, MouseWheelUnit};

    use super::*;

    #[test]
    fn margin_shrinks_so_the_texture_stays_within_the_gpu_limit() {
        assert_eq!(margin_for(vec2(1400.0, 900.0), 2.0), MARGIN);
        let huge = margin_for(vec2(4000.0, 900.0), 2.0);
        assert!(huge < MARGIN && (4000.0 + 2.0 * huge) * 2.0 <= MAX_TEXTURE_PIXELS as f32 + 1e-3);
        assert_eq!(margin_for(vec2(9000.0, 900.0), 1.0), 0.0);
    }

    #[test]
    fn scene_background_converts_exactly() {
        assert_eq!(to_color32(tiny_skia::Color::WHITE), Color32::WHITE);
        assert_eq!(
            to_color32(tiny_skia::Color::from_rgba8(0x10, 0x20, 0x30, 255)),
            Color32::from_rgb(0x10, 0x20, 0x30)
        );
    }

    /// Drives a [`Canvas`] through egui without a window, feeding it synthetic input.
    struct Harness {
        ctx: Context,
        canvas: Canvas,
        doc: Document,
        editor: Editor,
        time: f64,
        size: Vec2,
        modifiers: EguiModifiers,
        /// A stand-in for the toolbar: a clickable area over the top strip of the canvas.
        cover: bool,
        /// What the app last put on the clipboard.
        copied: Option<String>,
    }

    impl Harness {
        fn new() -> Self {
            let doc = Document::load_str(
                r##"{"type":"excalidraw","version":2,"elements":[{"id":"a","type":"rectangle","x":0,"y":0,"width":800,
                "height":400,"strokeColor":"#000000","backgroundColor":"#ffc9c9","fillStyle":"solid",
                "strokeWidth":2,"roughness":0,"opacity":100,"angle":0,"seed":1,"groupIds":[],"roundness":null,
                "version":1,"versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,
                "locked":false,"frameId":null,"strokeStyle":"solid"}],"appState":{}}"##,
            )
            .unwrap();
            let ctx = Context::default();
            let mut canvas = Canvas::new(&ctx);
            // Never the real clipboard: what is on it must not change the tests.
            canvas.read_image = Box::new(|| Ok(None));
            canvas.write_text = Box::new(|_| ClipboardWrite::Written);
            let mut h = Self {
                ctx,
                canvas,
                doc,
                editor: Editor::default(),
                time: 0.0,
                size: vec2(800.0, 600.0),
                modifiers: EguiModifiers::NONE,
                cover: false,
                copied: None,
            };
            // Two frames: the first lays the canvas out, the second can hit-test against it.
            h.frame(vec![]);
            h.frame(vec![]);
            h
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = eframe::egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                modifiers: self.modifiers,
                events,
                ..Default::default()
            };
            let Self { ctx, canvas, doc, editor, cover, .. } = self;
            let output = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| canvas.show(ui, doc, editor, 1));
                if *cover {
                    eframe::egui::Area::new(eframe::egui::Id::new("cover"))
                        .fixed_pos(pos2(300.0, 10.0))
                        .order(eframe::egui::Order::Foreground)
                        .show(ctx, |ui| {
                            ui.allocate_exact_size(vec2(200.0, 40.0), Sense::click());
                        });
                }
            });
            for command in output.platform_output.commands {
                if let eframe::egui::OutputCommand::CopyText(text) = command {
                    self.copied = Some(text);
                }
            }
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.frame(vec![]);
            }
        }

        fn hover(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![]);
        }

        fn press(&mut self, button: PointerButton, at: Pos2, pressed: bool) {
            let modifiers = self.modifiers;
            self.frame(vec![Event::PointerButton { pos: at, button, pressed, modifiers }]);
        }

        fn drag(&mut self, button: PointerButton, from: Pos2, to: Pos2) {
            self.hover(from);
            self.press(button, from, true);
            self.frame(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
            self.frame(vec![Event::PointerMoved(to)]);
            self.press(button, to, false);
            self.frames(2);
        }

        fn click(&mut self, at: Pos2) {
            self.hover(at);
            self.press(PointerButton::Primary, at, true);
            self.press(PointerButton::Primary, at, false);
            self.frames(1);
        }

        fn key_with(&mut self, key: Key, modifiers: EguiModifiers) {
            let down = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
            self.frame(vec![down]);
            self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers }]);
        }

        fn key(&mut self, key: Key) {
            let m = self.modifiers;
            self.key_with(key, m);
        }

        fn scene_under(&self, canvas_point: Pos2) -> Pos2 {
            self.canvas.view.canvas_to_scene(canvas_point)
        }

        /// Where a scene point is on the canvas.
        fn on_canvas(&self, scene: Pos2) -> Pos2 {
            self.canvas.view.scene_to_canvas(scene)
        }
    }

    fn close(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 0.5
    }

    #[test]
    fn opens_fitted_and_refits_on_resize_until_the_user_moves() {
        let mut h = Harness::new();
        let fitted = h.canvas.view;
        // 800x400 into 800x600 minus padding: width-limited, centred.
        assert!((fitted.zoom - 720.0 / 800.0).abs() < 1e-3, "zoom {}", fitted.zoom);
        assert!(close(h.canvas.view.scene_to_canvas(pos2(400.0, 200.0)), pos2(400.0, 300.0)));

        h.size = vec2(1000.0, 500.0);
        h.frames(2);
        assert_ne!(h.canvas.view.zoom, fitted.zoom, "refit for the new size");
        assert!(close(h.canvas.view.scene_to_canvas(pos2(400.0, 200.0)), pos2(500.0, 250.0)));

        h.key(Key::ArrowRight);
        let moved = h.canvas.view;
        h.size = vec2(700.0, 700.0);
        h.frames(2);
        assert_eq!(h.canvas.view, moved, "a view the user changed isn't refitted");
    }

    #[test]
    fn pinch_zooms_about_the_cursor() {
        let mut h = Harness::new();
        let cursor = pos2(300.0, 200.0);
        h.hover(cursor);
        let under = h.scene_under(cursor);
        let before = h.canvas.view.zoom;
        h.frame(vec![Event::Zoom(1.5)]);
        assert!((h.canvas.view.zoom / before - 1.5).abs() < 1e-3);
        assert!(close(h.scene_under(cursor), under));
    }

    #[test]
    fn command_scroll_zooms_about_the_cursor() {
        let mut h = Harness::new();
        let cursor = pos2(600.0, 150.0);
        h.hover(cursor);
        let under = h.scene_under(cursor);
        let before = h.canvas.view.zoom;
        h.modifiers = EguiModifiers::COMMAND;
        h.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, 80.0),
            modifiers: EguiModifiers::COMMAND,
        }]);
        assert!(h.canvas.view.zoom > before, "scrolling up with ⌘ zooms in");
        assert!(close(h.scene_under(cursor), under));
    }

    #[test]
    fn scroll_pans_the_drawing_with_the_fingers() {
        let mut h = Harness::new();
        h.hover(pos2(400.0, 300.0));
        let probe = pos2(100.0, 100.0);
        let before = h.canvas.view.scene_to_canvas(probe);
        h.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(-30.0, -50.0),
            modifiers: EguiModifiers::NONE,
        }]);
        h.frames(60);
        let moved = h.canvas.view.scene_to_canvas(probe) - before;
        assert!((moved - vec2(-30.0, -50.0)).length() < 1.0, "moved {moved:?}");
    }

    #[test]
    fn middle_button_drag_pans() {
        let mut h = Harness::new();
        let probe = pos2(100.0, 100.0);
        let before = h.canvas.view.scene_to_canvas(probe);
        h.drag(PointerButton::Middle, pos2(300.0, 300.0), pos2(380.0, 340.0));
        let moved = h.canvas.view.scene_to_canvas(probe) - before;
        assert!((moved - vec2(80.0, 40.0)).length() < 1.0, "moved {moved:?}");
        assert!(!h.doc.is_dirty());
    }

    #[test]
    fn space_drag_and_the_hand_tool_pan_but_a_plain_drag_does_not() {
        let mut h = Harness::new();
        let probe = pos2(100.0, 100.0);
        let before = h.canvas.view.scene_to_canvas(probe);
        h.frame(vec![Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed: true,
            repeat: false,
            modifiers: EguiModifiers::NONE,
        }]);
        h.drag(PointerButton::Primary, pos2(300.0, 300.0), pos2(250.0, 330.0));
        let moved = h.canvas.view.scene_to_canvas(probe) - before;
        assert!((moved - vec2(-50.0, 30.0)).length() < 1.0, "moved {moved:?}");
        h.frame(vec![Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed: false,
            repeat: false,
            modifiers: EguiModifiers::NONE,
        }]);

        // A plain drag on empty canvas is a box selection now, not a pan.
        let before = h.canvas.view.scene_to_canvas(probe);
        h.drag(PointerButton::Primary, pos2(10.0, 10.0), pos2(60.0, 50.0));
        assert_eq!(h.canvas.view.scene_to_canvas(probe), before);

        // The hand tool pans with the primary button.
        h.key(Key::H);
        assert_eq!(h.editor.tool, Tool::Hand);
        h.drag(PointerButton::Primary, pos2(300.0, 300.0), pos2(340.0, 290.0));
        let moved = h.canvas.view.scene_to_canvas(probe) - before;
        assert!((moved - vec2(40.0, -10.0)).length() < 1.0, "moved {moved:?}");
        assert!(!h.doc.is_dirty());
    }

    #[test]
    fn arrow_keys_pan_when_nothing_is_selected_and_shift_goes_faster() {
        let mut h = Harness::new();
        let probe = pos2(100.0, 100.0);
        let before = h.canvas.view.scene_to_canvas(probe);
        h.key(Key::ArrowRight);
        assert!(close(h.canvas.view.scene_to_canvas(probe), before + vec2(-ARROW_STEP, 0.0)));
        h.modifiers = EguiModifiers::SHIFT;
        h.key(Key::ArrowDown);
        assert!(close(h.canvas.view.scene_to_canvas(probe), before + vec2(-ARROW_STEP, -ARROW_STEP * 4.0)));
    }

    #[test]
    fn view_commands_zoom_about_the_centre() {
        let mut h = Harness::new();
        let centre = pos2(400.0, 300.0);
        let under = h.scene_under(centre);
        h.canvas.zoom_by(1.25);
        assert!(close(h.scene_under(centre), under));
        h.canvas.actual_size();
        assert_eq!(h.canvas.view.zoom, 1.0);
        assert!(close(h.scene_under(centre), under));
        h.canvas.fit();
        h.frames(1);
        assert!((h.canvas.view.zoom - 0.9).abs() < 1e-3);
    }

    #[test]
    fn a_frame_is_drawn_and_shown_without_continuous_repaint() {
        let mut h = Harness::new();
        let start = std::time::Instant::now();
        while h.canvas.shown.is_none() && start.elapsed() < std::time::Duration::from_secs(5) {
            h.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(h.canvas.shown.is_some(), "the worker's frame was uploaded");
        // Idle frames don't ask for more rendering.
        let submitted = h.canvas.submitted.clone().unwrap();
        h.frames(5);
        assert!(h.canvas.submitted.as_ref().unwrap().same_as(&submitted));
    }

    #[test]
    fn click_selects_and_drag_moves_through_egui_input() {
        let mut h = Harness::new();
        let inside = h.on_canvas(pos2(400.0, 200.0));
        h.click(inside);
        assert_eq!(h.doc.selection(), ["a"]);
        let zoom = h.canvas.view.zoom;
        h.drag(PointerButton::Primary, inside, inside + vec2(90.0, 45.0));
        let a = h.doc.element("a").unwrap();
        assert!((a.x - f64::from(90.0 / zoom)).abs() < 0.01, "x {}", a.x);
        assert!((a.y - f64::from(45.0 / zoom)).abs() < 0.01, "y {}", a.y);
        // Undo and redo from the keyboard.
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        assert_eq!(h.doc.element("a").unwrap().x, 0.0);
        h.key_with(Key::Z, EguiModifiers { shift: true, ..EguiModifiers::COMMAND });
        assert!(h.doc.element("a").unwrap().x > 0.0);
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        h.key_with(Key::Y, EguiModifiers::COMMAND);
        assert!(h.doc.element("a").unwrap().x > 0.0, "Cmd+Y redoes too");
    }

    #[test]
    fn box_select_and_select_all_and_delete_from_the_keyboard() {
        let mut h = Harness::new();
        let (from, to) = (pos2(5.0, 5.0), pos2(780.0, 590.0));
        h.drag(PointerButton::Primary, from, to);
        assert_eq!(h.doc.selection(), ["a"], "the box covers the rectangle");
        h.key(Key::Escape);
        assert!(h.doc.selection().is_empty());
        h.key_with(Key::A, EguiModifiers::COMMAND);
        assert_eq!(h.doc.selection(), ["a"]);
        h.key(Key::Delete);
        assert!(h.doc.elements().iter().all(|e| e.is_deleted));
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        assert!(h.doc.elements().iter().all(|e| !e.is_deleted));
    }

    #[test]
    fn copy_cut_and_paste_through_the_clipboard_events() {
        let mut h = Harness::new();
        h.key_with(Key::A, EguiModifiers::COMMAND);
        h.frame(vec![Event::Copy]);
        let copied = h.copied.take().expect("the selection is on the clipboard");
        assert!(copied.contains("excalidraw/clipboard"));

        // Paste lands centred under the pointer and is selected.
        let at = pos2(200.0, 150.0);
        h.hover(at);
        let scene = h.scene_under(at);
        h.frame(vec![Event::Paste(copied)]);
        let live = |h: &Harness| h.doc.elements().iter().filter(|e| !e.is_deleted).count();
        assert_eq!(live(&h), 2);
        let [id] = h.doc.selection() else { panic!("one pasted element is selected") };
        let pasted = h.doc.element(id).unwrap();
        assert_ne!(pasted.id, "a");
        let centre = pos2((pasted.x + pasted.width / 2.0) as f32, (pasted.y + pasted.height / 2.0) as f32);
        assert!(close(centre, scene), "pasted at {centre:?}, pointer at {scene:?}");

        // Cut removes it and leaves it on the clipboard; one undo brings it back.
        h.frame(vec![Event::Cut]);
        assert!(h.copied.take().is_some());
        assert_eq!(live(&h), 1);
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        assert_eq!(live(&h), 2);

        // Anything that isn't Excalidraw's clipboard JSON is pasted as text.
        h.frame(vec![Event::Paste("hello".into())]);
        let [id] = h.doc.selection() else { panic!("the pasted text is selected") };
        assert_eq!(h.doc.element(id).unwrap().text, "hello");

        // Shift held (Cmd+Shift+V reaches egui as the same event): one element for all the lines.
        let text_elements = |h: &Harness| h.doc.elements().iter().filter(|e| e.kind == "text" && !e.is_deleted).count();
        let before = text_elements(&h);
        h.frame(vec![Event::Paste("one\ntwo".into())]);
        assert_eq!(text_elements(&h), before + 2, "a plain Cmd+V pastes a line each");
        h.modifiers = EguiModifiers::SHIFT;
        h.frame(vec![Event::Paste("one\ntwo".into())]);
        h.modifiers = EguiModifiers::NONE;
        assert_eq!(text_elements(&h), before + 3, "Shift pastes them as one element");
        let [id] = h.doc.selection() else { panic!("the pasted text is selected") };
        assert_eq!(h.doc.element(id).unwrap().text, "one\ntwo");
    }

    #[test]
    fn a_cut_the_clipboard_refuses_removes_nothing() {
        let mut h = Harness::new();
        h.key_with(Key::A, EguiModifiers::COMMAND);
        let live = |h: &Harness| h.doc.elements().iter().filter(|e| !e.is_deleted).count();
        let refused = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let log = refused.clone();
        h.canvas.write_text = Box::new(move |text| {
            log.borrow_mut().push(text.to_string());
            ClipboardWrite::Failed
        });

        h.frame(vec![Event::Cut]);
        assert_eq!(live(&h), 1, "still there");
        assert_eq!(h.doc.selection(), ["a"], "and still selected");
        assert!(h.copied.is_none(), "egui isn't asked to write it either");
        let error = h.canvas.error.take().expect("the user is told");
        assert!(error.starts_with("Couldn't cut"), "{error}");
        assert!(refused.borrow()[0].contains("excalidraw/clipboard"), "the same text a copy writes");

        h.frame(vec![Event::Copy]);
        assert!(h.copied.is_none());
        assert!(h.canvas.error.take().is_some_and(|e| e.starts_with("Couldn't copy")));

        // No clipboard of our own (Wayland without data-control or X11): egui's write it is.
        h.canvas.write_text = Box::new(|_| ClipboardWrite::Unavailable);
        h.frame(vec![Event::Cut]);
        let copied = h.copied.take().expect("handed to egui");
        assert_eq!(copied, refused.borrow()[0], "identical text");
        assert_eq!(live(&h), 0);
        assert!(h.canvas.error.is_none());
    }

    #[test]
    fn an_image_only_paste_without_a_clipboard_says_why() {
        let mut h = Harness::new();
        let up = Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: false,
            repeat: false,
            modifiers: EguiModifiers::COMMAND,
        };
        // An empty clipboard, or one without an image: nothing happens, nothing is said.
        h.frame(vec![up.clone()]);
        assert!(h.canvas.error.is_none());

        h.canvas.read_image = Box::new(|| Err(ClipboardUnavailable));
        // Text still pastes through egui, with nothing to say.
        h.frame(vec![Event::Paste("caption".into())]);
        h.frame(vec![up.clone()]);
        assert!(h.canvas.error.is_none());
        assert!(h.doc.elements().iter().any(|e| e.text == "caption"));
        // Only the key's release: the paste was for an image that can't be read here.
        h.frame(vec![up]);
        assert_eq!(h.canvas.error.take().as_deref(), Some(image_input::NO_IMAGE_CLIPBOARD));
    }

    /// A 40x20 opaque red image, as a clipboard reader that counts how often it was asked.
    fn image_clipboard(h: &mut Harness) -> std::rc::Rc<std::cell::Cell<usize>> {
        let asked = std::rc::Rc::new(std::cell::Cell::new(0));
        let counter = asked.clone();
        h.canvas.read_image = Box::new(move || {
            counter.set(counter.get() + 1);
            let pixels = [255, 0, 0, 255].repeat(40 * 20);
            Ok(Some(ClipboardImage::Rgba { width: 40, height: 20, pixels }))
        });
        asked
    }

    fn images(h: &Harness) -> Vec<String> {
        h.doc.elements().iter().filter(|e| e.kind == "image" && !e.is_deleted).map(|e| e.id.clone()).collect()
    }

    #[test]
    fn cmd_v_with_only_an_image_on_the_clipboard_pastes_it_when_the_key_comes_up() {
        let mut h = Harness::new();
        let asked = image_clipboard(&mut h);
        h.key(Key::R);
        let at = pos2(200.0, 150.0);
        h.hover(at);
        let scene = h.scene_under(at);
        // egui-winit swallows the press of Cmd+V and sends nothing for it when the clipboard has
        // no text; only the release arrives.
        let up = |modifiers| Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: false,
            repeat: false,
            modifiers,
        };
        h.frame(vec![up(EguiModifiers::COMMAND)]);
        let [id] = &images(&h)[..] else { panic!("one image pasted") };
        assert_eq!(h.doc.selection(), std::slice::from_ref(id), "the image is selected");
        let el = h.doc.element(id).unwrap();
        assert_eq!((el.width, el.height), (40.0, 20.0));
        let centre = pos2((el.x + el.width / 2.0) as f32, (el.y + el.height / 2.0) as f32);
        assert!(close(centre, scene), "pasted at {centre:?}, pointer at {scene:?}");
        assert_eq!(h.editor.tool, Tool::Rectangle, "an image paste keeps the tool, like Excalidraw");
        // Ctrl released before V: the release still counts.
        h.frame(vec![up(EguiModifiers::NONE)]);
        assert_eq!(images(&h).len(), 2);
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        assert_eq!(images(&h).len(), 1, "each paste is one undo entry");

        // A V typed as the selection tool's key is not a paste.
        let before = asked.get();
        h.key(Key::V);
        assert_eq!(h.editor.tool, Tool::Selection);
        assert_eq!(asked.get(), before, "the clipboard isn't even read");
    }

    #[test]
    fn an_image_on_the_clipboard_wins_over_text_like_in_excalidraw() {
        let mut h = Harness::new();
        image_clipboard(&mut h);
        let down = Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: false,
            repeat: false,
            modifiers: EguiModifiers::COMMAND,
        };
        // With text, egui-winit sends the paste for the press, then the release: one image.
        h.frame(vec![Event::Paste("caption".into())]);
        h.frame(vec![down.clone()]);
        assert_eq!(images(&h).len(), 1);
        assert!(h.doc.elements().iter().all(|e| e.kind != "text"), "the text is not pasted");

        // No image: the text is pasted, and the key's release pastes nothing more.
        h.canvas.read_image = Box::new(|| Ok(None));
        h.frame(vec![Event::Paste("caption".into())]);
        h.frame(vec![down]);
        let [id] = h.doc.selection() else { panic!("the text is selected") };
        assert_eq!(h.doc.element(id).unwrap().text, "caption");
        assert_eq!(images(&h).len(), 1);
    }

    #[test]
    fn tool_keys_switch_tools_and_q_locks() {
        let mut h = Harness::new();
        for (key, tool) in [
            (Key::R, Tool::Rectangle),
            (Key::Num4, Tool::Ellipse),
            (Key::A, Tool::Arrow),
            (Key::Num7, Tool::Freedraw),
            (Key::T, Tool::Text),
            (Key::E, Tool::Eraser),
            (Key::F, Tool::Frame),
            (Key::V, Tool::Selection),
        ] {
            h.key(key);
            assert_eq!(h.editor.tool, tool, "{key:?}");
        }
        h.key(Key::Q);
        assert!(h.editor.tool_lock);
        h.key(Key::Q);
        assert!(!h.editor.tool_lock);
    }

    #[test]
    fn cmd_g_groups_and_cmd_shift_g_ungroups() {
        let mut h = Harness::new();
        // A second shape, drawn on the empty strip below the first.
        h.key(Key::R);
        h.drag(PointerButton::Primary, pos2(50.0, 480.0), pos2(200.0, 560.0));
        h.key_with(Key::A, EguiModifiers::COMMAND);
        assert_eq!(h.doc.selection().len(), 2);
        h.key_with(Key::G, EguiModifiers::COMMAND);
        let groups = h.doc.element("a").unwrap().group_ids.clone();
        assert_eq!(groups.len(), 1);
        assert!(h.doc.elements().iter().all(|e| e.group_ids == groups));
        // A click on one selects both.
        h.key(Key::Escape);
        h.click(h.on_canvas(pos2(400.0, 200.0)));
        assert_eq!(h.doc.selection().len(), 2);
        h.key_with(Key::G, EguiModifiers { shift: true, ..EguiModifiers::COMMAND });
        assert!(h.doc.elements().iter().all(|e| e.group_ids.is_empty()));
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        assert!(h.doc.elements().iter().all(|e| e.group_ids == groups), "undo regroups");
    }

    #[test]
    fn the_f_key_draws_a_frame() {
        let mut h = Harness::new();
        h.key(Key::F);
        assert_eq!(h.editor.tool, Tool::Frame);
        let a = h.on_canvas(pos2(0.0, 0.0));
        h.drag(PointerButton::Primary, a - vec2(20.0, 20.0), h.on_canvas(pos2(800.0, 400.0)) + vec2(20.0, 20.0));
        let frame = h.doc.elements().iter().find(|e| e.kind == "frame").expect("a frame").id.clone();
        assert_eq!(h.doc.element("a").unwrap().frame_id.as_deref(), Some(frame.as_str()));
        assert_eq!(h.editor.tool, Tool::Selection);
    }

    #[test]
    fn double_clicking_a_frame_name_renames_the_frame() {
        let mut h = Harness::new();
        h.doc = Document::load_str(
            r##"{"type":"excalidraw","version":2,"elements":[{"id":"f","type":"frame","x":0,"y":0,"width":800,
            "height":400,"strokeColor":"#bbb","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
            "roughness":0,"opacity":100,"angle":0,"seed":1,"groupIds":[],"roundness":null,"version":1,
            "versionNonce":1,"isDeleted":false,"boundElements":null,"updated":1,"link":null,"locked":false,
            "frameId":null,"strokeStyle":"solid","name":null}],"appState":{}}"##,
        )
        .unwrap();
        h.canvas.fit();
        h.frames(2);
        let label = h.doc.frame_name_rect("f").unwrap();
        let on_label = h.on_canvas(pos2((label.x + 10.0) as f32, (label.y + label.height / 2.0) as f32));
        h.click(on_label);
        assert_eq!(h.doc.selection(), ["f"], "a click on the name selects the frame");
        h.click(on_label);
        assert!(h.editor.frame_name.is_some(), "a double click opens the name for editing");
        h.frames(2);
        // The name opens selected, so typing replaces it.
        h.frame(vec![Event::Text("Login".into())]);
        h.key(Key::Enter);
        assert!(h.editor.frame_name.is_none());
        assert_eq!(h.doc.element("f").unwrap().name.as_deref(), Some("Login"));
        h.key_with(Key::Z, EguiModifiers::COMMAND);
        assert_eq!(h.doc.element("f").unwrap().name, None);
    }

    #[test]
    fn dragging_with_the_rectangle_tool_creates_one() {
        let mut h = Harness::new();
        h.key(Key::R);
        let (from, to) = (pos2(50.0, 480.0), pos2(200.0, 560.0));
        h.drag(PointerButton::Primary, from, to);
        let made: Vec<_> = h.doc.elements().iter().filter(|e| e.id != "a").collect();
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].kind, "rectangle");
        let zoom = f64::from(h.canvas.view.zoom);
        assert!((made[0].width - 150.0 / zoom).abs() < 0.01 && (made[0].height - 80.0 / zoom).abs() < 0.01);
        assert_eq!(h.editor.tool, Tool::Selection);
    }

    #[test]
    fn typing_in_the_text_editor_commits_text_with_escape() {
        let mut h = Harness::new();
        h.key(Key::T);
        h.click(pos2(100.0, 520.0));
        assert!(h.editor.is_editing_text());
        h.frames(2);
        h.frame(vec![Event::Text("Hi there".into())]);
        h.frames(2);
        assert_eq!(h.editor.text.as_ref().unwrap().text, "Hi there");
        h.key(Key::Escape);
        assert!(!h.editor.is_editing_text());
        let text: Vec<_> = h.doc.elements().iter().filter(|e| e.kind == "text" && !e.is_deleted).collect();
        assert_eq!(text.len(), 1);
        assert_eq!(text[0].text, "Hi there");
        // Tool keys typed into the text box are text, not tool switches.
        h.key(Key::T);
        h.click(pos2(100.0, 540.0));
        h.frames(2);
        h.frame(vec![Event::Text("r".into())]);
        h.frames(1);
        assert_eq!(h.editor.tool, Tool::Text);
        h.key(Key::Escape);
    }

    #[test]
    fn clicking_away_commits_the_text() {
        let mut h = Harness::new();
        h.key(Key::T);
        h.click(pos2(100.0, 520.0));
        h.frames(2);
        h.frame(vec![Event::Text("Bye".into())]);
        h.frames(2);
        h.click(pos2(700.0, 560.0));
        assert!(!h.editor.is_editing_text());
        assert!(h.doc.elements().iter().any(|e| e.kind == "text" && e.text == "Bye"));
    }

    #[test]
    fn pointer_input_over_other_ui_does_not_reach_the_canvas() {
        // The toolbar sits above the canvas; a press there must not start a box selection.
        let mut h = Harness::new();
        h.cover = true;
        h.frames(2);
        h.hover(pos2(400.0, 30.0));
        h.press(PointerButton::Primary, pos2(400.0, 30.0), true);
        assert!(!h.editor.is_dragging());
        h.press(PointerButton::Primary, pos2(400.0, 30.0), false);
        // Next to it the canvas still takes the press.
        h.hover(pos2(100.0, 30.0));
        h.press(PointerButton::Primary, pos2(100.0, 30.0), true);
        assert!(h.editor.is_dragging());
        h.press(PointerButton::Primary, pos2(100.0, 30.0), false);
    }
}
