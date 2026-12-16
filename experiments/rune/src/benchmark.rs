use std::time::Instant;

use rune::{
    Env, Runtime,
    render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png},
    wgpu,
};

use super::{SIZE, State, view};

pub fn run() -> Result<(), String> {
    let gpu = Gpu::headless();
    let info = gpu.adapter.get_info();
    println!("{} {:?} {} {}", info.name, info.backend, info.driver, info.driver_info);
    assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
    let device = &gpu.device;
    let mut renderer = Renderer::new(device, OFFSCREEN_FORMAT);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for fixture in ["diagram", "shapes", "text", "freedraw"] {
        for scale in [1., 2.] {
            let state = State::open(root.join(format!("tests/fixtures/synthetic/{fixture}.excalidraw")))?;
            let mut rt = Runtime::new(state, view, SIZE, Env::new(false, scale));
            rt.set_srgb_blend(renderer.srgb_blend());
            let (width, height) = ((SIZE.0 * scale) as u32, (SIZE.1 * scale) as u32);
            let mut times = Vec::new();
            let mut prepare = Vec::new();
            let mut submit = Vec::new();
            let mut progress = Instant::now();
            // Keep staging copies and PNG encoding out of the timing loop.
            let target = Offscreen::from_texture(Offscreen::new(device, width, height).into_texture());
            for i in 0..65 {
                rt.state.fit();
                let factor = 1. + (i % 20) as f32 * 0.01;
                rt.state.zoom *= factor;
                for (p, c) in rt.state.pan.iter_mut().zip([SIZE.0 / 2., SIZE.1 / 2.]) {
                    *p = c + (*p - c) * factor;
                }
                let start = Instant::now();
                rt.invalidate();
                rt.frame(1. / 60.);
                let prepared = start.elapsed().as_secs_f32() * 1000.;
                renderer.render_runtime_to_offscreen(device, &gpu.queue, &target, &mut rt);
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let ms = start.elapsed().as_secs_f32() * 1000.;
                if i >= 5 {
                    times.push(ms);
                    prepare.push(prepared);
                    submit.push(ms - prepared);
                }
                if progress.elapsed().as_secs() >= 10 {
                    eprintln!("{fixture} {scale}x frame {} / 65", i + 1);
                    progress = Instant::now();
                }
            }
            times.sort_by(f32::total_cmp);
            println!("{fixture} {scale}x Rune median={:.3} p95={:.3} ms", (times[29] + times[30]) / 2., times[56]);

            prepare.sort_by(f32::total_cmp);
            submit.sort_by(f32::total_cmp);
            println!(
                "  median prepare={:.3} submit+wait={:.3} ms",
                (prepare[29] + prepare[30]) / 2.,
                (submit[29] + submit[30]) / 2.
            );
            rt.state.fit();
            rt.invalidate();
            rt.frame(1. / 60.);
            let capture = target.with_readback(device);
            renderer.render_runtime_to_offscreen(device, &gpu.queue, &capture, &mut rt);
            let pixels = capture.read(device);
            assert!(pixels.chunks_exact(4).any(|p| p != &pixels[..4]), "blank render");
            let out = root.join(format!("out/rune/{fixture}-{scale}x.png"));
            write_png(&out, width, height, &pixels).map_err(|e| e.to_string())?;
            let mut cpu = excalidraw_render::Renderer::new();
            let mut pixmap = excalidraw_render::tiny_skia::Pixmap::new(width, height).unwrap();
            cpu.render(
                &rt.state.scene,
                &mut pixmap.as_mut(),
                rt.state.transform().post_scale(scale, scale),
                &Default::default(),
            );
            pixmap.save_png(out.with_extension("cpu.png")).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
