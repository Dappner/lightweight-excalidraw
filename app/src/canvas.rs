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
use crate::overlay::{self, Mapper};
use crate::render::{MAX_TEXTURE_PIXELS, Renderer, Request};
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
            pending_fit: true,
            fit_follows_size: false,
            pan: None,
            captured: false,
            text_rect: None,
            render_ms: Vec::new(),
        }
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

    /// Drops what's on screen so the next scene starts clean.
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
        let ppp = ui.ctx().pixels_per_point();
        let scene = doc.snapshot();

        if self.pending_fit || (self.fit_follows_size && resized) {
            self.view = fit_view(&scene, canvas);
            self.pending_fit = false;
            self.fit_follows_size = true;
        }
        editor.zoom = f64::from(self.view.zoom);
        self.interact(ui, &response, rect, doc, editor);

        if let Some(frame) = self.renderer.poll() {
            let [w, h] = frame.size;
            let image = ColorImage { size: frame.size, source_size: vec2(w as f32, h as f32), pixels: frame.pixels };
            match &mut self.texture {
                Some(texture) => texture.set(image, TEXTURE),
                None => self.texture = Some(ui.ctx().load_texture("canvas", image, TEXTURE)),
            }
            self.render_ms.push(frame.render_ms);
            self.shown = Some(frame.request);
        }

        // The document may have changed while handling input; draw what it is now.
        let scene = doc.snapshot();
        let scene_id = (generation << 32) | (doc.revision() & 0xffff_ffff);
        let margin = margin_for(canvas, ppp);
        let want = Request { scene: scene.clone(), scene_id, view: self.view, canvas, margin, ppp };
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
                        overlay::eraser_cursor(painter, at, ui.ctx().style().visuals.dark_mode);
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
        let keyboard_free = !ctx.wants_keyboard_input() && !editor.is_editing_text();
        if keyboard_free {
            self.keys(ui, doc, editor);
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
                Event::PointerGone => {
                    if !self.captured {
                        editor.pointer_left();
                    }
                }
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
            if m.command && !m.alt {
                match key {
                    Key::D => editor.command(doc, Command::Duplicate),
                    Key::A => editor.command(doc, Command::SelectAll),
                    Key::Z if m.shift => editor.command(doc, Command::Redo),
                    Key::Z => editor.command(doc, Command::Undo),
                    Key::Y => editor.command(doc, Command::Redo),
                    Key::Enter => editor.command(doc, Command::Enter),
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

    /// Whether the texture on screen is too stale or too small for `want`.
    fn needs_frame(&self, want: &Request) -> bool {
        let Some(shown) = &self.shown else { return true };
        if shown.scene_id != want.scene_id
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

fn fit_view(scene: &Scene, canvas: Vec2) -> View {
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
    use eframe::egui::{CentralPanel, Event, Frame, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput};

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
        scene: Arc<Scene>,
        time: f64,
        size: Vec2,
        modifiers: Modifiers,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = Context::default();
            let scene = excalidraw_render::load_str(
                r##"{"elements":[{"id":"a","type":"rectangle","x":0,"y":0,"width":800,"height":400,
                "strokeColor":"#000000","backgroundColor":"transparent","fillStyle":"solid",
                "strokeWidth":2,"roughness":0,"opacity":100,"angle":0,"seed":1}]}"##,
            )
            .unwrap();
            let canvas = Canvas::new(&ctx);
            let mut h = Self {
                ctx,
                canvas,
                scene: Arc::new(scene),
                time: 0.0,
                size: vec2(800.0, 600.0),
                modifiers: Modifiers::NONE,
            };
            // Two frames: the first lays the canvas out, the second can hit-test against it.
            h.frame(vec![]);
            h.frame(vec![]);
            h
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                modifiers: self.modifiers,
                events,
                ..Default::default()
            };
            let Self { ctx, canvas, scene, .. } = self;
            let _ = ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| canvas.show(ui, scene, 1));
            });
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

        fn drag(&mut self, button: PointerButton, from: Pos2, to: Pos2) {
            let m = self.modifiers;
            self.hover(from);
            self.frame(vec![Event::PointerButton { pos: from, button, pressed: true, modifiers: m }]);
            self.frame(vec![Event::PointerMoved(from + (to - from) * 0.5)]);
            self.frame(vec![Event::PointerMoved(to)]);
            self.frame(vec![Event::PointerButton { pos: to, button, pressed: false, modifiers: m }]);
            self.frames(2);
        }

        fn key(&mut self, key: Key) {
            let m = self.modifiers;
            self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: m }]);
            self.frame(vec![Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: m }]);
        }

        fn scene_under(&self, canvas_point: Pos2) -> Pos2 {
            self.canvas.view.canvas_to_scene(canvas_point)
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
        h.modifiers = Modifiers::COMMAND;
        h.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, 80.0),
            modifiers: Modifiers::COMMAND,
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
            modifiers: Modifiers::NONE,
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
    }

    #[test]
    fn space_drag_and_plain_drag_pan() {
        let mut h = Harness::new();
        let probe = pos2(100.0, 100.0);
        let before = h.canvas.view.scene_to_canvas(probe);
        h.frame(vec![Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.drag(PointerButton::Primary, pos2(300.0, 300.0), pos2(250.0, 330.0));
        let moved = h.canvas.view.scene_to_canvas(probe) - before;
        assert!((moved - vec2(-50.0, 30.0)).length() < 1.0, "moved {moved:?}");
    }

    #[test]
    fn arrow_keys_pan_and_shift_goes_faster() {
        let mut h = Harness::new();
        let probe = pos2(100.0, 100.0);
        let before = h.canvas.view.scene_to_canvas(probe);
        h.key(Key::ArrowRight);
        assert!(close(h.canvas.view.scene_to_canvas(probe), before + vec2(-ARROW_STEP, 0.0)));
        h.modifiers = Modifiers::SHIFT;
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
}
