//! The editing core of lightweight-excalidraw: a portable, GUI-free editable Excalidraw document.
//!
//! The app (`app/`) owns the window, the pointer state machine, the toolbar and the overlay
//! drawing. Everything about the *document* lives here: lossless load and save, hit testing,
//! transforms, bindings, text layout, undo.
//!
//! # Overview
//!
//! ```text
//! file --Document::load--> Document ---- gestures / edits ----> Document
//!                              |   (selection, history, raw JSON kept per element)
//!                              +--snapshot()--> Arc<Scene> --excalidraw_render::render--> pixels
//!                              +--save()-------> same file, atomically, returns the bytes written
//! ```
//!
//! [`Document`] is the one type the app talks to. Its methods are spread over modules by topic,
//! but all are inherent methods of `Document`:
//!
//! | Topic | Module | Methods |
//! | --- | --- | --- |
//! | Load, save, accessors, selection | [`document`] | `load`, `load_str`, `save`, `to_bytes`, `snapshot`, `elements`, `selection`, ... |
//! | Groups | [`groups`] | `selected_group_ids`, `editing_group`, `add_to_selection`, `toggle_selected`, `enter_group_at`, `edit_group_for_element`, `group_selection`, `ungroup_selection` |
//! | Frames | `frame` | `frame_to_highlight`, `elements_in_resizing_frame`, `highlight_boxes`, `frame_names`, `frame_name_rect`, `frame_name_at`, `rename_frame` |
//! | Hit testing | [`hit`] | `element_at`, `context_menu_target`, `elements_in_box`, `hover_target`, `handle_at`, `linear_point_at`, `elements_hit_by_segment` |
//! | Handles and outlines for drawing | [`handles`] | `selection_overlay`, `element_outline` |
//! | Drag gestures on existing elements | [`gesture`] | `begin_move` / `move_selection` / `finish_move`, `begin_resize` / `resize` / `finish_resize`, `begin_rotate` / `rotate` / `finish_rotate`, `begin_point_drag` / `drag_point` / `finish_point_drag` |
//! | Creating shapes | [`create`] | `begin_create` / `update_create` / `finish_create` |
//! | Text | [`text_edit`] | `begin_text_edit`, `update_text_edit`, `finish_text_edit`, `measure_text`, `text_editor_layout` |
//! | One-shot edits | [`ops`] | `delete_selection`, `delete`, `duplicate_selection`, `duplicate`, `nudge`, `set_erase_preview`, `toggle_lock_selection`, `unlock_all` |
//! | Links | [`link`] | `link_icon`, `link_icons`, `link_at`, `link_subject`, `set_link`, `link_target` |
//! | Clipboard | [`clipboard`] | `copy_selection`, `cut_selection`, `paste` |
//! | Images | [`image`] | `insert_image` |
//! | Grid mode | [`grid`] | `grid`, `toggle_grid_mode`, `effective_grid_size`, `snap_grid` |
//! | Style | [`style`] | `style_of`, `apply_style`, `change_z_order`, `set_creation_style`, `set_view_background` |
//! | Undo | [`history`] | `commit`, `cancel_gesture`, `undo`, `redo` |
//!
//! # Gestures and undo
//!
//! A gesture is `begin_*` (captures the original state in a small `Clone` value you keep), any
//! number of update calls (one per pointer move; they mutate the document and are *not* undo
//! entries), and a `finish_*` call (pointer up). The `finish_*` calls and the one-shot edits in
//! [`ops`] call [`Document::commit`], which pushes **one** undo entry for everything changed since
//! the last commit and clears the redo stack. [`Document::cancel_gesture`] rolls back to the last
//! commit (Escape during a drag).
//!
//! # Rendering while editing
//!
//! Call [`Document::snapshot`] after every change (compare [`Document::revision`]) and hand the
//! `Arc<Scene>` to the renderer. The renderer caches the geometry of each element by id and
//! `version`, so a drag only rebuilds the elements it touched, and
//! `excalidraw_render::Renderer` redraws only the pixels of the elements that changed. Deleted elements stay in the
//! document (and in the file) with `isDeleted: true`; the renderer skips them.
//!
//! # Fidelity
//!
//! The interaction code is ported from `@excalidraw/excalidraw` 0.18.1 (see the module docs for
//! the source file of each part).

mod bind;
mod bounds;
pub mod clipboard;
pub mod create;
mod curves;
pub mod document;
mod elements;
mod findex;
mod frame;
pub mod gesture;
pub mod grid;
pub mod groups;
pub mod handles;
pub mod history;
pub mod hit;
pub mod image;
mod linear;
pub mod link;
mod markdown;
mod math;
pub mod ops;
mod random;
mod restore;
pub mod style;
#[cfg(test)]
mod tests;
pub mod text_edit;
mod transform;
pub mod types;

pub use create::{CreateGesture, ShapeTool};
pub use document::{Document, Format};
pub use excalidraw_render::{
    Bounds, Element, Error, Scene,
    model::{Binding, BoundElement},
};
pub use frame::{FRAME_NAME_FONT_SIZE, FRAME_NAME_LINE_HEIGHT, FrameName, frame_title};
pub use gesture::{MoveGesture, PointDragGesture, ResizeGesture, RotateGesture};
pub use grid::{GridSettings, grid_point};
pub use handles::{Handle, HandleKind, LinearHandle, SelectionOverlay, TransformHandles};
pub use hit::HoverTarget;
pub use image::{ImageError, ImagePlacement, ImageSource};
pub use link::{LinkIcon, LinkTarget};
pub use ops::LockLabel;
pub use style::{ArrowType, ItemStyle, PanelModel, Prop, StyleChange, StyleSubject, ZOrder};
pub use text_edit::{TextEdit, TextEditorLayout, TextTarget};
pub use types::{Modifiers, OrientedRect, Point, Rect};
