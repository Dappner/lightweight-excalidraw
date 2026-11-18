//! Draws the scene on a worker thread so panning and zooming never wait for the renderer.
//!
//! Only the newest request matters: while a frame is drawing, newer requests replace each
//! other in the queue and the worker picks up the last one. The canvas keeps showing the
//! previous frame, moved and scaled to match the view, until the new one arrives.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{Color32, Context, Vec2};
use excalidraw_render::Scene;

use crate::view::View;

/// Textures can't be bigger than this on any GPU wgpu runs on by default.
pub const MAX_TEXTURE_PIXELS: usize = 8192;

/// Everything that decides what a frame looks like.
#[derive(Clone)]
pub struct Request {
    pub scene: Arc<Scene>,
    /// Which scene `scene` is; changes with every load.
    pub scene_id: u64,
    pub view: View,
    /// Canvas size in points.
    pub canvas: Vec2,
    /// Extra points drawn around the canvas on every side, so small pans need no new frame.
    pub margin: f32,
    pub ppp: f32,
}

impl Request {
    /// Whether `other` would draw the same pixels.
    pub fn same_as(&self, other: &Request) -> bool {
        self.scene_id == other.scene_id
            && self.view == other.view
            && self.canvas == other.canvas
            && self.margin == other.margin
            && self.ppp == other.ppp
    }

    /// Pixmap size in device pixels.
    pub fn size_px(&self) -> [usize; 2] {
        let px = |points: f32| ((points + 2.0 * self.margin) * self.ppp).ceil().clamp(1.0, MAX_TEXTURE_PIXELS as f32);
        [px(self.canvas.x) as usize, px(self.canvas.y) as usize]
    }
}

pub struct Frame {
    pub request: Request,
    pub size: [usize; 2],
    /// Premultiplied RGBA, row by row: the layout both tiny-skia and egui use.
    pub pixels: Vec<Color32>,
    /// How long drawing this frame took, in milliseconds.
    pub render_ms: f32,
}

/// Draws `request`. Pure, so it is testable without a window.
pub fn render_frame(request: Request) -> Frame {
    let started = std::time::Instant::now();
    let size = request.size_px();
    let mut pixels = vec![Color32::TRANSPARENT; size[0] * size[1]];
    if let Some(mut pixmap) =
        tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut pixels), size[0] as u32, size[1] as u32)
    {
        pixmap.fill(request.scene.background());
        let transform = request.view.pixmap_transform(request.margin, request.ppp);
        excalidraw_render::render(&request.scene, &mut pixmap, transform);
    }
    Frame { request, size, pixels, render_ms: started.elapsed().as_secs_f32() * 1000.0 }
}

#[derive(Default)]
struct Queue {
    job: Option<Request>,
    closed: bool,
}

pub struct Renderer {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    frames: Receiver<Frame>,
}

impl Renderer {
    /// Starts the worker; `ctx` is woken whenever a frame is ready.
    pub fn new(ctx: &Context) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let (tx, frames) = channel();
        let worker_queue = queue.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || worker(&worker_queue, &tx, &ctx))
            .expect("spawn render thread");
        Self { queue, frames }
    }

    /// Queues `request`, replacing any request still waiting.
    pub fn submit(&self, request: Request) {
        let (lock, wake) = &*self.queue;
        lock.lock().unwrap_or_else(|p| p.into_inner()).job = Some(request);
        wake.notify_one();
    }

    /// The newest finished frame, if any arrived since the last call.
    pub fn poll(&self) -> Option<Frame> {
        self.frames.try_iter().last()
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let (lock, wake) = &*self.queue;
        lock.lock().unwrap_or_else(|p| p.into_inner()).closed = true;
        wake.notify_one();
    }
}

fn worker(queue: &(Mutex<Queue>, Condvar), frames: &Sender<Frame>, ctx: &Context) {
    let (lock, wake) = queue;
    loop {
        let request = {
            let mut q = lock.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if q.closed {
                    return;
                }
                if let Some(job) = q.job.take() {
                    break job;
                }
                q = wake.wait(q).unwrap_or_else(|p| p.into_inner());
            }
        };
        if frames.send(render_frame(request)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    fn scene() -> Arc<Scene> {
        Arc::new(
            excalidraw_render::load_str(
                r##"{"elements":[{"id":"a","type":"rectangle","x":10,"y":10,"width":30,"height":20,
                "strokeColor":"#ff0000","backgroundColor":"transparent","fillStyle":"solid",
                "strokeWidth":2,"roughness":0,"opacity":100,"angle":0,"seed":1}],
                "appState":{"viewBackgroundColor":"#101010"}}"##,
            )
            .unwrap(),
        )
    }

    fn request(ppp: f32) -> Request {
        Request { scene: scene(), scene_id: 1, view: View::default(), canvas: vec2(100.0, 60.0), margin: 10.0, ppp }
    }

    #[test]
    fn frame_covers_the_canvas_and_margin_at_device_resolution() {
        let frame = render_frame(request(2.0));
        assert_eq!(frame.size, [240, 160]);
        assert_eq!(frame.pixels.len(), 240 * 160);
    }

    #[test]
    fn frame_is_filled_with_the_scene_background() {
        let frame = render_frame(request(1.0));
        // The top-left pixel is in the margin, far from the drawing.
        assert_eq!(frame.pixels[0], Color32::from_rgb(0x10, 0x10, 0x10));
    }

    #[test]
    fn frame_size_is_clamped_to_the_texture_limit() {
        let mut req = request(2.0);
        req.canvas = vec2(10_000.0, 10_000.0);
        assert_eq!(req.size_px(), [MAX_TEXTURE_PIXELS, MAX_TEXTURE_PIXELS]);
    }

    #[test]
    fn requests_compare_by_what_they_draw() {
        let a = request(1.0);
        let mut b = a.clone();
        assert!(a.same_as(&b));
        b.view.zoom = 2.0;
        assert!(!a.same_as(&b));
    }

    #[test]
    fn worker_delivers_the_newest_request() {
        let renderer = Renderer::new(&Context::default());
        let first = request(1.0);
        let mut last = request(1.0);
        last.scene_id = 99;
        renderer.submit(first);
        renderer.submit(last);
        let start = std::time::Instant::now();
        let mut newest = None;
        while start.elapsed() < std::time::Duration::from_secs(5) {
            if let Some(frame) = renderer.poll() {
                newest = Some(frame.request.scene_id);
                if frame.request.scene_id == 99 {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(newest, Some(99));
    }

    /// Frame cost while dragging one element of `06-chord-editor`, as the app does it: move, take a
    /// snapshot, draw the viewport. Run with
    /// `cargo test --workspace --release -- --ignored --nocapture bench_drag`.
    #[test]
    #[ignore = "a benchmark: prints timings"]
    fn bench_drag() {
        use excalidraw_edit::{Document, Modifiers, Point};
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/06-chord-editor.excalidraw");
        let mut doc = Document::load(&path).unwrap();
        // The chord pad at (349, 166).
        doc.set_selection(&["e648".to_string()]);
        let g = doc.begin_move(Point::new(400.0, 200.0), 0.5).unwrap();
        let scene = doc.snapshot();
        let fit = {
            let b = scene.bounds().unwrap();
            View::fit(
                eframe::egui::Rect::from_min_max(
                    eframe::egui::pos2(b.min_x, b.min_y),
                    eframe::egui::pos2(b.max_x, b.max_y),
                ),
                vec2(940.0, 500.0),
            )
        };
        let first = std::time::Instant::now();
        let _ = render_frame(Request {
            scene: scene.clone(),
            scene_id: 0,
            view: fit,
            canvas: vec2(940.0, 500.0),
            margin: 96.0,
            ppp: 2.0,
        });
        println!("first frame (cold caches): {:.2} ms", first.elapsed().as_secs_f64() * 1000.0);
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        for (margin, ppp) in [(96.0, 2.0), (0.0, 2.0), (96.0, 1.0), (0.0, 1.0)] {
            let (mut edit, mut snap, mut draw) = (Vec::new(), Vec::new(), Vec::new());
            for i in 1..=40_u32 {
                let t = std::time::Instant::now();
                doc.move_selection(
                    &g,
                    Point::new(400.0 + f64::from(i) * 5.0, 200.0 + f64::from(i) * 3.0),
                    Modifiers::default(),
                );
                edit.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = std::time::Instant::now();
                let scene = doc.snapshot();
                snap.push(t.elapsed().as_secs_f64() * 1000.0);
                let t = std::time::Instant::now();
                let request =
                    Request { scene, scene_id: u64::from(i), view: fit, canvas: vec2(940.0, 500.0), margin, ppp };
                let _ = render_frame(request);
                draw.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "margin {margin:>4} ppp {ppp}: move {:.3} ms, snapshot {:.3} ms, render {:.2} ms (940x500 viewport, 168 elements)",
                mean(&edit),
                mean(&snap),
                mean(&draw)
            );
        }
    }
}
