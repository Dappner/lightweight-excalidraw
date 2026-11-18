//! Text creation and editing, including text bound inside shapes and arrows.
//!
//! Ported from `textElement.ts` (`redrawTextBoundingBox`, `handleBindTextResize`,
//! `getBoundTextMaxWidth`, `getBoundTextElementPosition`, `computeContainerDimensionForBoundText`),
//! `textMeasurements.ts` (`measureText`), `textWrapping.ts` (`wrapText`) and the commit logic of
//! `textWysiwyg.tsx`. Text is measured with the renderer's font metrics, so layout matches what
//! the renderer draws.
//!
//! The app shows a text editor overlay at [`TextEditorLayout`], forwards each change to
//! [`Document::update_text_edit`] (which re-wraps and grows the container) and ends the session
//! with [`Document::finish_text_edit`]. While a session is open the edited element is hidden
//! from the scene (the overlay draws it).

use crate::{Document, Point};

/// Where a text session happens.
#[derive(Debug, Clone, PartialEq)]
pub enum TextTarget {
    /// New standalone text with its top-left at this scene position (text tool click,
    /// double-click on empty canvas).
    New { at: Point },
    /// Text inside a shape or arrow: edits its bound text, or creates it (double-click, Enter).
    InContainer(String),
    /// An existing standalone text element (double-click on text).
    Existing(String),
}

/// An open text session.
#[derive(Debug, Clone)]
pub struct TextEdit {
    pub(crate) id: String,
    pub(crate) container: Option<String>,
    pub(crate) is_new: bool,
}

impl TextEdit {
    /// The text element being edited.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn container(&self) -> Option<&str> {
        self.container.as_deref()
    }
}

/// Where and how the app draws its text editor overlay (all scene units; the app scales by zoom).
#[derive(Debug, Clone, PartialEq)]
pub struct TextEditorLayout {
    /// Top-left of the text box before rotation, and its size.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    /// Width the text wraps at inside a container; `None` for auto-sizing standalone text.
    pub max_width: Option<f64>,
    pub font_family: i64,
    pub font_size: f64,
    pub line_height: f64,
    pub text_align: String,
    pub vertical_align: String,
    pub color: String,
    /// 0 to 100.
    pub opacity: f64,
}

impl Document {
    /// Open a text session. `None` if the target does not exist or cannot hold text.
    pub fn begin_text_edit(&mut self, target: TextTarget) -> Option<TextEdit> {
        todo!("implemented in the next commits")
    }

    /// The current text of the session as the user should see it in the editor (the unwrapped
    /// `originalText`).
    pub fn text_edit_content(&self, edit: &TextEdit) -> String {
        todo!("implemented in the next commits")
    }

    /// Apply the editor's content: store it as `originalText`, wrap it to the container, size the
    /// element (standalone text auto-sizes width and height) and grow / recentre the container.
    pub fn update_text_edit(&mut self, edit: &TextEdit, text: &str) {
        todo!("implemented in the next commits")
    }

    /// Layout of the editor overlay for the current content.
    pub fn text_editor_layout(&self, edit: &TextEdit) -> Option<TextEditorLayout> {
        todo!("implemented in the next commits")
    }

    /// End the session with the final content and commit one undo entry (which includes the
    /// creation for new text). Empty text deletes the element: a new element leaves no trace, an
    /// existing one is marked deleted and unbound from its container. Returns the id that should
    /// be selected afterwards (the container for bound text), `None` if the text is gone.
    pub fn finish_text_edit(&mut self, edit: TextEdit, text: &str) -> Option<String> {
        todo!("implemented in the next commits")
    }
}

/// Size of `text` in the given font, `(width, height)` like Excalidraw's `measureText`: the
/// widest line, and `lines * font_size * line_height`. `line_height` is the unitless multiplier
/// (see `getLineHeight`; 1.25 for Excalifont).
pub fn measure_text(text: &str, font_family: i64, font_size: f64, line_height: f64) -> (f64, f64) {
    todo!("implemented in the next commits")
}

/// Excalidraw's `wrapText`: break `text` into lines no wider than `max_width`, at word
/// boundaries, breaking long words by character.
pub fn wrap_text(text: &str, font_family: i64, font_size: f64, max_width: f64) -> String {
    todo!("implemented in the next commits")
}
