//! Re-render benchmark: move one element of a fixture and rebuild + raster the viewport.
//!
//! `cargo run --release --example rerender_bench [fixture.excalidraw]` (defaults to
//! `tests/fixtures/synthetic/diagram.excalidraw`). Prints progress and the timings.

use std::time::Instant;

use excalidraw_edit::{Document, Modifiers, Point};
use excalidraw_render::{
    CanvasOptions, RenderKind, Renderer,
    tiny_skia::{Pixmap, Transform},
};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "tests/fixtures/synthetic/diagram.excalidraw".into());
    let mut doc = Document::load(std::path::Path::new(&path)).expect("load");
    println!("{path}: {} elements", doc.elements().len());

    // Fit the drawing into a viewport, like the viewer does at start.
    let scene0 = doc.snapshot();
    let b = scene0.bounds().expect("non-empty scene");
    let rects: Vec<&excalidraw_edit::Element> =
        doc.elements().iter().filter(|e| !e.is_deleted && e.kind == "rectangle").collect();
    let panel = rects[rects.len() / 8].id.clone();
    let small = rects.iter().min_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height))).unwrap().id.clone();
    drop(rects);
    let runs = [
        ("1440x900 @1x, medium rectangle", 1440u32, 900u32, panel.clone()),
        ("1440x900 @1x, smallest rectangle", 1440, 900, small.clone()),
        ("2880x1800 @2x (retina), medium rectangle", 2880, 1800, panel),
        ("2880x1800 @2x (retina), smallest rectangle", 2880, 1800, small),
    ];
    for (name, w, h, target) in runs {
        let zoom = (f64::from(w) / f64::from(b.width() + 40.0)).min(f64::from(h) / f64::from(b.height() + 40.0)) as f32;
        let view = Transform::from_translate(-b.min_x + 20.0, -b.min_y + 20.0).post_scale(zoom, zoom);
        let mut pixmap = Pixmap::new(w, h).unwrap();

        doc.set_selection(std::slice::from_ref(&target));
        let start = Point::new(0.0, 0.0);
        let g = doc.begin_move(start, 1.0).unwrap();

        // Cold: the first render builds every element.
        let t = Instant::now();
        excalidraw_render::render(&doc.snapshot(), &mut pixmap.as_mut(), view);
        let cold = t.elapsed();

        let (mut edit_t, mut build_t, mut raster_t, mut total_t) = (vec![], vec![], vec![], vec![]);
        let (mut inc_t, mut inc_px) = (vec![], vec![]);
        let mut renderer = Renderer::new();
        let mut inc_pixmap = Pixmap::new(w, h).unwrap();
        renderer.render(&doc.snapshot(), &mut inc_pixmap.as_mut(), view, &CanvasOptions::default());
        let frames = 200;
        for i in 0..frames {
            let t0 = Instant::now();
            doc.move_selection(&g, Point::new(f64::from(i % 50) + 1.0, 0.0), Modifiers::default());
            let scene = doc.snapshot();
            let t1 = Instant::now();
            // Forces the (cached) display list to be assembled.
            let _ = scene.bounds();
            let t2 = Instant::now();
            pixmap.fill(excalidraw_render::tiny_skia::Color::WHITE);
            excalidraw_render::render(&scene, &mut pixmap.as_mut(), view);
            let t3 = Instant::now();
            // Incremental: the same frame through the `Renderer`.
            let t4 = Instant::now();
            let kind = renderer.render(&scene, &mut inc_pixmap.as_mut(), view, &CanvasOptions::default());
            inc_t.push(t4.elapsed().as_secs_f64() * 1e3);
            if let RenderKind::Partial([_, _, rw, rh]) = kind {
                inc_px.push(f64::from(rw) * f64::from(rh));
            }
            edit_t.push((t1 - t0).as_secs_f64() * 1e3);
            build_t.push((t2 - t1).as_secs_f64() * 1e3);
            raster_t.push((t3 - t2).as_secs_f64() * 1e3);
            total_t.push((t3 - t0).as_secs_f64() * 1e3);
            if i % 50 == 49 {
                println!("  {name}: {} / {frames} frames", i + 1);
            }
        }
        let stat = |v: &mut Vec<f64>| {
            v.sort_by(|a, b| a.total_cmp(b));
            (v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1])
        };
        println!("{name}: cold full render {:.1} ms", cold.as_secs_f64() * 1e3);
        for (label, v) in [
            ("edit (update + snapshot)", &mut edit_t),
            ("display rebuild", &mut build_t),
            ("raster", &mut raster_t),
            ("total", &mut total_t),
        ] {
            let (p50, p95, max) = stat(v);
            println!("  {label:<26} p50 {p50:6.2} ms   p95 {p95:6.2} ms   max {max:6.2} ms");
        }
        let (p50, p95, max) = stat(&mut inc_t);
        println!("  {:<26} p50 {p50:6.2} ms   p95 {p95:6.2} ms   max {max:6.2} ms", "incremental Renderer");
        if !inc_px.is_empty() {
            let (p50, _, max) = stat(&mut inc_px);
            println!("  redrawn region             p50 {p50:6.0} px    max {max:6.0} px of {}", w * h);
        }
        doc.cancel_gesture();
    }
}
