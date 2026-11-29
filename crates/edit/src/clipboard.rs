//! Copy, cut and paste through the system clipboard, in Excalidraw's own clipboard format, so
//! elements travel between this app, excalidraw.com and Obsidian.
//!
//! Ported from `clipboard.ts` (`serializeAsClipboardJSON`, `parseClipboard`,
//! `clipboardContainsElements`), `duplicate.ts` (`duplicateElements`), `actionClipboard.tsx`
//! (`actionCopy`, `actionCut`) and `App.tsx` (`addElementsFromPasteOrLibrary`,
//! `addTextFromPaste`) and `frame.ts` (see [`crate::frame`]: pasted elements and lines join the
//! frame under the cursor). A plain paste (Cmd+Shift+V) keeps text as one element and keeps the
//! seeds of pasted elements (`retainSeed`). A pasted image goes through [`crate::image`] (the app
//! reads it from the clipboard). Not ported: spreadsheet, embeddable-link, Mermaid and HTML pastes.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    Document, Element, Point,
    document::number,
    elements::{NewText, new_text},
    frame::is_frame,
    image::file_id,
    random::{now_ms, random_id, random_integer},
    restore,
    text_edit::{measure_text, normalize_text, wrap_text},
};

/// `EXPORT_DATA_TYPES`: what a clipboard payload or a file calls itself.
const CLIPBOARD_TYPE: &str = "excalidraw/clipboard";
/// `excalidrawClipboardWithAPI`: elements may be skeletons.
const API_CLIPBOARD_TYPE: &str = "excalidraw-api/clipboard";
const ELEMENT_TYPES: [&str; 3] = ["excalidraw", CLIPBOARD_TYPE, API_CLIPBOARD_TYPE];
/// `LINE_GAP` of `addTextFromPaste`: the space between pasted lines.
const LINE_GAP: f64 = 10.0;

impl Document {
    /// The selection as Excalidraw clipboard JSON (Cmd+C), with bound text, the children of
    /// selected frames and the image files they use. `None` if nothing is selected.
    pub fn copy_selection(&self) -> Option<String> {
        // `getSelectedElements({ includeBoundTextElement, includeElementsInFrames })`.
        let mut want: Vec<String> = Vec::new();
        let mut add = |id: &str, doc: &Document| {
            if doc.element(id).is_some_and(|e| !e.is_deleted) && !want.iter().any(|w| w == id) {
                want.push(id.to_string());
                true
            } else {
                false
            }
        };
        for id in &self.selection {
            if !add(id, self) {
                continue;
            }
            if let Some(text) = self.bound_text(id) {
                add(&text.id, self);
            }
            if self.element(id).is_some_and(is_frame) {
                for child in self.elements().iter().filter(|e| e.frame_id.as_deref() == Some(id.as_str())) {
                    add(&child.id, self);
                    if let Some(text) = self.bound_text(&child.id) {
                        add(&text.id, self);
                    }
                }
            }
        }
        if want.is_empty() {
            return None;
        }
        let mut elements: Vec<Value> = Vec::new();
        let mut files = Map::new();
        // In z-order, as `getSelectedElements` returns them.
        for el in self.elements().iter().filter(|e| want.contains(&e.id)) {
            let mut raw = self.raw_element(&el.id)?.clone();
            // An element whose frame stays behind leaves it.
            if el.frame_id.as_ref().is_some_and(|f| !want.contains(f)) {
                raw.insert("frameId".into(), Value::Null);
            }
            if let Some(file) = el.file_id.as_deref().and_then(|id| Some((id, self.raw_file(id)?))) {
                files.insert(file.0.to_string(), file.1.clone());
            }
            elements.push(Value::Object(raw));
        }
        Some(json!({ "type": CLIPBOARD_TYPE, "elements": elements, "files": files }).to_string())
    }

    /// Copy the selection, then delete it (Cmd+X): one undo entry. `None` if nothing is selected.
    pub fn cut_selection(&mut self) -> Option<String> {
        let copied = self.copy_selection()?;
        self.delete_selection();
        Some(copied)
    }

    /// Paste clipboard text (Cmd+V) centred on `at`, and select what was pasted: Excalidraw
    /// elements if the text is clipboard JSON or a whole `.excalidraw` file, otherwise the text
    /// itself, one text element per line in the creation style (one element for all of it if
    /// `plain`, Cmd+Shift+V). `visible_width` is the width of the visible scene, which caps how
    /// wide pasted text may be before it wraps. One undo entry. Returns whether anything was
    /// pasted.
    ///
    /// In Excalidraw `parseClipboard(event, isPlainPaste)` also fills `text` with the elements'
    /// JSON for a plain paste, but `pasteFromClipboard` checks `data.elements` first and never
    /// reaches the text, so a plain paste of elements pastes elements (`retainSeed`: with their
    /// own seeds, so they keep their hand-drawn look).
    pub fn paste(&mut self, clipboard: &str, at: Point, visible_width: f64, plain: bool) -> bool {
        let pasted = match parse_elements(clipboard) {
            Some((elements, files)) => self.paste_elements(elements, &files, at, plain),
            None => self.paste_text(clipboard, at, visible_width, plain),
        };
        if pasted {
            self.commit();
        }
        pasted
    }

    /// `addElementsFromPasteOrLibrary`: fresh ids and seeds, references remapped to the copies or
    /// dropped, the group centred on `at`, on top of everything else, then adopted into the frame
    /// under `at`. A fresh seed each unless `retain_seed`.
    fn paste_elements(
        &mut self,
        elements: Vec<(Map<String, Value>, Element)>,
        files: &Map<String, Value>,
        at: Point,
        retain_seed: bool,
    ) -> bool {
        // The common bounds need the document's geometry code: measure the elements in a scratch
        // document, where they keep their own ids.
        let Some(bounds) = scratch_bounds(&elements) else { return false };
        // The top-left corner goes half the size up and left of `at`, on the grid in grid mode
        // (`getGridPoint(x - elementsCenterX, ...)`, where `elementsCenterX` is half the width).
        let corner = crate::grid::grid_point(
            Point::new(at.x - bounds.width / 2.0, at.y - bounds.height / 2.0),
            self.effective_grid_size(),
        );
        let (dx, dy) = (corner.x - bounds.x, corner.y - bounds.y);

        let new_ids: HashMap<String, String> = elements.iter().map(|(_, e)| (e.id.clone(), self.new_id())).collect();
        let (files, new_file_ids) = self.reconcile_files(files);
        let renamed = |id: Option<&str>| id.and_then(|id| new_ids.get(id)).cloned();
        let mut groups: HashMap<String, String> = HashMap::new();
        let mut selection: Vec<String> = Vec::new();
        let mut inserted: Vec<String> = Vec::new();
        // `getTopLayerFrameAtSceneCoords`, before the pasted elements (frames too) are in the scene.
        let frame = self.top_layer_frame_at(at);
        for (mut raw, el) in elements {
            let id = new_ids[&el.id].clone();
            raw.insert("id".into(), json!(id));
            raw.insert("x".into(), number(el.x + dx));
            raw.insert("y".into(), number(el.y + dy));
            if !retain_seed {
                raw.insert("seed".into(), number(random_integer()));
            }
            raw.insert("version".into(), number(el.version + 1.0));
            raw.insert("versionNonce".into(), number(random_integer()));
            raw.insert("updated".into(), number(now_ms()));
            raw.insert("index".into(), Value::Null);
            if !el.group_ids.is_empty() {
                let ids: Vec<String> =
                    el.group_ids.iter().map(|g| groups.entry(g.clone()).or_insert_with(random_id).clone()).collect();
                raw.insert("groupIds".into(), json!(ids));
            }
            if el.container_id.is_some() {
                raw.insert("containerId".into(), json!(renamed(el.container_id.as_deref())));
            }
            // Like `duplicateElements`: each entry is kept as it is but for its id.
            if let Some(Value::Array(bound)) = raw.get_mut("boundElements") {
                bound.retain_mut(|b| {
                    let target = renamed(b.get("id").and_then(Value::as_str));
                    match (target, b.as_object_mut()) {
                        (Some(target), Some(b)) => b.insert("id".into(), json!(target)).is_some(),
                        _ => false,
                    }
                });
            }
            for (key, binding) in [("startBinding", &el.start_binding), ("endBinding", &el.end_binding)] {
                let Some(binding) = binding else { continue };
                match (renamed(Some(&binding.element_id)), raw.get_mut(key)) {
                    (Some(target), Some(Value::Object(b))) => {
                        b.insert("elementId".into(), json!(target));
                    }
                    _ => {
                        raw.insert(key.into(), Value::Null);
                    }
                }
            }
            if el.frame_id.is_some() {
                raw.insert("frameId".into(), json!(renamed(el.frame_id.as_deref())));
            }
            if let Some(file) = el.file_id.as_deref().and_then(|f| new_file_ids.get(f)) {
                raw.insert("fileId".into(), json!(file));
            }
            // Bound text stands behind its container and frame children behind their frame
            // (`excludeElementsInFramesFromSelection`).
            let stands_alone =
                renamed(el.container_id.as_deref()).is_none() && renamed(el.frame_id.as_deref()).is_none();
            if self.insert(raw).is_ok() {
                if stands_alone {
                    selection.push(id.clone());
                }
                inserted.push(id);
            }
        }
        if let Some(frame) = frame {
            let eligible = self.eligible_as_frame_children(&inserted, &frame);
            self.add_elements_to_frame(&eligible, &frame);
        }
        self.add_files(&files);
        // Pasted groups are selected whole, outside any group being edited.
        self.editing_group = None;
        self.selection = selection;
        self.select_groups_for_selected_elements();
        true
    }

    /// The pasted files as they are to be added, and new ids for those whose id the document
    /// already uses for other data. Excalidraw skips a file whose id is taken (`addMissingFiles`),
    /// which is right only when ids are content hashes, as excalidraw.com makes them; Obsidian and
    /// other writers number them (`png1`), so two drawings can mean different images by one id.
    /// A renamed file takes the SHA-1 of its bytes (`generateIdFromFile`), so pasting it again
    /// reuses the copy, or a fresh id if that is taken by other data too.
    fn reconcile_files(&self, files: &Map<String, Value>) -> (Map<String, Value>, HashMap<String, String>) {
        let mut out = Map::new();
        let mut renamed = HashMap::new();
        let data_url = |file: &Value| file.get("dataURL").cloned();
        for (id, file) in files {
            if self.raw_file(id).is_none_or(|existing| data_url(existing) == data_url(file)) {
                out.insert(id.clone(), file.clone());
                continue;
            }
            let hash = file_id(&data_url_bytes(file));
            let free =
                |id: &str| self.raw_file(id).is_none_or(|f| data_url(f) == data_url(file)) && !out.contains_key(id);
            let new_id = if free(&hash) {
                hash
            } else {
                std::iter::repeat_with(random_id).find(|id| free(id)).unwrap_or_default()
            };
            let mut file = file.clone();
            if let Some(f) = file.as_object_mut() {
                f.insert("id".into(), json!(new_id));
            }
            out.insert(new_id.clone(), file);
            renamed.insert(id.clone(), new_id);
        }
        (out, renamed)
    }

    /// `addTextFromPaste`: each non-empty line becomes a text element centred on `at`, one below
    /// the other, wrapped if it is wider than half the visible scene (between 200 and 800). All
    /// of the text is one element if `plain`. Each joins the frame at its own position.
    fn paste_text(&mut self, text: &str, at: Point, visible_width: f64, plain: bool) -> bool {
        let (family, size) = (self.creation.font_family, self.creation.font_size);
        let line_height = excalidraw_render::text::metrics(family).line_height;
        let max_width = (visible_width * 0.5).clamp(200.0, 800.0);
        let text = normalize_text(text);
        let lines: Vec<&str> = if plain { vec![text.as_str()] } else { text.split('\n').collect() };
        let mut y = at.y;
        let mut created: Vec<String> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let original = line.trim();
            if original.is_empty() {
                // A blank line after a line of text leaves a line's worth of room.
                if i > 0 && !lines[i - 1].trim().is_empty() {
                    y += size * line_height + LINE_GAP;
                }
                continue;
            }
            let (mut width, mut height) = measure_text(original, family, size, line_height);
            let wrapped = width > max_width;
            let shown = if wrapped { wrap_text(original, family, size, max_width) } else { original.to_string() };
            if wrapped {
                (width, height) = measure_text(&shown, family, size, line_height);
            }
            let frame = self.top_layer_frame_at(Point::new(at.x, y));
            let id = self.new_id();
            let mut raw = new_text(NewText {
                id: id.clone(),
                x: at.x - width / 2.0,
                y: y - height / 2.0,
                width,
                height,
                text: shown,
                font_size: size,
                font_family: family,
                text_align: "left",
                vertical_align: "top",
                container_id: None,
                line_height,
                angle: 0.0,
                group_ids: Vec::new(),
            });
            raw.insert("originalText".into(), json!(original));
            raw.insert("autoResize".into(), json!(!wrapped));
            raw.insert("frameId".into(), json!(frame));
            crate::style::stamp_new_element(&mut raw, &self.creation.clone(), "text");
            if self.insert(raw).is_ok() {
                created.push(id);
                y += height + LINE_GAP;
            }
        }
        if created.is_empty() {
            return false;
        }
        self.editing_group = None;
        self.selection = created;
        true
    }
}

/// `parseClipboard` + `clipboardContainsElements`: the elements and files of clipboard JSON, or
/// `None` if the text is something else. Skeletons of an `excalidraw-api/clipboard` payload are
/// converted (`convertToExcalidrawElements`) and every element restored (`restoreElements`, as
/// `addElementsFromPasteOrLibrary` does); see [`crate::restore`]. Elements that are deleted or
/// still not valid are left out.
#[allow(clippy::type_complexity)]
fn parse_elements(text: &str) -> Option<(Vec<(Map<String, Value>, Element)>, Map<String, Value>)> {
    let Value::Object(mut root) = serde_json::from_str::<Value>(text).ok()? else { return None };
    let kind = root.get("type").and_then(Value::as_str).filter(|t| ELEMENT_TYPES.contains(t))?;
    let programmatic = kind == API_CLIPBOARD_TYPE;
    let Some(Value::Array(list)) = root.remove("elements") else { return None };
    let list = if programmatic { restore::convert_skeletons(list) } else { list };
    let elements = restore::restore_elements(list)
        .into_iter()
        .filter_map(|raw| {
            let v = Value::Object(raw);
            let el = Element::deserialize(&v).ok()?;
            let Value::Object(raw) = v else { return None };
            (!el.is_deleted).then_some((raw, el))
        })
        .collect();
    let files = match root.remove("files") {
        Some(Value::Object(files)) => files,
        _ => Map::new(),
    };
    Some((elements, files))
}

/// The bytes a file's data URL holds, or the URL itself if it is not base64 data.
fn data_url_bytes(file: &Value) -> Vec<u8> {
    use base64::Engine;
    let url = file.get("dataURL").and_then(Value::as_str).unwrap_or_default();
    url.split_once(";base64,")
        .and_then(|(_, data)| base64::engine::general_purpose::STANDARD.decode(data).ok())
        .unwrap_or_else(|| url.as_bytes().to_vec())
}

/// `getCommonBounds` of elements that are not in a document yet.
fn scratch_bounds(elements: &[(Map<String, Value>, Element)]) -> Option<crate::Rect> {
    raw_bounds(elements.iter().map(|(raw, _)| raw))
}

/// `getCommonBounds` of raw elements that are not in a document yet.
pub(crate) fn raw_bounds<'a>(elements: impl Iterator<Item = &'a Map<String, Value>>) -> Option<crate::Rect> {
    let raw: Vec<Value> = elements.map(|raw| Value::Object(raw.clone())).collect();
    let text = json!({ "type": "excalidraw", "version": 2, "elements": raw, "appState": {}, "files": {} }).to_string();
    let scratch = Document::load_str(&text).ok()?;
    let ids: Vec<String> = scratch.elements().iter().map(|e| e.id.clone()).collect();
    scratch.common_bounds(&ids)
}
