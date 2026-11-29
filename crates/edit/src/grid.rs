//! Grid mode: `appState.gridSize`, `gridStep` and `gridModeEnabled`, and snapping to the grid.
//!
//! The three keys are part of the file (`APP_STATE_STORAGE_CONF`: `export: true`), read the way
//! `restoreAppState` reads them (`getNormalizedGridSize` / `getNormalizedGridStep`, a missing
//! `gridModeEnabled` is off). Toggling (`actionToggleGridMode`, Cmd/Ctrl+') writes them back;
//! it is `CaptureUpdateAction.EVENTUALLY` and the grid is not part of what undo restores, so it
//! is not an undo step, but it is a change of the file.
//!
//! While the grid is on, gestures snap with `getGridPoint` (`snapping.ts`) wherever `App.tsx`
//! calls it, unless Cmd/Ctrl is held: see [`Document::snap_grid`].

use serde_json::{Map, Value, json};

use crate::{Document, Modifiers, Point};

pub use excalidraw_render::grid::{DEFAULT_GRID_SIZE, DEFAULT_GRID_STEP};

/// The grid settings of a drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSettings {
    /// Scene units between lines (`gridSize`, 1 to 100).
    pub size: f64,
    /// Every `step`-th line is bold (`gridStep`, 1 to 100).
    pub step: u32,
    /// `gridModeEnabled`.
    pub enabled: bool,
}

/// `clamp(Math.round(value), 1, 100)` for a finite number, else `default`.
fn normalized(value: Option<&Value>, default: f64) -> f64 {
    let v = value.and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(default);
    // `Math.round` rounds halves up.
    (v + 0.5).floor().clamp(1.0, 100.0)
}

fn read(app_state: Option<&Map<String, Value>>) -> GridSettings {
    let get = |key: &str| app_state.and_then(|s| s.get(key));
    GridSettings {
        size: normalized(get("gridSize"), DEFAULT_GRID_SIZE),
        step: normalized(get("gridStep"), f64::from(DEFAULT_GRID_STEP)) as u32,
        enabled: get("gridModeEnabled").and_then(Value::as_bool).unwrap_or(false),
    }
}

/// `getGridPoint`: `p` rounded to the nearest grid intersection, or `p` itself without a grid.
pub fn grid_point(p: Point, grid: Option<f64>) -> Point {
    match grid {
        Some(size) if size > 0.0 => Point::new(js_round(p.x / size) * size, js_round(p.y / size) * size),
        _ => p,
    }
}

/// `Math.round`: halves round towards positive infinity.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

impl Document {
    /// The drawing's grid settings.
    pub fn grid(&self) -> GridSettings {
        read(self.root.get("appState").and_then(Value::as_object))
    }

    /// `getEffectiveGridSize`: the grid size while grid mode is on.
    pub fn effective_grid_size(&self) -> Option<f64> {
        let grid = self.grid();
        grid.enabled.then_some(grid.size)
    }

    /// The grid a gesture snaps to: none while Cmd/Ctrl is held (`event[KEYS.CTRL_OR_CMD] ? null
    /// : this.getEffectiveGridSize()`).
    pub fn snap_grid(&self, mods: Modifiers) -> Option<f64> {
        if mods.ctrl { None } else { self.effective_grid_size() }
    }

    /// `actionToggleGridMode`: turn grid mode on or off and write it to `appState`, with the
    /// size and step as Excalidraw saves them (normalized, defaults where missing). Other keys
    /// keep their values and order. Not an undo step. Returns whether grid mode is now on.
    pub fn toggle_grid_mode(&mut self) -> bool {
        let grid = self.grid();
        let enabled = !grid.enabled;
        let entry = self.root.entry("appState").or_insert_with(|| json!({}));
        if !entry.is_object() {
            *entry = json!({});
        }
        let state = entry.as_object_mut().expect("made an object above");
        let number = |v: f64| json!(v as i64);
        if state.get("gridSize").and_then(Value::as_f64) != Some(grid.size) {
            state.insert("gridSize".into(), number(grid.size));
        }
        if state.get("gridStep").and_then(Value::as_f64) != Some(f64::from(grid.step)) {
            state.insert("gridStep".into(), number(f64::from(grid.step)));
        }
        state.insert("gridModeEnabled".into(), json!(enabled));
        self.touch();
        enabled
    }
}
