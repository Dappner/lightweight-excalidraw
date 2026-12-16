//! Experimental Rune front end. The production editor and CLI have separate dependencies.
mod benchmark;
mod input;
mod paint;

use std::{path::PathBuf, sync::Arc};

use excalidraw_edit::Document;
use excalidraw_render::{Scene, tiny_skia::Transform};
use rune::{AppSpec, Cx, El, el};

const SIZE: (f32, f32) = (1440., 900.);

struct State {
    doc: Document,
    scene: Arc<Scene>,
    zoom: f32,
    pan: [f32; 2],
    input: input::Input,
    path: PathBuf,
    viewport: std::cell::Cell<(f32, f32)>,
}

impl State {
    fn open(path: PathBuf) -> Result<Self, String> {
        let doc = Document::load(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        let scene = doc.snapshot();
        if doc.elements().iter().any(|e| !e.is_deleted && matches!(e.kind.as_str(), "image" | "frame")) {
            return Err("This Rune experiment supports vector drawings without images or frames".into());
        }
        let mut state =
            Self { scene, doc, path, input: Default::default(), zoom: 1., pan: [0.; 2], viewport: SIZE.into() };
        state.fit();
        Ok(state)
    }

    fn fit(&mut self) {
        let (w, h) = self.viewport.get();
        self.zoom = 1.;
        self.pan = [w / 2., h / 2.];
        if let Some(b) = self.scene.bounds() {
            self.zoom = ((w - 80.) / b.width().max(1.)).min((h - 80.) / b.height().max(1.)).clamp(0.05, 1.);
            self.pan[0] -= (b.min_x + b.max_x) * 0.5 * self.zoom;
            self.pan[1] -= (b.min_y + b.max_y) * 0.5 * self.zoom;
        }
    }

    fn transform(&self) -> Transform {
        Transform::from_scale(self.zoom, self.zoom).post_translate(self.pan[0], self.pan[1])
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    s.viewport.set((w, h));
    let (background, shape) = paint::paint(&s.scene, s.transform(), w.ceil() as u32, h.ceil() as u32);
    el().key("canvas").w_full().h_full().fill(background).shape(shape).on_drag(input::drag)
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next().ok_or("Usage: lwx-rune [--cpu] drawing.excalidraw | --bench | --bench-cpu")?;
    if arg == "--bench" || arg == "--bench-cpu" {
        return benchmark::run(arg == "--bench-cpu");
    }
    let (path, mode) = if arg == "--cpu" {
        (args.next().ok_or("--cpu requires a drawing")?, rune::CpuFirst::Only)
    } else {
        (arg, rune::CpuFirst::Off)
    };
    app(State::open(path.into())?).cpu_first(mode).run();
    Ok(())
}

fn app(state: State) -> rune::App<State> {
    let spec =
        AppSpec { on_key: Some(input::key), ..AppSpec::without_init("Lightweight Excalidraw · Rune", SIZE, view) };
    spec.with_state(state).args(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent};

    #[test]
    fn draw_and_undo_through_rune() {
        let path = PathBuf::from("../../tests/fixtures/synthetic/shapes.excalidraw");
        let state = State::open(path).unwrap();
        let count = state.doc.elements().len();
        let mut rt = app(state).headless_runtime(SIZE, Env::new(false, 1.));
        rt.frame(0.);
        rt.key(KeyEvent { key: Key::Text("r".into()), mods: Default::default() });
        rt.frame(0.);
        rt.pointer_down(400., 400.);
        rt.pointer_move(480., 460.);
        rt.frame(0.);
        rt.pointer_up(480., 460.);
        rt.frame(0.);
        assert_eq!(rt.state.doc.elements().len(), count + 1);
        let rect = rt.state.doc.elements().last().unwrap();
        assert_eq!(rect.kind, "rectangle");
        assert!((rect.width * rt.state.zoom as f64 - 80.).abs() < 2.);
        assert!((rect.height * rt.state.zoom as f64 - 60.).abs() < 2.);
        rt.key(KeyEvent { key: Key::Command('z'), mods: Default::default() });
        rt.frame(0.);
        assert_eq!(rt.state.doc.elements().iter().filter(|e| !e.is_deleted).count(), count);
    }
}
