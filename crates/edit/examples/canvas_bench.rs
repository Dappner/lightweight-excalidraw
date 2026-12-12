//! Time full editor frames, including background fill, while panning or zooming.
//! cargo run --release --example canvas_bench [drawing.excalidraw]
use std::time::Instant;

use excalidraw_render::{
    CanvasOptions, RenderKind, Renderer,
    tiny_skia::{Pixmap, Transform},
};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "tests/fixtures/synthetic/diagram.excalidraw".into());
    let scene = excalidraw_render::load(std::path::Path::new(&path)).expect("load");
    let b = scene.bounds().expect("non-empty drawing");
    println!("{path}, {} elements", scene.elements.len());
    for (w, h) in [(1440, 900), (2880, 1800)] {
        let scale = (w as f32 / (b.width() + 40.)).min(h as f32 / (b.height() + 40.));
        let mut pixels = Pixmap::new(w, h).unwrap();
        for zoom in [false, true] {
            let mut renderer = Renderer::new();
            let mut samples = Vec::new();
            let mut progress = Instant::now();
            for i in 0..105 {
                let s = if zoom { scale * (0.95 + (i % 50) as f32 * 0.002) } else { scale };
                let view = Transform::from_translate(20. - b.min_x, 20. - b.min_y)
                    .post_scale(s, s)
                    .post_translate((i % 20) as f32, 0.);
                let start = Instant::now();
                let kind = renderer.render(&scene, &mut pixels.as_mut(), view, &CanvasOptions::default());
                assert_eq!(kind, RenderKind::Full);
                if i >= 5 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.);
                }
                if progress.elapsed().as_secs() >= 10 {
                    println!("  {} frames", i + 1);
                    progress = Instant::now();
                }
            }
            samples.sort_by(f64::total_cmp);
            let action = if zoom { "zoom" } else { "pan" };
            println!("{w}x{h} {action} p50 {:.2} ms, p95 {:.2} ms", samples[50], samples[95]);
        }
    }
}
