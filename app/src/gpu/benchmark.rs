//! Run with cargo test --workspace --release canvas_benchmark -- --ignored --nocapture
use std::time::Instant;

use eframe::egui::{Rect, pos2, vec2};

use super::*;
use crate::{render, view::View};

#[test]
#[ignore = "requires a hardware GPU and an idle machine"]
fn canvas_benchmark() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let info = adapter.get_info();
    println!("{} {:?} {} {}", info.name, info.backend, info.driver, info.driver_info);
    assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let mut gpu = Drawer { device, queue, renderer: None };
    let mut cpu = render::Drawer::default();
    let canvas = vec2(1440., 900.);
    for fixture in ["diagram", "shapes", "text", "freedraw"] {
        let path = format!("../tests/fixtures/synthetic/{fixture}.excalidraw");
        let scene = Arc::new(excalidraw_render::load(path.as_ref()).unwrap());
        let b = scene.bounds().unwrap();
        let fit = View::fit(Rect::from_min_max(pos2(b.min_x, b.min_y), pos2(b.max_x, b.max_y)), canvas);
        for ppp in [1., 2.] {
            let mut request = Request {
                scene: scene.clone(),
                scene_id: 0,
                view: fit,
                canvas,
                margin: 0.,
                ppp,
                settled: true,
                options: Default::default(),
                fresh: true,
            };
            let size = request.size_px().map(|n| n as u32);
            let mut samples = [Vec::new(), Vec::new()];
            for i in 0..65 {
                request.view = fit;
                request.view.zoom_about(pos2(720., 450.), 1. + (i % 20) as f32 * 0.01);
                // Alternate order, timing the same view on each backend. Wait for GPU completion.
                for backend in [i % 2, 1 - i % 2] {
                    let start = Instant::now();
                    let ms = if backend == 0 {
                        let frame = cpu.draw(request.clone());
                        assert!(matches!(frame.update, render::Update::Full(_)));
                        frame.render_ms
                    } else {
                        let _texture = gpu
                            .draw(&request, request.view.pixmap_transform(0., ppp), size)
                            .unwrap()
                            .expect("unexpected CPU fallback");
                        start.elapsed().as_secs_f32() * 1000.
                    };
                    if i == 0 && ppp == 1. && fixture == "diagram" {
                        println!("first draw backend={} {ms:.2} ms", ["CPU", "GPU"][backend]);
                    }
                    if i >= 5 {
                        samples[backend].push(ms);
                    }
                }
            }
            for (label, mut times) in ["CPU", "GPU"].into_iter().zip(samples) {
                times.sort_by(f32::total_cmp);
                println!("{fixture} {ppp}x {label} median={:.3} p95={:.3} ms", (times[29] + times[30]) / 2., times[56]);
            }
        }
    }
}
