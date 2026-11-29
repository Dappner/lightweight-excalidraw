//! Renaming a frame: a one-line field over the frame's name label, opened by double-clicking the
//! label (Excalidraw's `renderFrameNames` `<input>` while `editingFrame` is set). Enter, Escape or
//! clicking elsewhere keeps what was typed; an empty name goes back to the default "Frame".

use eframe::egui::{Area, Color32, Context, FontId, Id, Key, Modifiers, Order, text::CCursorRange};
use excalidraw_edit::{Document, Point};

use crate::overlay::Mapper;
use crate::ui::{INLINE_PADDING, island};

/// `--color-gray-80`.
const INK: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);

/// A frame name being edited.
#[derive(Debug)]
pub struct FrameNameSession {
    pub frame: String,
    pub text: String,
    /// Just opened: the field still has to take the keyboard focus.
    pub fresh: bool,
}

impl FrameNameSession {
    pub fn new(doc: &Document, frame: &str) -> Option<Self> {
        let el = doc.element(frame)?;
        Some(Self { frame: frame.to_string(), text: excalidraw_edit::frame_title(el), fresh: true })
    }
}

/// Shows the field for `session`. Returns whether to rename and close (Enter, Escape or a click
/// elsewhere); `None` once the frame is gone. `background` is the drawing's own background; in
/// the dark theme (`dark`) the whole field goes through `THEME_FILTER`, as Excalidraw's `<input>`
/// does, ring (the dark theme's `--color-primary`) included.
pub fn show(
    ctx: &Context,
    m: &Mapper,
    doc: &Document,
    session: &mut FrameNameSession,
    background: Color32,
    dark: bool,
) -> Option<bool> {
    let label = doc.frame_name_rect(&session.frame, f64::from(m.view.zoom))?;
    let id = Id::new("frame-name");
    let finish_key =
        ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Escape));
    let at = m.pt(Point::new(label.x, label.y)) - eframe::egui::vec2(INLINE_PADDING, INLINE_PADDING);
    // `fontFamily: "Assistant"`, `fontSize: "14px"`: screen pixels, whatever the zoom, like the
    // label it replaces.
    let family = crate::text_editor::ensure_font(ctx, excalidraw_render::text::ASSISTANT);
    let font = FontId::new(excalidraw_edit::FRAME_NAME_FONT_SIZE as f32, family);
    let shown = Area::new(id.with("area"))
        .order(Order::Foreground)
        .fixed_pos(at)
        .constrain(false)
        .show(ctx, |ui| island::inline_text_field(ui, id, &mut session.text, font, INK, background, dark));
    let response = shown.inner;
    if session.fresh && !ctx.input(|i| i.pointer.any_down()) {
        session.fresh = false;
        response.request_focus();
        // `onFocus`: the whole name is selected.
        let len = session.text.chars().count();
        let mut state = eframe::egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            eframe::egui::text::CCursor::new(0),
            eframe::egui::text::CCursor::new(len),
        )));
        state.store(ctx, id);
    }
    Some(finish_key || (!session.fresh && response.lost_focus()))
}
