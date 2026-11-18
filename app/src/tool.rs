//! The tools in Excalidraw's toolbar: their order, shortcuts and the hint line under the toolbar.
//!
//! Ported from Excalidraw's `shapes.tsx` (order and keys), `HintViewer.tsx` and `locales/en.json`
//! (hint texts), MIT licensed.

use eframe::egui::Key;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Tool {
    Hand,
    #[default]
    Selection,
    Rectangle,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Freedraw,
    Text,
    Eraser,
}

/// Toolbar order, left to right.
pub const TOOLS: [Tool; 10] = [
    Tool::Hand,
    Tool::Selection,
    Tool::Rectangle,
    Tool::Diamond,
    Tool::Ellipse,
    Tool::Arrow,
    Tool::Line,
    Tool::Freedraw,
    Tool::Text,
    Tool::Eraser,
];

impl Tool {
    /// Excalidraw's tool name (`activeTool.type`).
    pub fn name(self) -> &'static str {
        match self {
            Tool::Hand => "hand",
            Tool::Selection => "selection",
            Tool::Rectangle => "rectangle",
            Tool::Diamond => "diamond",
            Tool::Ellipse => "ellipse",
            Tool::Arrow => "arrow",
            Tool::Line => "line",
            Tool::Freedraw => "freedraw",
            Tool::Text => "text",
            Tool::Eraser => "eraser",
        }
    }

    /// The small number in the corner of the button; the hand has none.
    pub fn number(self) -> Option<char> {
        Some(match self {
            Tool::Hand => return None,
            Tool::Selection => '1',
            Tool::Rectangle => '2',
            Tool::Diamond => '3',
            Tool::Ellipse => '4',
            Tool::Arrow => '5',
            Tool::Line => '6',
            Tool::Freedraw => '7',
            Tool::Text => '8',
            Tool::Eraser => '0',
        })
    }

    /// The letter shown in tooltips.
    pub fn letter(self) -> Option<char> {
        Some(match self {
            Tool::Hand => 'H',
            Tool::Selection => 'V',
            Tool::Rectangle => 'R',
            Tool::Diamond => 'D',
            Tool::Ellipse => 'O',
            Tool::Arrow => 'A',
            Tool::Line => 'L',
            Tool::Freedraw => 'P',
            Tool::Text => 'T',
            Tool::Eraser => 'E',
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Hand => "Hand (panning tool)",
            Tool::Selection => "Selection",
            Tool::Rectangle => "Rectangle",
            Tool::Diamond => "Diamond",
            Tool::Ellipse => "Ellipse",
            Tool::Arrow => "Arrow",
            Tool::Line => "Line",
            Tool::Freedraw => "Draw",
            Tool::Text => "Text",
            Tool::Eraser => "Eraser",
        }
    }

    /// `fillable` in Excalidraw's `SHAPES`: the icon is drawn filled while the tool is selected.
    pub fn fillable(self) -> bool {
        matches!(self, Tool::Selection | Tool::Rectangle | Tool::Diamond | Tool::Ellipse | Tool::Arrow | Tool::Line)
    }

    /// Whether the tool creates an element (as opposed to selecting, panning or erasing).
    pub fn creates(self) -> bool {
        matches!(
            self,
            Tool::Rectangle | Tool::Diamond | Tool::Ellipse | Tool::Arrow | Tool::Line | Tool::Freedraw | Tool::Text
        )
    }

    /// `findShapeByKey`: the tool a plain key press picks. `Q` (tool lock) isn't a tool.
    pub fn from_key(key: Key) -> Option<Tool> {
        Some(match key {
            Key::H => Tool::Hand,
            Key::V | Key::Num1 => Tool::Selection,
            Key::R | Key::Num2 => Tool::Rectangle,
            Key::D | Key::Num3 => Tool::Diamond,
            Key::O | Key::Num4 => Tool::Ellipse,
            Key::A | Key::Num5 => Tool::Arrow,
            Key::L | Key::Num6 => Tool::Line,
            Key::P | Key::X | Key::Num7 => Tool::Freedraw,
            Key::T | Key::Num8 => Tool::Text,
            Key::E | Key::Num0 => Tool::Eraser,
            _ => return None,
        })
    }
}

/// What the hint line needs to know. Mirrors the parts of `appState` that `getHints` reads.
#[derive(Clone, Copy, Default, Debug)]
pub struct HintContext {
    pub tool: Tool,
    /// A multi-point arrow or line is being drawn.
    pub multi_point: bool,
    pub resizing: bool,
    pub rotating: bool,
    pub editing_text: bool,
    /// How many elements are selected, and what a lone selection is.
    pub selected: usize,
    pub selected_is_text: bool,
    pub selected_is_linear: bool,
    pub selected_is_container: bool,
    /// A two-point line or arrow is the only thing being resized.
    pub resizing_two_point_line: bool,
    /// A selection box is being dragged with nothing selected.
    pub box_selecting: bool,
    pub dragging: bool,
    /// A new element is being created.
    pub creating: bool,
}

/// `getHints` from Excalidraw's `HintViewer`, English texts. Modifier names follow the platform.
pub fn hint(cx: &HintContext) -> Option<String> {
    let cmd = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    match cx.tool {
        Tool::Eraser => return Some("Hold Alt to revert the elements marked for deletion".into()),
        Tool::Arrow | Tool::Line => {
            if cx.multi_point {
                return Some("Click on last point or press Escape or Enter to finish".into());
            }
            return Some(if cx.tool == Tool::Arrow {
                "Click to start multiple points, drag for single line. Press A again to change arrow type.".into()
            } else {
                "Click to start multiple points, drag for single line".into()
            });
        }
        Tool::Freedraw => return Some("Click and drag, release when you're finished".into()),
        Tool::Text => {
            return Some("Tip: you can also add text by double-clicking anywhere with the selection tool".into());
        }
        _ => {}
    }
    if cx.resizing && cx.selected == 1 {
        return Some(if cx.resizing_two_point_line {
            "You can constrain angle by holding SHIFT".into()
        } else {
            "You can constrain proportions by holding SHIFT while resizing,\nhold ALT to resize from the center".into()
        });
    }
    if cx.rotating {
        return Some("You can constrain angles by holding SHIFT while rotating".into());
    }
    if cx.selected == 1 && cx.selected_is_text {
        return Some("Double-click or press ENTER to edit text".into());
    }
    if cx.editing_text {
        return Some(format!("Press Escape or {cmd}+ENTER to finish editing"));
    }
    if cx.tool == Tool::Selection {
        if cx.box_selecting && cx.selected == 0 {
            return Some(format!("Hold {cmd} to deep select, and to prevent dragging"));
        }
        if cx.selected == 0 {
            return Some("To move canvas, hold mouse wheel or spacebar while dragging, or use the hand tool".into());
        }
        if cx.selected == 1 {
            if cx.selected_is_linear {
                return Some(format!("Hold {cmd} and Double-click or press {cmd} + Enter to edit points"));
            }
            if !cx.creating && !cx.dragging && cx.selected_is_container {
                return Some("Press enter to add text".into());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_and_letter_keys_pick_the_same_tools_as_excalidraw() {
        let keys = [
            (Key::V, Tool::Selection),
            (Key::Num1, Tool::Selection),
            (Key::R, Tool::Rectangle),
            (Key::Num2, Tool::Rectangle),
            (Key::D, Tool::Diamond),
            (Key::Num3, Tool::Diamond),
            (Key::O, Tool::Ellipse),
            (Key::Num4, Tool::Ellipse),
            (Key::A, Tool::Arrow),
            (Key::Num5, Tool::Arrow),
            (Key::L, Tool::Line),
            (Key::Num6, Tool::Line),
            (Key::P, Tool::Freedraw),
            (Key::X, Tool::Freedraw),
            (Key::Num7, Tool::Freedraw),
            (Key::T, Tool::Text),
            (Key::Num8, Tool::Text),
            (Key::E, Tool::Eraser),
            (Key::Num0, Tool::Eraser),
            (Key::H, Tool::Hand),
        ];
        for (key, tool) in keys {
            assert_eq!(Tool::from_key(key), Some(tool), "{key:?}");
        }
        assert_eq!(Tool::from_key(Key::Q), None);
        assert_eq!(Tool::from_key(Key::Num9), None, "the image tool isn't built");
    }

    #[test]
    fn every_toolbar_tool_has_a_unique_number_except_the_hand() {
        let mut seen = std::collections::HashSet::new();
        for tool in TOOLS {
            match tool.number() {
                Some(n) => assert!(seen.insert(n), "{n} repeated"),
                None => assert_eq!(tool, Tool::Hand),
            }
        }
    }

    #[test]
    fn hints_follow_the_tool_and_selection() {
        let base = HintContext::default();
        assert_eq!(
            hint(&base).as_deref(),
            Some("To move canvas, hold mouse wheel or spacebar while dragging, or use the hand tool")
        );
        let selected_box = HintContext { selected: 1, selected_is_container: true, ..base };
        assert_eq!(hint(&selected_box).as_deref(), Some("Press enter to add text"));
        let text = HintContext { selected: 1, selected_is_text: true, selected_is_container: true, ..base };
        assert_eq!(hint(&text).as_deref(), Some("Double-click or press ENTER to edit text"));
        let arrow = HintContext { tool: Tool::Arrow, ..base };
        assert!(hint(&arrow).unwrap().starts_with("Click to start multiple points"));
        let multi = HintContext { tool: Tool::Line, multi_point: true, ..base };
        assert!(hint(&multi).unwrap().starts_with("Click on last point"));
        let resizing = HintContext { selected: 1, resizing: true, ..base };
        assert!(hint(&resizing).unwrap().contains("hold ALT to resize from the center"));
        assert_eq!(hint(&HintContext { tool: Tool::Hand, ..base }), None);
        assert_eq!(hint(&HintContext { selected: 2, ..base }), None);
    }
}
