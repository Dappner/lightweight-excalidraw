use excalidraw_edit::{CreateGesture, MoveGesture, Point, ShapeTool};
use rune::{Drag, Key, KeyEvent, Phase, Tx};

use super::State;

#[derive(Default)]
pub struct Input {
    tool: Option<ShapeTool>,
    gesture: Option<Gesture>,
}

enum Gesture {
    Pan([f32; 2]),
    Move(MoveGesture),
    Draw(CreateGesture),
}

pub fn drag(s: &mut State, d: &mut Drag, _: &mut Tx) {
    let zoom = f64::from(s.zoom);
    let p = Point::new(f64::from(d.x - s.pan[0]) / zoom, f64::from(d.y - s.pan[1]) / zoom);
    if matches!(d.phase, Phase::Down) {
        s.input.gesture = if let Some(tool) = s.input.tool.take() {
            Some(Gesture::Draw(s.doc.begin_create(tool, p, zoom, Default::default())))
        } else if let Some(id) = s.doc.element_at(p, zoom, true) {
            s.doc.set_selection(&[id]);
            s.doc.begin_move(p, zoom).map(Gesture::Move)
        } else {
            s.doc.clear_selection();
            Some(Gesture::Pan(s.pan))
        };
        return;
    }
    let Some(gesture) = s.input.gesture.take() else { return };
    if d.cancelled() {
        match gesture {
            Gesture::Pan(origin) => s.pan = origin,
            _ => s.doc.cancel_gesture(),
        }
    } else {
        match &gesture {
            Gesture::Pan(origin) => s.pan = [origin[0] + d.dx, origin[1] + d.dy],
            Gesture::Move(g) => s.doc.move_selection(g, p, Default::default()),
            Gesture::Draw(g) => {
                s.doc.update_create(g, p, None, zoom, Default::default());
            }
        }
        if matches!(d.phase, Phase::Up) {
            match gesture {
                Gesture::Pan(_) => {}
                Gesture::Move(g) => {
                    s.doc.finish_move_at(g, p);
                }
                Gesture::Draw(g) => {
                    s.doc.finish_create(g, zoom, Default::default());
                }
            }
        } else {
            s.input.gesture = Some(gesture);
        }
    }
    s.scene = s.doc.snapshot();
}

pub fn key(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if s.input.gesture.is_some() {
        return false;
    }
    match &e.key {
        Key::Command('s') => {
            if let Err(err) = s.doc.save(&s.path) {
                eprintln!("Save failed: {err}");
            }
        }
        Key::Command('z') => {
            if e.mods.shift {
                s.doc.redo();
            } else {
                s.doc.undo();
            }
            s.scene = s.doc.snapshot();
        }
        Key::Escape => s.input.tool = None,
        Key::Text(t) => match t.to_ascii_lowercase().as_str() {
            "r" => s.input.tool = Some(ShapeTool::Rectangle),
            "d" => s.input.tool = Some(ShapeTool::Diamond),
            "o" => s.input.tool = Some(ShapeTool::Ellipse),
            "a" => s.input.tool = Some(ShapeTool::Arrow),
            "l" => s.input.tool = Some(ShapeTool::Line),
            "p" => s.input.tool = Some(ShapeTool::Freedraw),
            "v" => s.input.tool = None,
            "0" => s.fit(),
            "+" | "=" | "-" => {
                let (w, h) = s.viewport.get();
                let next = (s.zoom * if t == "-" { 0.8 } else { 1.25 }).clamp(0.05, 32.);
                for (p, c) in s.pan.iter_mut().zip([w / 2., h / 2.]) {
                    *p = c + (*p - c) * next / s.zoom;
                }
                s.zoom = next;
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}
