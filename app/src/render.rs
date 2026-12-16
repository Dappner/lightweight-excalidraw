//! Draws the scene on a worker thread so panning and zooming never wait for the renderer.
//!
//! Only the newest request matters: while a frame is drawing, newer requests replace each
//! other in the queue and the worker picks up the last one. The canvas keeps showing the
//! previous frame, moved and scaled to match the view, until the new one arrives.
//!
//! While editing, most frames change one element: `excalidraw_render::Renderer` remembers what the
//! last frame showed and redraws only the rectangle the changed elements touch, so the canvas
//! uploads just that rectangle. The worker holds no frame of its own: the texture is the only copy. Once the pointer is up, one exact full frame replaces the
//! approximate partial ones.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{Color32, Context, Vec2};
use excalidraw_render::{CanvasOptions, Scene};

use crate::{config::Rendering, view::View};

/// Textures can't be bigger than this on any GPU wgpu runs on by default.
pub const MAX_TEXTURE_PIXELS: usize = 8192;

/// How long after the last frame the worker tidies up ([`crate::memory::rest`]).
const REST: std::time::Duration = std::time::Duration::from_millis(700);
/// Keep the GPU renderer warm during short pauses before releasing its scratch buffers.
const GPU_REST: std::time::Duration = std::time::Duration::from_secs(5);

/// Everything that decides what a frame looks like.
#[derive(Clone)]
pub struct Request {
    pub scene: Arc<Scene>,
    /// Which scene `scene` is: the document in the high 32 bits, its revision in the low ones.
    pub scene_id: u64,
    pub view: View,
    /// Canvas size in points.
    pub canvas: Vec2,
    /// Extra points drawn around the canvas on every side, so small pans need no new frame.
    pub margin: f32,
    pub ppp: f32,
    /// No gesture is in progress: the frame should be exact, not an approximate partial redraw.
    pub settled: bool,
    /// The theme and the grid.
    pub options: CanvasOptions,
    /// The canvas has no texture (it was dropped, or never made): the frame must be a full one,
    /// since a partial update has nothing to patch. Not part of [`Request::same_as`]: it says where
    /// the pixels go, not what they look like.
    pub fresh: bool,
}

impl Request {
    /// Whether `other` would draw the same pixels.
    pub fn same_as(&self, other: &Request) -> bool {
        self.scene_id == other.scene_id
            && self.view == other.view
            && self.canvas == other.canvas
            && self.margin == other.margin
            && self.ppp == other.ppp
            && self.settled == other.settled
            && self.options == other.options
    }

    /// Pixmap size in device pixels.
    pub fn size_px(&self) -> [usize; 2] {
        let px = |points: f32| ((points + 2.0 * self.margin) * self.ppp).ceil().clamp(1.0, MAX_TEXTURE_PIXELS as f32);
        [px(self.canvas.x) as usize, px(self.canvas.y) as usize]
    }
}

/// What a finished frame changes in the canvas' texture.
pub enum Update {
    /// The whole texture, premultiplied RGBA row by row: the layout both tiny-skia and egui use.
    Full(Vec<Color32>),
    /// Only a rectangle (`pos` and `size` in pixels) of the texture, same layout.
    Partial { pos: [usize; 2], size: [usize; 2], pixels: Vec<Color32> },
    /// A finished GPU frame, ready for egui to sample.
    Gpu(wgpu::TextureView),
}

pub struct Frame {
    pub request: Request,
    /// Size of the whole texture in pixels.
    pub size: [usize; 2],
    pub update: Update,
    /// How long drawing this frame took, in milliseconds.
    pub render_ms: f32,
}

/// Draws requests, incrementally where it can. It keeps no pixels between frames: a full frame's
/// buffer goes to the canvas' texture as it is, and a partial one is only the rectangle that
/// changed, so the one copy of the frame is the texture on the GPU.
#[derive(Default)]
pub struct Drawer {
    /// Size of the frame the canvas' texture holds, as far as the drawer knows.
    size: [usize; 2],
    renderer: excalidraw_render::Renderer,
    document: Option<u64>,
    /// The texture holds partial redraws, which may differ from a full render by a few edge pixels.
    approximate: bool,
}

impl Drawer {
    /// Draws `request`. Pure apart from the memory of the previous frame, so it is testable without a window.
    pub fn draw(&mut self, request: Request) -> Frame {
        let started = std::time::Instant::now();
        let size = request.size_px();
        let document = request.scene_id >> 32;
        if self.document != Some(document) {
            self.renderer.clear_cache();
        }
        if request.fresh
            || self.size != size
            || self.document != Some(document)
            || (request.settled && self.approximate)
        {
            self.size = size;
            self.document = Some(document);
            self.renderer.reset();
            self.approximate = false;
        }
        let transform = request.view.pixmap_transform(request.margin, request.ppp);
        let (width, height) = (size[0] as u32, size[1] as u32);
        let update = match self.renderer.patch(&request.scene, (width, height), transform, &request.options) {
            Some(patch) => {
                self.approximate = true;
                let [x, y, w, h] = patch.rect.map(|v| v as usize);
                match patch.pixels {
                    Some(pixmap) => Update::Partial { pos: [x, y], size: [w, h], pixels: pixels_of(pixmap.take()) },
                    None => Update::Partial { pos: [x, y], size: [0, 0], pixels: Vec::new() },
                }
            }
            None => {
                // Everything in view is drawn: what the images are drawn at now is what they need.
                excalidraw_render::image_cache::begin_frame();
                let mut pixels = vec![Color32::TRANSPARENT; size[0] * size[1]];
                if let Some(mut pixmap) =
                    tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut pixels), width, height)
                {
                    self.renderer.render(&request.scene, &mut pixmap, transform, &request.options);
                }
                self.approximate = false;
                Update::Full(pixels)
            }
        };
        Frame { request, size, update, render_ms: started.elapsed().as_secs_f32() * 1000.0 }
    }
}

/// tiny-skia's premultiplied RGBA bytes as egui's pixels: the same layout, so the buffer is reused.
fn pixels_of(bytes: Vec<u8>) -> Vec<Color32> {
    bytemuck::allocation::try_cast_vec(bytes).unwrap_or_else(|(_, bytes)| bytemuck::cast_slice(&bytes).to_vec())
}

/// Draws `request` from scratch.
#[cfg(test)]
pub fn render_frame(request: Request) -> Frame {
    Drawer::default().draw(request)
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
    pub fn new(ctx: &Context, gpu: Option<&egui_wgpu::RenderState>, rendering: Rendering) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let (tx, frames) = channel();
        let worker_queue = queue.clone();
        let ctx = ctx.clone();
        let gpu = gpu.and_then(|state| crate::gpu::Drawer::new(state, rendering));
        std::thread::Builder::new()
            .name("render".into())
            .spawn(move || worker(&worker_queue, &tx, &ctx, gpu, rendering))
            .expect("spawn render thread");
        Self { queue, frames }
    }

    /// Queues `request`, replacing any request still waiting.
    pub fn submit(&self, request: Request) {
        let (lock, wake) = &*self.queue;
        lock.lock().unwrap_or_else(|p| p.into_inner()).job = Some(request);
        wake.notify_one();
    }

    /// The finished frames that arrived since the last call, oldest first, to be applied in order
    /// (partial frames build on the ones before them). Anything before the newest full frame is
    /// dropped: that frame replaces it.
    pub fn poll(&self) -> Vec<Frame> {
        let mut frames: Vec<Frame> = self.frames.try_iter().collect();
        if let Some(last_full) = frames.iter().rposition(|f| !matches!(f.update, Update::Partial { .. })) {
            frames.drain(..last_full);
        }
        frames
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let (lock, wake) = &*self.queue;
        lock.lock().unwrap_or_else(|p| p.into_inner()).closed = true;
        wake.notify_one();
    }
}

fn worker(
    queue: &(Mutex<Queue>, Condvar),
    frames: &Sender<Frame>,
    ctx: &Context,
    mut gpu: Option<crate::gpu::Drawer>,
    rendering: Rendering,
) {
    let (lock, wake) = queue;
    let mut drawer = Drawer::default();
    // Nothing was drawn since the last tidy-up.
    let mut tidy = true;
    let mut reported_gpu = None;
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
                let idle = if !tidy {
                    REST
                } else if gpu.as_ref().is_some_and(crate::gpu::Drawer::has_resources) {
                    GPU_REST
                } else {
                    q = wake.wait(q).unwrap_or_else(|p| p.into_inner());
                    continue;
                };
                // The view has come to rest: let go of what drawing it no longer needs.
                let (guard, timeout) = wake.wait_timeout(q, idle).unwrap_or_else(|p| p.into_inner());
                q = guard;
                if timeout.timed_out() && q.job.is_none() && !q.closed {
                    drop(q);
                    if tidy {
                        if let Some(gpu) = &mut gpu {
                            gpu.release_resources();
                            crate::memory::release_free_memory();
                        }
                    } else {
                        let low = rendering == Rendering::LowMemory;
                        if low {
                            drawer.renderer.clear_cache();
                        } else {
                            drawer.renderer.trim_cache();
                        }
                        crate::memory::rest(low);
                        tidy = true;
                    }
                    q = lock.lock().unwrap_or_else(|p| p.into_inner());
                }
            }
        };
        tidy = false;
        let started = std::time::Instant::now();
        let size = request.size_px();
        let output = gpu.as_mut().map(|gpu| {
            let transform = request.view.pixmap_transform(request.margin, request.ppp);
            gpu.draw(&request, transform, size.map(|n| n as u32))
        });
        let texture = match output {
            Some(Ok(texture)) => texture,
            Some(Err(error)) => {
                eprintln!("GPU canvas failed; using CPU canvas: {error}");
                gpu = None;
                None
            }
            None => None,
        };
        if let Some(backend) = &gpu
            && reported_gpu != Some(texture.is_some())
        {
            if texture.is_some() {
                // The GPU frame supersedes the CPU patch base and doesn't use decoded images.
                drawer.renderer.clear_cache();
                excalidraw_render::image_cache::begin_frame();
            }
            reported_gpu = Some(texture.is_some());
            eprintln!("Canvas renderer: {}", if texture.is_some() { backend.label() } else { "CPU (tiny-skia)" });
        }
        let frame = match texture {
            Some(texture) => {
                // A CPU patch must build on a CPU frame, so the next fallback starts from scratch.
                drawer.renderer.reset();
                Frame {
                    request,
                    size,
                    update: Update::Gpu(texture),
                    render_ms: started.elapsed().as_secs_f32() * 1000.0,
                }
            }
            None => drawer.draw(request),
        };
        if frames.send(frame).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
pub(crate) mod tests {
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
        Request {
            scene: scene(),
            scene_id: 1,
            view: View::default(),
            canvas: vec2(100.0, 60.0),
            margin: 10.0,
            ppp,
            settled: true,
            options: CanvasOptions::default(),
            fresh: false,
        }
    }

    fn full(frame: &Frame) -> &[Color32] {
        match &frame.update {
            Update::Full(pixels) => pixels,
            _ => panic!("expected a full CPU frame"),
        }
    }

    #[test]
    fn frame_covers_the_canvas_and_margin_at_device_resolution() {
        let frame = render_frame(request(2.0));
        assert_eq!(frame.size, [240, 160]);
        assert_eq!(full(&frame).len(), 240 * 160);
    }

    #[test]
    fn frame_is_filled_with_the_scene_background() {
        let frame = render_frame(request(1.0));
        // The top-left pixel is in the margin, far from the drawing.
        assert_eq!(full(&frame)[0], Color32::from_rgb(0x10, 0x10, 0x10));
    }

    #[test]
    fn a_dark_frame_is_the_background_through_the_theme_filter() {
        let mut req = request(1.0);
        req.options.theme = excalidraw_render::Theme::Dark;
        let frame = render_frame(req);
        // #101010 inverted at 93%: 0.93 - 0.86 * 16 / 255 = 0.876 -> 223.
        assert_eq!(full(&frame)[0], Color32::from_rgb(223, 223, 223));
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
        let mut c = a.clone();
        c.options.theme = excalidraw_render::Theme::Dark;
        assert!(!a.same_as(&c), "the theme changes the pixels");
    }

    #[test]
    fn worker_delivers_the_newest_request() {
        let renderer = Renderer::new(&Context::default(), None, Rendering::default());
        let first = request(1.0);
        let mut last = request(1.0);
        last.scene_id = 99;
        renderer.submit(first);
        renderer.submit(last);
        let start = std::time::Instant::now();
        let mut newest = None;
        while start.elapsed() < std::time::Duration::from_secs(5) {
            if let Some(frame) = renderer.poll().last() {
                newest = Some(frame.request.scene_id);
                if frame.request.scene_id == 99 {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(newest, Some(99));
    }

    /// Tests that flip the process-wide [`excalidraw_render::set_ellipse_hooks`] hold this.
    pub(crate) static ELLIPSE_HOOKS: Mutex<()> = Mutex::new(());

    #[test]
    fn changing_the_ellipse_ends_redraws_the_same_scene_and_a_dropped_texture_gets_a_full_frame() {
        let _guard = ELLIPSE_HOOKS.lock().unwrap_or_else(|p| p.into_inner());
        let was = excalidraw_render::ellipse_hooks();
        let mut req = request(1.0);
        req.scene = Arc::new(
            excalidraw_render::load_str(
                r##"{"elements":[{"id":"e","type":"ellipse","x":10,"y":10,"width":70,"height":40,
                "strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid",
                "strokeWidth":2,"roughness":2,"opacity":100,"angle":0,"seed":7}]}"##,
            )
            .unwrap(),
        );
        let mut drawer = Drawer::default();
        excalidraw_render::set_ellipse_hooks(true);
        let hooked = full(&drawer.draw(req.clone())).to_vec();

        // Same scene, same view: the display list cached in the scene must not be reused. (Not
        // settled, so the next draw isn't a full one anyway.)
        excalidraw_render::set_ellipse_hooks(false);
        req.settled = false;
        let patched = drawer.draw(req.clone());
        // The canvas dropped its texture: although nothing changed since, the answer is a full frame.
        req.fresh = true;
        let fresh = drawer.draw(req.clone());
        let exact = Drawer::default().draw(req);
        excalidraw_render::set_ellipse_hooks(was);

        let Update::Partial { size, .. } = patched.update else { panic!("the ellipse alone is redrawn") };
        assert!(size[0] * size[1] > 0, "the ellipse is redrawn");
        assert_ne!(full(&fresh), &hooked[..], "the ends changed");
        assert_eq!(full(&fresh), full(&exact));
    }

    #[test]
    fn moving_one_element_redraws_only_its_rectangle_and_settling_makes_it_exact() {
        // A change of the ellipse setting mid-test would redraw everything.
        let _guard = ELLIPSE_HOOKS.lock().unwrap_or_else(|p| p.into_inner());
        use excalidraw_edit::{Document, Modifiers, Point};
        let mut doc = Document::load_str(
            r##"{"type":"excalidraw","version":2,"elements":[
            {"id":"a","type":"rectangle","x":10,"y":10,"width":40,"height":30,"strokeColor":"#ff0000",
             "backgroundColor":"#ffc9c9","fillStyle":"solid","strokeWidth":2,"roughness":0,"opacity":100,"angle":0,
             "seed":1,"groupIds":[],"roundness":null,"version":1,"versionNonce":1,"isDeleted":false,
             "boundElements":null,"updated":1,"link":null,"locked":false,"frameId":null,"strokeStyle":"solid"},
            {"id":"b","type":"rectangle","x":300,"y":200,"width":40,"height":30,"strokeColor":"#0000ff",
             "backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,"roughness":0,"opacity":100,"angle":0,
             "seed":2,"groupIds":[],"roundness":null,"version":1,"versionNonce":1,"isDeleted":false,
             "boundElements":null,"updated":1,"link":null,"locked":false,"frameId":null,"strokeStyle":"solid"}],
            "appState":{}}"##,
        )
        .unwrap();
        let request = |doc: &Document, settled: bool| Request {
            scene: doc.snapshot(),
            scene_id: (7 << 32) | doc.revision(),
            view: View::default(),
            canvas: vec2(400.0, 300.0),
            margin: 0.0,
            ppp: 1.0,
            settled,
            options: CanvasOptions::default(),
            fresh: false,
        };
        let mut drawer = Drawer::default();
        let first = drawer.draw(request(&doc, true));
        assert!(matches!(first.update, Update::Full(_)));

        doc.set_selection(&["a".to_string()]);
        let g = doc.begin_move(Point::new(20.0, 20.0), 1.0).unwrap();
        doc.move_selection(&g, Point::new(60.0, 50.0), Modifiers::default());
        let dragged = drawer.draw(request(&doc, false));
        let Update::Partial { size, .. } = &dragged.update else { panic!("a drag redraws a rectangle only") };
        assert!(size[0] * size[1] < 400 * 300 / 4, "{size:?} is a small part of the canvas");
        assert!(dragged.render_ms < first.render_ms * 4.0 + 50.0);

        // Pointer up: the settled frame is a full one and identical to drawing the scene from scratch.
        doc.finish_move(g);
        let settled = drawer.draw(request(&doc, true));
        let exact = Drawer::default().draw(request(&doc, true));
        assert_eq!(full(&settled), full(&exact));
    }

    /// Frame cost while dragging one element of `synthetic/diagram`, as the app does it: move, take a
    /// snapshot, draw the viewport. Run with
    /// `cargo test --workspace --release -- --ignored --nocapture bench_drag`.
    #[test]
    #[ignore = "a benchmark: prints timings"]
    fn bench_drag() {
        use excalidraw_edit::{Document, Modifiers, Point};
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/synthetic/diagram.excalidraw");
        let mut doc = Document::load(&path).unwrap();
        // The "Decode" box at (750, 440).
        doc.set_selection(&["node-2-3".to_string()]);
        let g = doc.begin_move(Point::new(820.0, 480.0), 0.5).unwrap();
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
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        for (margin, ppp) in [(96.0, 2.0), (96.0, 1.0)] {
            let request = |scene: Arc<Scene>, id: u64, settled: bool| Request {
                scene,
                scene_id: id,
                view: fit,
                canvas: vec2(940.0, 500.0),
                margin,
                ppp,
                settled,
                options: CanvasOptions::default(),
                fresh: false,
            };
            let mut drawer = Drawer::default();
            let first = std::time::Instant::now();
            let _ = drawer.draw(request(doc.snapshot(), 0, true));
            let cold = first.elapsed().as_secs_f64() * 1000.0;
            let (mut edit, mut snap, mut partial, mut full) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
                let frame = drawer.draw(request(scene.clone(), u64::from(i), false));
                partial.push(t.elapsed().as_secs_f64() * 1000.0);
                assert!(matches!(frame.update, Update::Partial { .. }));
                let t = std::time::Instant::now();
                let _ = Drawer::default().draw(request(scene, u64::from(i), true));
                full.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "margin {margin:.0} ppp {ppp}: first frame {cold:.1} ms; per frame while dragging: move {:.3} ms, \
                 snapshot {:.3} ms, partial redraw {:.2} ms (a full redraw would take {:.1} ms)",
                mean(&edit),
                mean(&snap),
                mean(&partial),
                mean(&full)
            );
        }
    }
}
