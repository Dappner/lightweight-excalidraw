//! The lossless editable document: load, save, element access and selection.
//!
//! Every element is kept twice: as the raw JSON object it was read from (so unknown fields,
//! key order and formatting survive) and as the typed [`Element`] the renderer and the editing
//! code work on. Edits change the typed element; the changed fields are then written back into
//! the raw object (like Excalidraw's `mutateElement`, which also bumps `version`, regenerates
//! `versionNonce` and sets `updated`).

use std::{collections::HashMap, path::Path, sync::Arc};

use serde_json::{Map, Value};

use crate::{Element, Error, Scene, history::History};

/// The on-disk container of a drawing. Saving keeps the container it was loaded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Plain `.excalidraw` JSON.
    Excalidraw,
    /// Obsidian `.excalidraw.md` with a `compressed-json` (LZ-String base64) block.
    ObsidianCompressed,
    /// Obsidian `.excalidraw.md` with a plain `json` block.
    ObsidianPlain,
}

/// An editable drawing. See the crate docs for the overall flow.
#[derive(Debug)]
pub struct Document {
    pub(crate) format: Format,
    /// Everything of the file around the elements: top-level keys (`type`, `version`, `source`,
    /// `appState`, `files`, unknown keys) as parsed. `elements` is replaced on save.
    pub(crate) root: Map<String, Value>,
    /// Obsidian markdown around the drawing block (`None` for plain JSON).
    pub(crate) markdown: Option<crate::document::MarkdownParts>,
    /// Typed elements in z-order, including deleted ones. This is what the renderer draws.
    pub(crate) scene: Scene,
    /// The raw JSON of each element, parallel to `scene.elements`.
    pub(crate) raw: Vec<Map<String, Value>>,
    /// `id` to position in `scene.elements`.
    pub(crate) index: HashMap<String, usize>,
    pub(crate) selection: Vec<String>,
    pub(crate) history: History,
    pub(crate) revision: u64,
    pub(crate) saved_revision: u64,
    pub(crate) snapshot: Option<Arc<Scene>>,
}

/// The parts of an Obsidian markdown file around the drawing JSON.
#[derive(Debug, Clone, Default)]
pub struct MarkdownParts {
    pub before: String,
    pub after: String,
}

impl Document {
    /// An empty drawing in plain `.excalidraw` JSON.
    pub fn new() -> Document {
        todo!("implemented in the next commits")
    }

    /// Load a `.excalidraw` or `.excalidraw.md` file.
    pub fn load(path: &Path) -> Result<Document, Error> {
        let text = std::fs::read_to_string(path)?;
        Self::load_str(&text)
    }

    /// Parse the text of a `.excalidraw` or `.excalidraw.md` file.
    pub fn load_str(text: &str) -> Result<Document, Error> {
        todo!("implemented in the next commits")
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Serialise the whole file (JSON, or markdown with the re-encoded drawing block).
    /// Elements that were never touched are written exactly as they were read.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        todo!("implemented in the next commits")
    }

    /// Write the file atomically (temporary file in the same directory, then rename) and return
    /// the bytes written, so the app can recognise its own write in the file watcher. Marks the
    /// document as saved ([`Document::is_dirty`] becomes `false`).
    pub fn save(&mut self, path: &Path) -> Result<Vec<u8>, Error> {
        todo!("implemented in the next commits")
    }

    /// Whether the document changed since it was loaded or last saved.
    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Increases on every change to the elements (including undo and redo). Use it as a scene id.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The scene for rendering, including deleted elements (the renderer skips those).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// A cheap-to-clone handle on the current scene for the render worker. Cloned lazily and
    /// cached until the next change; geometry caches are shared between snapshots.
    pub fn snapshot(&self) -> Arc<Scene> {
        todo!("implemented in the next commits")
    }

    /// All elements in z-order (back to front), including deleted ones.
    pub fn elements(&self) -> &[Element] {
        &self.scene.elements
    }

    /// The element with this id (deleted ones too).
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.index.get(id).map(|&i| &self.scene.elements[i])
    }

    /// The raw JSON object of an element, as it will be saved.
    pub fn raw_element(&self, id: &str) -> Option<&Map<String, Value>> {
        self.index.get(id).map(|&i| &self.raw[i])
    }

    /// The text element bound to a container (shape or arrow), if it has one.
    pub fn bound_text(&self, container_id: &str) -> Option<&Element> {
        todo!("implemented in the next commits")
    }

    /// Selected element ids, in the order they were selected. Only live elements are selected.
    pub fn selection(&self) -> &[String] {
        &self.selection
    }

    /// Replace the selection (ids that do not exist or are deleted are ignored).
    pub fn set_selection(&mut self, ids: &[String]) {
        todo!("implemented in the next commits")
    }

    /// Add the element if it is not selected, remove it otherwise (Shift-click).
    pub fn toggle_selected(&mut self, id: &str) {
        todo!("implemented in the next commits")
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// Select every live element that is not bound text (Cmd+A).
    pub fn select_all(&mut self) {
        todo!("implemented in the next commits")
    }

    /// Common bounds of the elements (rotation aware), `None` if none exist.
    pub fn common_bounds(&self, ids: &[String]) -> Option<crate::Rect> {
        todo!("implemented in the next commits")
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}
