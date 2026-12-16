use std::time::Instant;

use rune::{
    Env, Runtime,
    compose::{Compositor, Frame},
    render::{
        Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer,
        cpu_boot::{CpuPainter, Scene, Target},
        write_png,
    },
    wgpu,
};

use super::{SIZE, State, project::Projector, view};

enum Canvas<'a> {
    Cpu { painter: Box<CpuPainter>, pixels: Vec<u8> },
    Gpu { projector: Box<Projector>, gpu: &'a Gpu, renderer: &'a mut Renderer, target: Offscreen },
}

fn project(projector: &mut Projector, gpu: &Gpu, renderer: &mut Renderer, target: &Offscreen, rt: &mut Runtime<State>) {
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    projector.render(&mut Frame {
        device: &gpu.device,
        queue: &gpu.queue,
        encoder: &mut encoder,
        target: &target.view,
        format: target.format(),
        size: (target.width, target.height),
        dt: 1. / 60.,
        update_ms: 0.,
        rt,
        ui: renderer,
    });
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    if let Some(e) = rune::task::block_on(scope.pop()) {
        panic!("{e}");
    }
}

impl Canvas<'_> {
    fn draw(&mut self, rt: &mut Runtime<State>, size: (u32, u32)) -> Result<(), String> {
        match self {
            Self::Cpu { painter, pixels } => {
                let scene = Scene::new(rt.instances(), &rt.text.atlas, &rt.images, size, rt.clear_color())
                    .srgb_blend(rt.srgb_blend());
                // Force a complete redraw, just as the editor worker does with fresh=true.
                painter.forget();
                painter
                    .paint(&scene, &mut Target::new(pixels, size.0, size.1))
                    .map_err(|reason| format!("Rune CPU needs a GPU: {reason:?}"))?;
            }
            Self::Gpu { projector, gpu, renderer, target } => {
                project(projector, gpu, renderer, target, rt);
                gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            }
        }
        Ok(())
    }

    fn capture(mut self, rt: &mut Runtime<State>, size: (u32, u32)) -> Result<Vec<u8>, String> {
        if matches!(self, Self::Cpu { .. }) {
            self.draw(rt, size)?;
        }
        match self {
            Self::Cpu { mut pixels, .. } => {
                // Rune's CPU target is BGRA. PNG expects RGBA.
                for p in pixels.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                Ok(pixels)
            }
            Self::Gpu { mut projector, gpu, renderer, target } => {
                let capture = target.with_readback(&gpu.device);
                project(&mut projector, gpu, renderer, &capture, rt);
                Ok(capture.read(&gpu.device))
            }
        }
    }
}

pub fn run(cpu_only: bool) -> Result<(), String> {
    let label = if cpu_only { "RuneCPU" } else { "RuneGPU" };
    let mut hardware = (!cpu_only).then(|| {
        // Headless runs bypass the application compositor builder's compiler setup.
        #[cfg(target_os = "macos")]
        wgpu::register_metal_wgsl_compiler();
        let gpu = Gpu::headless();
        let info = gpu.adapter.get_info();
        println!("{} {:?} {} {}", info.name, info.backend, info.driver, info.driver_info);
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        let renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        (gpu, renderer)
    });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for fixture in ["diagram", "shapes", "text", "freedraw"] {
        for scale in [1., 2.] {
            let mut state = State::open(root.join(format!("tests/fixtures/synthetic/{fixture}.excalidraw")))?;
            state.project = !cpu_only;
            let mut rt = Runtime::new(state, view, SIZE, Env::new(false, scale));
            rt.set_srgb_blend(hardware.as_ref().is_none_or(|(_, renderer)| renderer.srgb_blend()));
            let (width, height) = ((SIZE.0 * scale) as u32, (SIZE.1 * scale) as u32);
            let mut times = Vec::new();
            let mut prepare = Vec::new();
            let mut paint = Vec::new();
            let mut progress = Instant::now();
            let mut canvas = if let Some((gpu, renderer)) = &mut hardware {
                // Keep staging copies and PNG encoding out of the timing loop.
                let target = Offscreen::from_texture(Offscreen::new(&gpu.device, width, height).into_texture());
                Canvas::Gpu { projector: Default::default(), gpu, renderer, target }
            } else {
                // Match Rune's desktop painter_threads limit.
                let threads = std::thread::available_parallelism().map_or(4, usize::from).min(12);
                Canvas::Cpu {
                    painter: Box::new(CpuPainter::new(threads)),
                    pixels: vec![0; (width * height * 4) as usize],
                }
            };
            let mut rebuild = 0.;
            for i in 0..66 {
                rt.state.fit();
                // The last frame deliberately crosses the geometry cache boundary.
                let factor = if i == 65 { 1.6 } else { 1. + (i % 20) as f32 * 0.01 };
                rt.state.zoom *= factor;
                for (p, c) in rt.state.pan.iter_mut().zip([SIZE.0 / 2., SIZE.1 / 2.]) {
                    *p = c + (*p - c) * factor;
                }
                let start = Instant::now();
                rt.invalidate();
                rt.frame(1. / 60.);
                let prepared = start.elapsed().as_secs_f32() * 1000.;
                canvas.draw(&mut rt, (width, height))?;
                let ms = start.elapsed().as_secs_f32() * 1000.;
                if i == 65 {
                    rebuild = ms;
                } else if i >= 5 {
                    times.push(ms);
                    prepare.push(prepared);
                    paint.push(ms - prepared);
                }
                if progress.elapsed().as_secs() >= 10 {
                    eprintln!("{fixture} {scale}x frame {} / 66", i + 1);
                    progress = Instant::now();
                }
            }
            times.sort_by(f32::total_cmp);
            println!("{fixture} {scale}x {label} median={:.3} p95={:.3} ms", (times[29] + times[30]) / 2., times[56]);

            prepare.sort_by(f32::total_cmp);
            paint.sort_by(f32::total_cmp);
            println!(
                "  median prepare={:.3} paint={:.3} ms",
                (prepare[29] + prepare[30]) / 2.,
                (paint[29] + paint[30]) / 2.
            );
            rt.state.fit();
            rt.invalidate();
            rt.frame(1. / 60.);
            println!("  160% zoom with geometry rebuild={rebuild:.3} ms");
            let pixels = canvas.capture(&mut rt, (width, height))?;
            assert!(pixels.chunks_exact(4).any(|p| p != &pixels[..4]), "blank render");
            let out = root.join(format!("out/rune/{fixture}-{scale}x.png"));
            if cpu_only {
                write_png(&out.with_extension("rune-cpu.png"), width, height, &pixels).map_err(|e| e.to_string())?;
                continue;
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_canvas_paints_vectors_without_a_gpu() {
        let state = State::open("../../tests/fixtures/synthetic/shapes.excalidraw".into()).unwrap();
        let mut rt = Runtime::new(state, view, SIZE, Env::new(false, 1.));
        rt.set_srgb_blend(true);
        rt.frame(0.);
        let size = (SIZE.0 as u32, SIZE.1 as u32);
        let canvas =
            Canvas::Cpu { painter: Box::new(CpuPainter::new(2)), pixels: vec![0; (size.0 * size.1 * 4) as usize] };
        let pixels = canvas.capture(&mut rt, size).unwrap();
        assert!(pixels.chunks_exact(4).any(|p| p != &pixels[..4]));
    }
}
