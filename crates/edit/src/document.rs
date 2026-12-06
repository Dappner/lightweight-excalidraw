//! The lossless editable document: load, save, element access and selection.
//!
//! Every element is kept twice: as the raw JSON object it was read from (so unknown fields,
//! key order and values survive) and as the typed [`Element`] the renderer and the editing
//! code work on. Edits change the typed element; the changed fields are then written back into
//! the raw object, and like Excalidraw's `mutateElement` the element's `version` is bumped, its
//! `versionNonce` regenerated and `updated` set.

use std::{collections::HashMap, path::Path, sync::Arc};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{
    Element, Error, Rect, Scene,
    findex::generate_key_between,
    history::{ElementState, History},
    markdown::{self, Markdown},
    random::{now_ms, random_id, random_integer},
};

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

/// How the JSON text of the file was laid out, so saving keeps it.
#[derive(Debug, Clone)]
struct Layout {
    bom: bool,
    /// `None`: compact (what `JSON.stringify(x)` writes). Otherwise the indent string.
    indent: Option<String>,
    trailing_newline: bool,
}

impl Layout {
    fn detect(text: &str) -> Layout {
        let bom = text.starts_with('\u{feff}');
        let t = text.trim_start_matches('\u{feff}');
        let indent = match t.find('\n') {
            Some(nl) if t[..nl].trim_end() == "{" => {
                let ws: String = t[nl + 1..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                Some(if ws.is_empty() { "  ".to_string() } else { ws })
            }
            _ => None,
        };
        Layout { bom, indent, trailing_newline: t.ends_with('\n') }
    }

    /// Writes `value` as JSON in this layout (without the byte-order mark).
    fn write(&self, value: &impl serde::Serialize, mut out: impl std::io::Write) -> Result<(), Error> {
        match &self.indent {
            Some(indent) => {
                let fmt = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
                let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
                value.serialize(&mut ser)?;
            }
            None => serde_json::to_writer(&mut out, value)?,
        }
        if self.trailing_newline {
            out.write_all(b"\n")?;
        }
        Ok(())
    }
}

/// The JSON of a document, written straight from its parts: nothing is copied to put the
/// elements and the files' data back where the file has them.
struct Root<'a>(&'a Document);

impl serde::Serialize for Root<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let doc = self.0;
        let mut map = serializer.serialize_map(Some(doc.root.len()))?;
        for (key, value) in &doc.root {
            match (key.as_str(), value) {
                ("elements", _) => map.serialize_entry(key, &doc.raw)?,
                ("files", Value::Object(files)) => map.serialize_entry(key, &Files(doc, files))?,
                _ => map.serialize_entry(key, value)?,
            }
        }
        map.end()
    }
}

/// `files`, each with the data URL the scene holds for it.
struct Files<'a>(&'a Document, &'a Map<String, Value>);

impl serde::Serialize for Files<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.1.len()))?;
        for (id, value) in self.1 {
            match (value, self.0.held_data_url(id)) {
                (Value::Object(file), Some(url)) => map.serialize_entry(id, &File(file, url))?,
                _ => map.serialize_entry(id, value)?,
            }
        }
        map.end()
    }
}

struct File<'a>(&'a Map<String, Value>, &'a str);

impl serde::Serialize for File<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in self.0 {
            if key == "dataURL" {
                map.serialize_entry(key, self.1)?;
            } else {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

/// Compares what is written with `rest`, stopping at the first difference.
struct Same<'a> {
    rest: &'a [u8],
}

impl std::io::Write for Same<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self.rest.strip_prefix(bytes) {
            Some(rest) => {
                self.rest = rest;
                Ok(bytes.len())
            }
            None => Err(std::io::Error::other("differs")),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Moves the data URL of a file's raw JSON into the typed file the scene holds, leaving `null`
/// behind: a file's data, by far the largest part of a drawing with images, is kept once.
/// [`Document::held_data_url`] finds it again. `None`, and `value` as it was, if this is not a
/// valid file.
fn adopt_file(value: &mut Value) -> Option<excalidraw_render::model::BinaryFile> {
    use excalidraw_render::model::BinaryFile;
    let url = match value.get_mut("dataURL") {
        Some(slot @ Value::String(_)) => match slot.take() {
            Value::String(url) => Some(url),
            _ => None,
        },
        _ => None,
    };
    match (BinaryFile::deserialize(&*value), url) {
        (Ok(mut file), Some(url)) => {
            file.data_url = Some(url.into());
            Some(file)
        }
        (Ok(file), None) => Some(file),
        (Err(_), url) => {
            if let (Some(url), Some(slot)) = (url, value.get_mut("dataURL")) {
                *slot = Value::String(url);
            }
            None
        }
    }
}

/// An editable drawing. See the crate docs for the overall flow.
#[derive(Debug)]
pub struct Document {
    pub(crate) format: Format,
    layout: Layout,
    /// Top-level keys of the file as parsed (`type`, `version`, `source`, `appState`, `files`,
    /// unknown keys). `elements` is a placeholder holding its position; it is replaced on save.
    /// A file the scene has (`scene.files`) has `null` for its `dataURL` here: the scene's copy
    /// is the only one, and is written in its place ([`Document::held_data_url`]).
    pub(crate) root: Map<String, Value>,
    /// The Obsidian markdown around the drawing block (`None` for plain JSON).
    markdown: Option<Markdown>,
    /// The file as read, until the first change: saving an untouched document writes it back
    /// byte for byte. Only kept if serialising the document would write anything else.
    original: Option<String>,
    /// Typed elements in z-order, including deleted ones. This is what the renderer draws.
    /// Copy-on-write: a snapshot held by the render worker is not disturbed by edits.
    pub(crate) scene: Arc<Scene>,
    /// The raw JSON of each element, parallel to `scene.elements`.
    pub(crate) raw: Vec<Map<String, Value>>,
    /// `id` to position in `scene.elements`.
    pub(crate) index: HashMap<String, usize>,
    pub(crate) selection: Vec<String>,
    /// `editingGroupId`: the group entered by double-click (or Cmd/Ctrl-click), so its members
    /// are selected one by one. Not stored in the file.
    pub(crate) editing_group: Option<String>,
    pub(crate) history: History,
    pub(crate) revision: u64,
    /// Bumped by changes that only affect what is drawn (hidden or faded elements).
    pub(crate) display_epoch: u64,
    saved_revision: u64,
    pub(crate) geometry: crate::bounds::GeometryCache,
    /// `currentItem*`: how the next element is created. Not stored in the file.
    pub(crate) creation: crate::style::ItemStyle,
}

impl Document {
    /// An empty drawing in plain `.excalidraw` JSON.
    pub fn new() -> Document {
        let text = r##"{
  "type": "excalidraw",
  "version": 2,
  "source": "https://excalidraw.com",
  "elements": [],
  "appState": {
    "gridSize": null,
    "viewBackgroundColor": "#ffffff"
  },
  "files": {}
}
"##;
        Self::load_str(text).expect("the empty document parses")
    }

    /// Load a `.excalidraw` or `.excalidraw.md` file.
    pub fn load(path: &Path) -> Result<Document, Error> {
        Self::load_text(std::fs::read_to_string(path)?)
    }

    /// Parse the text of a `.excalidraw` or `.excalidraw.md` file.
    pub fn load_str(text: &str) -> Result<Document, Error> {
        Self::load_text(text.to_string())
    }

    /// [`Document::load_str`] of text the caller is done with: it is not copied.
    pub fn load_text(text: String) -> Result<Document, Error> {
        use std::borrow::Cow;
        let trimmed = text.trim_start_matches('\u{feff}');
        let (format, markdown, json_text, layout) = if trimmed.trim_start().starts_with('{') {
            (Format::Excalidraw, None, Cow::Borrowed(trimmed), Layout::detect(&text))
        } else {
            let (md, json) = markdown::parse(trimmed)?;
            let format = if md.compressed { Format::ObsidianCompressed } else { Format::ObsidianPlain };
            let layout = Layout { bom: text.starts_with('\u{feff}'), ..Layout::detect(&json) };
            (format, Some(md), Cow::Owned(json), layout)
        };
        let Value::Object(mut root) = serde_json::from_str::<Value>(&json_text)? else {
            return Err(Error::Format("the drawing is not a JSON object".into()));
        };
        let raw_elements = match root.get_mut("elements") {
            Some(Value::Array(a)) => std::mem::take(a),
            Some(_) => return Err(Error::Format("`elements` is not an array".into())),
            None => return Err(Error::Format("the drawing has no `elements` array".into())),
        };
        let mut raw = Vec::with_capacity(raw_elements.len());
        let mut elements = Vec::with_capacity(raw_elements.len());
        let mut index = HashMap::with_capacity(raw_elements.len());
        for (i, v) in raw_elements.into_iter().enumerate() {
            // Checked first: serde would also read an `Element` from an array.
            if !v.is_object() {
                return Err(Error::Format(format!("element {i} is not a JSON object")));
            }
            let mut el = Element::deserialize(&v).map_err(|e| {
                let id = v.get("id").and_then(Value::as_str).map(|id| format!(" (`{id}`)")).unwrap_or_default();
                Error::Format(format!("element {i}{id}: {e}"))
            })?;
            let Value::Object(mut map) = v else { unreachable!("checked above") };
            // Like Excalidraw's `restoreElements`: a repeated id gets a fresh random one. Only in
            // memory: the document is not dirty, an untouched file is written back as it was, and
            // the new id is saved with the first edit.
            if index.contains_key(&el.id) {
                el.id = random_id();
                map.insert("id".into(), Value::String(el.id.clone()));
            }
            index.insert(el.id.clone(), i);
            elements.push(el);
            raw.push(map);
        }
        let app_state = root.get("appState").and_then(|v| Deserialize::deserialize(v).ok()).unwrap_or_default();
        // Entry by entry: a broken one is skipped here and kept as it is in `root` for saving.
        let mut files = HashMap::new();
        if let Some(Value::Object(raw_files)) = root.get_mut("files") {
            for (id, value) in raw_files.iter_mut() {
                if let Some(file) = adopt_file(value) {
                    files.insert(id.clone(), file);
                }
            }
        }
        drop(json_text);
        let mut scene = Scene::default();
        scene.elements = elements;
        scene.app_state = app_state;
        scene.files = Arc::new(files);
        let mut document = Document {
            format,
            layout,
            root,
            markdown,
            original: None,
            scene: Arc::new(scene),
            raw,
            index,
            selection: Vec::new(),
            editing_group: None,
            history: History::default(),
            revision: 0,
            display_epoch: 0,
            saved_revision: 0,
            geometry: Default::default(),
            creation: crate::style::ItemStyle::default(),
        };
        // Most files are written back as they were read by serialising them. The text is only
        // worth its memory (as much again as the whole document) when that isn't so.
        if !document.reproduces(&text) {
            document.original = Some(text);
        }
        Ok(document)
    }

    /// Whether serialising the document as it is writes exactly `text`. Compared as it is
    /// written: nothing is allocated, and it stops at the first difference.
    fn reproduces(&self, text: &str) -> bool {
        if self.format != Format::Excalidraw {
            // Finding out would mean compressing the drawing again; Obsidian's notes keep their text.
            return false;
        }
        let Some(json) = (if self.layout.bom { text.strip_prefix('\u{feff}') } else { Some(text) }) else {
            return false;
        };
        let mut same = Same { rest: json.as_bytes() };
        self.layout.write(&Root(self), &mut same).is_ok() && same.rest.is_empty()
    }

    /// Whether the text of the file is still held (see [`Document::to_bytes`]).
    #[cfg(test)]
    pub(crate) fn keeps_original(&self) -> bool {
        self.original.is_some()
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Serialise the whole file (JSON, or markdown with the re-encoded drawing block).
    /// Elements that were never touched are written as they were read, and an untouched
    /// document is written back byte for byte.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        if let Some(original) = &self.original {
            return Ok(original.clone().into_bytes());
        }
        self.serialize().map(String::into_bytes)
    }

    /// Always re-serialise, even if nothing changed (used by tests of the lossless round trip).
    pub fn serialize(&self) -> Result<String, Error> {
        let mut json = Vec::new();
        if self.layout.bom && self.markdown.is_none() {
            json.extend("\u{feff}".as_bytes());
        }
        self.layout.write(&Root(self), &mut json)?;
        let json = String::from_utf8(json).map_err(|_| Error::Format("invalid UTF-8 in JSON output".into()))?;
        let Some(md) = &self.markdown else { return Ok(json) };
        let mut md = md.clone();
        md.sync_text_elements(&self.text_entries());
        let mut text = md.assemble(&json);
        if self.layout.bom {
            text.insert(0, '\u{feff}');
        }
        Ok(text)
    }

    /// `(id, text)` of every live text element, for the `## Text Elements` section.
    fn text_entries(&self) -> Vec<(String, String)> {
        self.scene
            .elements
            .iter()
            .filter(|e| e.kind == "text" && !e.is_deleted)
            .map(|e| (e.id.clone(), e.original_text.clone().unwrap_or_else(|| e.text.clone())))
            .collect()
    }

    /// Write the file atomically (temporary file in the same directory, then rename) and return
    /// the bytes written, so the app can recognise its own write in the file watcher. Marks the
    /// document as saved ([`Document::is_dirty`] becomes `false`).
    pub fn save(&mut self, path: &Path) -> Result<Vec<u8>, Error> {
        let bytes = self.to_bytes()?;
        write_atomic(path, &bytes)?;
        self.saved_revision = self.revision;
        Ok(bytes)
    }

    /// Whether the document changed since it was loaded or last saved.
    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Increases on every change to what the scene shows: element changes (including undo and
    /// redo), a text element hidden while it is edited, the erase preview. Use it as a scene id.
    pub fn revision(&self) -> u64 {
        self.revision + self.display_epoch
    }

    /// The scene for rendering, including deleted elements (the renderer skips those).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// A cheap handle on the current scene for the render worker. Editing afterwards copies the
    /// scene (copy-on-write), so a snapshot never changes under the worker. Geometry caches are
    /// shared between all snapshots.
    pub fn snapshot(&self) -> Arc<Scene> {
        self.scene.clone()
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

    /// The raw JSON of an embedded file (an image), by `fileId`, as the document keeps it: without
    /// its data if the scene holds that ([`Document::held_data_url`]). [`Document::file_json`] is
    /// the whole file.
    fn raw_file(&self, id: &str) -> Option<&Value> {
        self.root.get("files")?.as_object()?.get(id)
    }

    /// The data URL of file `id` if it was moved out of the raw JSON into the scene's typed file,
    /// which is where the data of every valid file is.
    fn held_data_url(&self, id: &str) -> Option<&str> {
        let held = self.raw_file(id)?.get("dataURL").is_some_and(Value::is_null);
        self.scene.files.get(id).filter(|_| held)?.data_url.as_deref()
    }

    pub(crate) fn has_file(&self, id: &str) -> bool {
        self.raw_file(id).is_some()
    }

    /// The JSON of an embedded file as it is saved (a copy, data included).
    pub(crate) fn file_json(&self, id: &str) -> Option<Value> {
        let mut file = self.raw_file(id)?.clone();
        if let (Some(url), Some(slot)) = (self.held_data_url(id), file.get_mut("dataURL")) {
            *slot = Value::String(url.to_string());
        }
        Some(file)
    }

    /// Whether the document has a file `id` holding the same data as `other`, a file's JSON.
    pub(crate) fn file_has_data_of(&self, id: &str, other: &Value) -> bool {
        match (self.raw_file(id), self.held_data_url(id)) {
            (Some(_), Some(url)) => other.get("dataURL").and_then(Value::as_str) == Some(url),
            (Some(file), None) => file.get("dataURL") == other.get("dataURL"),
            (None, _) => false,
        }
    }

    /// Add embedded files the document does not have yet (`addMissingFiles`). Files are not part
    /// of the undo history: an unused one is harmless.
    pub(crate) fn add_files(&mut self, files: &Map<String, Value>) {
        let missing: Vec<(&String, &Value)> = files.iter().filter(|(id, _)| !self.has_file(id)).collect();
        self.put_files(missing);
    }

    /// Store embedded files, replacing any entry with the same id. Like [`Document::add_files`]
    /// not part of the undo history.
    pub(crate) fn put_files<'a>(&mut self, files: impl IntoIterator<Item = (&'a String, &'a Value)>) {
        let files: Vec<(&String, &Value)> = files.into_iter().collect();
        if files.is_empty() {
            return;
        }
        let mut typed = (*self.scene.files).clone();
        if !self.root.get("files").is_some_and(Value::is_object) {
            self.root.insert("files".into(), Value::Object(Map::new()));
        }
        let Some(Value::Object(root_files)) = self.root.get_mut("files") else { return };
        for (id, value) in files {
            let mut value = value.clone();
            match adopt_file(&mut value) {
                Some(file) => typed.insert(id.clone(), file),
                None => typed.remove(id),
            };
            root_files.insert(id.clone(), value);
        }
        self.scene_mut().files = Arc::new(typed);
        self.touch();
    }

    /// The live text element bound to a container (shape or arrow), if it has one.
    pub fn bound_text(&self, container_id: &str) -> Option<&Element> {
        let container = self.element(container_id)?;
        let id = container.bound_elements.as_ref()?.iter().find(|b| b.kind == "text")?.id.as_str();
        self.element(id).filter(|t| !t.is_deleted)
    }

    /// Selected element ids, in the order they were selected. Only live elements are selected.
    /// A selected group has all its members in here (bound text stays out: the container stands
    /// for it); see [`crate::groups`].
    pub fn selection(&self) -> &[String] {
        &self.selection
    }

    pub(crate) fn selectable(&self, id: &str) -> bool {
        self.element(id).is_some_and(|e| !e.is_deleted)
    }

    /// Replace the selection (ids that do not exist or are deleted are ignored) and select the
    /// groups of the selected elements, relative to the group being edited
    /// (`selectGroupsForSelectedElements`).
    pub fn set_selection(&mut self, ids: &[String]) {
        let mut next: Vec<String> = Vec::with_capacity(ids.len());
        for id in ids {
            if self.selectable(id) && !next.contains(id) {
                next.push(id.clone());
            }
        }
        self.selection = next;
        self.select_groups_for_selected_elements();
    }

    /// Deselect everything and leave the group being edited.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.editing_group = None;
    }

    /// Select every live, unlocked element that is not bound text (Cmd+A), with their groups
    /// (`actionSelectAll`: leaves the group being edited).
    pub fn select_all(&mut self) {
        self.editing_group = None;
        self.selection = self
            .scene
            .elements
            .iter()
            .filter(|e| !e.is_deleted && !e.locked && e.container_id.is_none() && !e.is_invisibly_small())
            .map(|e| e.id.clone())
            .collect();
        self.select_groups_for_selected_elements();
    }

    /// Common bounds of the elements (rotation aware), `None` if none exist.
    pub fn common_bounds(&self, ids: &[String]) -> Option<Rect> {
        let els: Vec<&Element> = ids.iter().filter_map(|id| self.element(id)).collect();
        crate::bounds::common_bounds(self, &els)
    }

    // ---------------------------------------------------------------- mutation core

    /// A mutable scene, cloning it first if a snapshot is still held elsewhere. Invalidates the
    /// assembled display list; the per-element geometry cache survives.
    fn scene_mut(&mut self) -> &mut Scene {
        let scene = Arc::make_mut(&mut self.scene);
        scene.invalidate();
        scene
    }

    fn state_at(&self, idx: usize) -> ElementState {
        ElementState { raw: self.raw[idx].clone(), typed: self.scene.elements[idx].clone() }
    }

    /// Record the element's pre-image for the undo entry of the current gesture. Only the first
    /// change of an element in a gesture is recorded, so the snapshot is only taken then.
    fn record_before(&mut self, id: &str, state: impl FnOnce(&Self) -> Option<ElementState>) {
        if self.history.is_recorded(id) {
            return;
        }
        let state = state(self);
        self.history.record_before(id, state, &self.selection, self.editing_group.as_deref());
    }

    /// Note that something changed: invalidates cached output and the pristine original.
    pub(crate) fn touch(&mut self) {
        self.revision += 1;
        self.original = None;
    }

    /// Change an element like Excalidraw's `mutateElement`: apply `f` to the typed element and,
    /// if anything changed, write the changed fields into the raw JSON and bump `version`,
    /// `versionNonce` and `updated`. Returns whether anything changed.
    pub(crate) fn update(&mut self, id: &str, f: impl FnOnce(&mut Element)) -> bool {
        let Some(&idx) = self.index.get(id) else { return false };
        let mut after = self.scene.elements[idx].clone();
        f(&mut after);
        if after == self.scene.elements[idx] {
            return false;
        }
        self.record_before(id, |d| Some(d.state_at(idx)));
        after.version += 1.0;
        after.version_nonce = random_integer();
        after.updated = now_ms();
        sync_raw(&mut self.raw[idx], &self.scene.elements[idx], &after);
        self.scene_mut().elements[idx] = after;
        self.touch();
        true
    }

    /// Append a point (and, unless the pressure is simulated, its pressure) to a line or stroke:
    /// the same change, raw JSON and undo record as [`Document::update`] with
    /// [`crate::linear::set_points`], without copying and re-serialising the whole element for
    /// every pointer sample. Only the new values are written into the raw JSON, which assumes its
    /// `points` / `pressures` are what `update` wrote (true for an element created in this
    /// gesture, the only caller); a raw array of another length is rewritten whole.
    pub(crate) fn append_point(&mut self, id: &str, point: [f64; 2], pressure: Option<f64>) -> bool {
        let Some(&idx) = self.index.get(id) else { return false };
        self.record_before(id, |d| Some(d.state_at(idx)));
        let el = &mut self.scene_mut().elements[idx];
        let (old_w, old_h) = (el.width, el.height);
        let (old_version, old_nonce, old_updated) = (el.version, el.version_nonce, el.updated);
        let old_len = el.points.len();
        el.points.push(point);
        let pressure = (!el.simulate_pressure).then(|| pressure.unwrap_or(0.5));
        if let Some(p) = pressure {
            el.pressures.push(p);
        }
        let (w, h) = crate::linear::size_from_points(&el.points);
        el.width = w;
        el.height = h;
        el.version += 1.0;
        el.version_nonce = random_integer();
        el.updated = now_ms();
        let el = &self.scene.elements[idx];
        // What `sync_raw` writes for this change, in the same (field) order.
        let raw = &mut self.raw[idx];
        set_changed(raw, "width", old_w, w);
        set_changed(raw, "height", old_h, h);
        append_to(raw, "points", old_len, Value::Array(vec![number(point[0]), number(point[1])]), || {
            Value::Array(el.points.iter().map(|p| Value::Array(vec![number(p[0]), number(p[1])])).collect())
        });
        if let Some(p) = pressure {
            let old_len = el.pressures.len() - 1;
            append_to(raw, "pressures", old_len, number(p), || {
                Value::Array(el.pressures.iter().copied().map(number).collect())
            });
        }
        set_changed(raw, "version", old_version, el.version);
        set_changed(raw, "versionNonce", old_nonce, el.version_nonce);
        set_changed(raw, "updated", old_updated, el.updated);
        self.touch();
        true
    }

    /// Append a new element on top of the z-order. `raw` is its JSON; the typed element is derived
    /// from it. Assigns the fractional `index` if the file uses them.
    pub(crate) fn insert(&mut self, raw: Map<String, Value>) -> Result<String, Error> {
        self.insert_at(self.raw.len(), raw)
    }

    /// Insert a new element at `position` in the z-order (0 = bottom).
    pub(crate) fn insert_at(&mut self, position: usize, mut raw: Map<String, Value>) -> Result<String, Error> {
        let position = position.min(self.raw.len());
        // Fractional index between the neighbours, when both use valid ones.
        let below = position.checked_sub(1).and_then(|i| self.scene.elements[i].index.clone());
        let above = self.scene.elements.get(position).and_then(|e| e.index.clone());
        let uses_indices = self.scene.elements.iter().any(|e| e.index.is_some()) || self.scene.elements.is_empty();
        if uses_indices
            && raw.get("index").is_none_or(Value::is_null)
            && let Some(key) = generate_key_between(below.as_deref(), above.as_deref())
        {
            raw.insert("index".into(), Value::String(key));
        }
        let v = Value::Object(raw);
        let typed = Element::deserialize(&v)?;
        let Value::Object(raw) = v else { unreachable!() };
        let id = typed.id.clone();
        self.record_before(&id, |_| None);
        self.scene_mut().elements.insert(position, typed);
        self.raw.insert(position, raw);
        // Appending (a paste of thousands of elements does it thousands of times) only adds one
        // entry; anything else shifts the positions above it.
        if position + 1 == self.raw.len() {
            self.index.insert(id.clone(), position);
        } else {
            self.reindex();
        }
        self.touch();
        Ok(id)
    }

    /// Remove an element from the document altogether. Only for elements created in the current
    /// gesture (a cancelled shape); everything else is marked deleted and kept.
    pub(crate) fn remove_entirely(&mut self, id: &str) {
        let Some(&idx) = self.index.get(id) else { return };
        self.scene_mut().elements.remove(idx);
        self.raw.remove(idx);
        self.reindex();
        self.selection.retain(|s| s != id);
        self.touch();
    }

    /// Put an element back into a recorded state (undo, redo, cancel), with a fresh version so
    /// caches and collaborators see the change. Inserts the element if it is gone.
    pub(crate) fn restore_state(&mut self, id: &str, mut state: ElementState) {
        let current_version = self.element(id).map_or(0.0, |e| e.version);
        state.typed.version = current_version.max(state.typed.version) + 1.0;
        state.typed.version_nonce = random_integer();
        state.typed.updated = now_ms();
        let v = &mut state.raw;
        v.insert("version".into(), number(state.typed.version));
        v.insert("versionNonce".into(), number(state.typed.version_nonce));
        v.insert("updated".into(), number(state.typed.updated));
        match self.index.get(id).copied() {
            Some(idx) => {
                self.raw[idx] = state.raw;
                self.scene_mut().elements[idx] = state.typed;
            }
            None => {
                self.raw.push(state.raw);
                self.scene_mut().elements.push(state.typed);
                self.index.insert(id.to_string(), self.raw.len() - 1);
            }
        }
        self.touch();
    }

    fn reindex(&mut self) {
        self.index = self.scene.elements.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect();
    }

    /// Element ids in z-order, back to front, including deleted ones.
    pub(crate) fn element_ids(&self) -> Vec<String> {
        self.scene.elements.iter().map(|e| e.id.clone()).collect()
    }

    /// Reorder the elements. `order[new]` is the old position. Does nothing and returns `false`
    /// unless `order` uses every position exactly once.
    pub(crate) fn permute(&mut self, order: &[usize]) -> bool {
        let mut seen = vec![false; self.raw.len()];
        if order.len() != seen.len() || !order.iter().all(|&i| i < seen.len() && !std::mem::replace(&mut seen[i], true))
        {
            return false;
        }
        let scene = Arc::make_mut(&mut self.scene);
        scene.invalidate();
        let old_elements = std::mem::take(&mut scene.elements);
        let old_raw = std::mem::take(&mut self.raw);
        let mut slots_el: Vec<Option<Element>> = old_elements.into_iter().map(Some).collect();
        let mut slots_raw: Vec<Option<Map<String, Value>>> = old_raw.into_iter().map(Some).collect();
        for &i in order {
            scene.elements.push(slots_el[i].take().expect("each element is moved once"));
            self.raw.push(slots_raw[i].take().expect("each element is moved once"));
        }
        self.reindex();
        true
    }

    /// Write `appState.viewBackgroundColor` without an undo entry of its own.
    pub(crate) fn write_background(&mut self, color: &str) {
        let scene = Arc::make_mut(&mut self.scene);
        scene.invalidate();
        scene.app_state.view_background_color = Some(color.to_string());
        let entry = self.root.entry("appState").or_insert_with(|| serde_json::json!({}));
        if !entry.is_object() {
            *entry = serde_json::json!({});
        }
        if let Some(obj) = entry.as_object_mut() {
            obj.insert("viewBackgroundColor".into(), serde_json::json!(color));
        }
        self.original = None;
        self.touch();
    }

    /// Put the elements `ids` names into that order, in the positions they occupy now. Elements
    /// it does not name stay where they are: those created after `ids` was recorded and since
    /// undone (deleted, but kept). Ids that no longer exist are skipped. Does nothing and returns
    /// `false` if `ids` repeats an element.
    pub(crate) fn permute_ids(&mut self, ids: &[String]) -> bool {
        let mut named = vec![false; self.raw.len()];
        let mut wanted = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(&i) = self.index.get(id.as_str()) else { continue };
            if std::mem::replace(&mut named[i], true) {
                return false;
            }
            wanted.push(i);
        }
        // The slots of the named elements, refilled with them in `ids` order.
        let mut wanted = wanted.into_iter();
        let order: Vec<usize> =
            (0..named.len()).map(|i| if named[i] { wanted.next().expect("one per named slot") } else { i }).collect();
        self.permute(&order)
    }

    /// Drop selected ids that no longer exist or are deleted, leave a group being edited that
    /// has no live members left, and select the groups of what remains.
    pub(crate) fn prune_selection(&mut self) {
        let live: Vec<String> = self.selection.iter().filter(|id| self.selectable(id)).cloned().collect();
        self.selection = live;
        if self.editing_group.as_deref().is_some_and(|g| self.elements_in_group(g).is_empty()) {
            self.editing_group = None;
        }
        self.select_groups_for_selected_elements();
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

/// A JSON number the way JavaScript would print it: integral values without a fraction.
pub(crate) fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// Replace every float in `v` that is integral with an integer, recursively.
fn normalize(v: Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => number(f),
            _ => Value::Number(n),
        },
        Value::Array(a) => Value::Array(a.into_iter().map(normalize).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, normalize(v))).collect()),
        other => other,
    }
}

/// Write the fields that differ between `before` and `after` into `raw`.
fn sync_raw(raw: &mut Map<String, Value>, before: &Element, after: &Element) {
    let (Ok(Value::Object(b)), Ok(Value::Object(a))) = (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return;
    };
    for (key, value) in a {
        if b.get(&key) != Some(&value) {
            raw.insert(key, normalize(value));
        }
    }
}

/// `sync_raw` for one number field: write `new` if it serialises differently from `old`.
fn set_changed(raw: &mut Map<String, Value>, key: &str, old: f64, new: f64) {
    let new = number(new);
    if number(old) != new {
        raw.insert(key.into(), new);
    }
}

/// `sync_raw` for an array that grew by `item`: push it if the raw array still mirrors the old
/// typed one (same length), otherwise write the whole array.
fn append_to(raw: &mut Map<String, Value>, key: &str, old_len: usize, item: Value, full: impl FnOnce() -> Value) {
    match raw.get_mut(key) {
        Some(Value::Array(a)) if a.len() == old_len => a.push(item),
        _ => {
            raw.insert(key.into(), full());
        }
    }
}

/// Write `bytes` to `path` atomically: a temporary file of its own in the same directory, then a
/// rename. Concurrent saves never share a temporary file; on any failure it is removed and the
/// destination is left as it was.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    use std::{
        io::{ErrorKind, Write},
        sync::atomic::{AtomicU64, Ordering},
    };
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut attempts = 0;
    let (tmp, mut file) = loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{name}.{}.{n}.tmp", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            // A leftover of a crashed run of a process with the same id: take the next name.
            Err(e) if e.kind() == ErrorKind::AlreadyExists && attempts < 100 => attempts += 1,
            Err(e) => return Err(e.into()),
        }
    };
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        // Keep the permissions of the file we replace.
        match std::fs::metadata(path) {
            Ok(meta) => file.set_permissions(meta.permissions())?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(Error::from)
}
