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
    let retain = std::env::var("LWX_GPU_CANVAS").as_deref() == Ok("retained");
    let direct = std::env::var("LWX_GPU_CANVAS").as_deref() == Ok("direct");
    let mut gpu = Drawer { device, queue, renderer: None, retain, cached: None, direct: direct.then(Box::default) };
    let label = if direct {
        "Direct"
    } else if retain {
        "Retained"
    } else {
        "GPU"
    };
    let mut cpu = render::Drawer::default();
    let canvas = vec2(1440., 900.);
    for (id, fixture) in ["diagram", "shapes", "text", "freedraw"].into_iter().enumerate() {
        let path = format!("../tests/fixtures/synthetic/{fixture}.excalidraw");
        let scene = Arc::new(excalidraw_render::load(path.as_ref()).unwrap());
        let b = scene.bounds().unwrap();
        let fit = View::fit(Rect::from_min_max(pos2(b.min_x, b.min_y), pos2(b.max_x, b.max_y)), canvas);
        for ppp in [1., 2.] {
            let mut request = Request {
                scene: scene.clone(),
                // Treat each scale as a fresh document, not an edit of the previous case.
                scene_id: ((2 * id) as u64 + ppp as u64) << 32,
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
            let before = gpu.direct.as_ref().map_or(0, |d| d.uploads);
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
                        println!("first draw backend={} {ms:.2} ms", ["CPU", label][backend]);
                    }
                    if i >= 5 {
                        samples[backend].push(ms);
                    }
                }
            }
            for (label, mut times) in ["CPU", label].into_iter().zip(samples) {
                times.sort_by(f32::total_cmp);
                println!("{fixture} {ppp}x {label} median={:.3} p95={:.3} ms", (times[29] + times[30]) / 2., times[56]);
            }
            if direct {
                let d = gpu.direct.as_ref().unwrap();
                let bytes = d.bytes();
                let uploads = d.uploads;
                assert_eq!(uploads, before + 1, "expected one upload across 65 frames");
                request.view = fit;
                for (name, view) in [
                    ("fit", fit.pixmap_transform(0., ppp)),
                    ("shift", fit.pixmap_transform(0., ppp).post_translate(4., -6.)),
                    ("zoom", fit.pixmap_transform(0., ppp).post_scale(1.19, 1.19)),
                ] {
                    let rendered = pixels(&mut gpu, &request, view, size);
                    assert_eq!(gpu.direct.as_ref().unwrap().uploads, uploads);
                    let mut reference = tiny_skia::Pixmap::new(size[0], size[1]).unwrap();
                    excalidraw_render::Renderer::default().render(
                        &scene,
                        &mut reference.as_mut(),
                        view,
                        &request.options,
                    );
                    let mae = rendered.iter().zip(reference.data()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>()
                        as f64
                        / rendered.len() as f64
                        / 255.;
                    println!("{fixture} {ppp}x {name} MAE={mae:.6}");
                    assert!(rendered.as_chunks::<4>().0.iter().any(|p| p != &rendered[..4]) && mae < 0.01);
                    if let Some(dir) = std::env::var_os("LWX_CAPTURE") {
                        let mut pix = tiny_skia::Pixmap::new(size[0], size[1]).unwrap();
                        pix.data_mut().copy_from_slice(&rendered);
                        pix.save_png(std::path::Path::new(&dir).join(format!("{fixture}-{ppp}x-{name}.png"))).unwrap();
                    }
                }
                request.view.zoom_about(pos2(720., 450.), 1.6);
                let start = Instant::now();
                let _texture = gpu.draw(&request, request.view.pixmap_transform(0., ppp), size).unwrap().unwrap();
                let ms = start.elapsed().as_secs_f32() * 1000.;
                assert_eq!(gpu.direct.as_ref().unwrap().uploads, uploads + 1);
                println!("{fixture} {ppp}x direct rebuild at 160%={ms:.3} ms cached={bytes} bytes");
            }
            if retain {
                let bytes = gpu.cached.as_ref().expect("expected cached geometry").bytes();
                // Read back the same camera through both paths, outside the timing loop.
                let view = request.view.pixmap_transform(0., ppp).post_translate(2., -3.);
                let cached = pixels(&mut gpu, &request, view, size);
                let a = gpu.cached.as_ref().unwrap().scene.encoding();
                let fresh = encode(&request, view, size[0], size[1], view).unwrap();
                let b = fresh.encoding();
                assert!(
                    a.transforms == b.transforms
                        && a.path_data == b.path_data
                        && a.draw_data == b.draw_data
                        && a.path_tags == b.path_tags
                        && a.draw_tags == b.draw_tags
                        && a.styles == b.styles,
                    "cached Vello streams differ from fresh encoding"
                );
                gpu.retain = false;
                let direct = pixels(&mut gpu, &request, view, size);
                let repeat = pixels(&mut gpu, &request, view, size);
                assert!(cached.as_chunks::<4>().0.iter().any(|p| p != &cached[..4]));
                let diff = |other: &[u8]| {
                    direct.iter().zip(other).fold((0usize, 0u8), |(count, max), (a, b)| {
                        (count + usize::from(a != b), max.max(a.abs_diff(*b)))
                    })
                };
                let (count, max) = diff(&cached);
                println!("changed channels, max delta: cached={count},{max} repeat={:?}", diff(&repeat));
                assert!(max <= 1 && count <= cached.len() / 1000, "{fixture} {ppp}x differs from uncached Vello");
                gpu.retain = true;
                request.view = fit;
                request.view.zoom_about(pos2(720., 450.), 1.6);
                gpu.cached = None;
                let start = Instant::now();
                let _texture = gpu.draw(&request, request.view.pixmap_transform(0., ppp), size).unwrap().unwrap();
                println!(
                    "{fixture} {ppp}x forced rebuild at 160%={:.3} ms cached={bytes} bytes",
                    start.elapsed().as_secs_f32() * 1000.
                );
            }
        }
    }
    if direct {
        check_edit(&mut gpu);
    }
}

// Exercise a real revision with a moved element between two unchanged ones.
fn check_edit(gpu: &mut Drawer) {
    use excalidraw_edit::{Document, Modifiers, Point};
    let mut doc = Document::load_str(r##"{"type":"excalidraw","version":2,"elements":[
        {"id":"a","type":"rectangle","x":5,"y":5,"width":30,"height":20,"seed":1},
        {"id":"b","type":"rectangle","x":50,"y":10,"width":40,"height":30,"fillStyle":"solid","backgroundColor":"#ffcc00","seed":2},
        {"id":"c","type":"ellipse","x":130,"y":5,"width":30,"height":20,"seed":3}
    ]}"##).unwrap();
    let mut request = Request {
        scene: doc.snapshot(),
        scene_id: 1 << 32,
        view: View::default(),
        canvas: vec2(192., 128.),
        margin: 0.,
        ppp: 1.,
        settled: true,
        options: Default::default(),
        fresh: true,
    };
    let view = Transform::identity();
    let size = [192, 128];
    let initial = pixels(gpu, &request, view, size);
    let uploads = gpu.direct.as_ref().unwrap().uploads;
    doc.set_selection(&["b".to_string()]);
    let g = doc.begin_move(Point::new(55., 15.), 1.).unwrap();
    doc.move_selection(&g, Point::new(75., 55.), Modifiers::default());
    doc.finish_move(g);
    request.scene = doc.snapshot();
    request.scene_id |= doc.revision();
    request.settled = false;
    assert!(gpu.draw(&request, view, size).unwrap().is_none());
    request.settled = true;
    let moved = pixels(gpu, &request, view, size);
    assert!(moved != initial);
    let d = gpu.direct.as_ref().unwrap();
    assert_eq!(d.uploads, uploads);
    assert_eq!(d.patched, 1);
    gpu.release_resources();
    assert!(moved == pixels(gpu, &request, view, size), "incremental move differs from full rebuild");
    request.options.theme = excalidraw_render::Theme::Dark;
    let dark = pixels(gpu, &request, view, size);
    assert!(dark != moved);
    gpu.release_resources();
    assert!(dark == pixels(gpu, &request, view, size));
    println!("Verified one-item move, CPU drag fallback, idle rebuild and dark theme");
}

fn pixels(gpu: &mut Drawer, request: &Request, view: Transform, size: [u32; 2]) -> Vec<u8> {
    let texture = gpu.draw(request, view, size).unwrap().unwrap();
    let stride = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(stride * size[1]),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.texture().as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { bytes_per_row: Some(stride), ..Default::default() },
        },
        texture.texture().size(),
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    buffer
        .slice(..)
        .get_mapped_range()
        .chunks_exact(stride as usize)
        .flat_map(|row| &row[..size[0] as usize * 4])
        .copied()
        .collect()
}
