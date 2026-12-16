//! Vector canvas rendering into a texture egui can sample on the same wgpu device.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{TextureId, mutex::RwLock};
use excalidraw_render::color::Rgba;
use tiny_skia::{FillRule, PathSegment, Transform};
use vello::kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Stroke};
use vello::peniko::{Color, Fill};

use crate::render::Request;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const USAGE: wgpu::TextureUsages = wgpu::TextureUsages::STORAGE_BINDING.union(wgpu::TextureUsages::TEXTURE_BINDING);

pub fn enabled(state: &egui_wgpu::RenderState) -> bool {
    if std::env::var_os("LWX_GPU_CANVAS").as_deref() != Some("1".as_ref()) {
        return false;
    }
    let adapter = &state.adapter;
    let supported = adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
        && adapter.get_texture_format_features(FORMAT).allowed_usages.contains(USAGE);
    if !supported {
        eprintln!("GPU canvas unavailable on this adapter; using CPU canvas");
    }
    supported
}

/// The draw worker owns the GPU pipelines and shares egui's device and submission queue.
pub struct Drawer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Option<vello::Renderer>,
}

impl Drawer {
    pub fn new(state: &egui_wgpu::RenderState) -> Self {
        Self { device: state.device.clone(), queue: state.queue.clone(), renderer: None }
    }

    pub fn has_resources(&self) -> bool {
        self.renderer.is_some()
    }

    /// Vello keeps its scratch buffers with the pipelines. The displayed texture has its own
    /// lifetime, so a resting canvas can hand that scratch memory back.
    pub fn release_resources(&mut self) {
        self.renderer = None;
        let _ = self.device.poll(wgpu::PollType::Poll);
    }

    pub fn draw(
        &mut self,
        request: &Request,
        view: Transform,
        [width, height]: [u32; 2],
    ) -> Result<Option<wgpu::TextureView>, String> {
        let Some((scene, background)) = encode(request, view, width, height) else { return Ok(None) };

        // Scope the GPU operations so an unsupported pipeline or failed allocation can use the
        // CPU renderer. wgpu native resolves these error scopes synchronously.
        let device = &self.device;
        for filter in [wgpu::ErrorFilter::Internal, wgpu::ErrorFilter::OutOfMemory, wgpu::ErrorFilter::Validation] {
            device.push_error_scope(filter);
        }
        // A failed backend is discarded by the worker. Leave its error scopes balanced even if
        // Vello or the driver wrapper panics on an invalid GPU resource.
        let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.render(&scene, background, width, height).map(|view| (view, self.queue.submit([])))
        }));
        let mut error = None;
        for _ in 0..3 {
            error = error.or(vello::util::block_on_wgpu(&self.device, self.device.pop_error_scope()));
        }
        if let Some(error) = error {
            return Err(error.to_string());
        }
        let (texture, submission) = output.map_err(|_| "Vello or wgpu panicked")??;
        // Keep the amount of queued rendering bounded and include GPU execution in frame timings.
        self.device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(Duration::from_secs(2)) })
            .map_err(|error| error.to_string())?;
        Ok(Some(texture))
    }

    fn render(
        &mut self,
        scene: &vello::Scene,
        background: tiny_skia::Color,
        width: u32,
        height: u32,
    ) -> Result<wgpu::TextureView, String> {
        if self.renderer.is_none() {
            let options =
                vello::RendererOptions { antialiasing_support: vello::AaSupport::area_only(), ..Default::default() };
            self.renderer = Some(vello::Renderer::new(&self.device, options).map_err(|error| error.to_string())?);
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("GPU canvas"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: USAGE,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let params = vello::RenderParams {
            base_color: Color::new([background.red(), background.green(), background.blue(), background.alpha()]),
            width,
            height,
            antialiasing_method: vello::AaConfig::Area,
        };
        self.renderer
            .as_mut()
            .unwrap()
            .render_to_texture(&self.device, &self.queue, scene, &view, &params)
            .map_err(|error| error.to_string())?;
        Ok(view)
    }
}

/// Releases the renderer's bind group when the presentation texture is replaced or dropped.
pub struct Texture {
    pub id: TextureId,
    renderer: Arc<RwLock<egui_wgpu::Renderer>>,
}

impl Texture {
    pub fn new(state: &egui_wgpu::RenderState, view: &wgpu::TextureView) -> Self {
        let id = state.renderer.write().register_native_texture(&state.device, view, wgpu::FilterMode::Linear);
        Self { id, renderer: state.renderer.clone() }
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        self.renderer.write().free_texture(&self.id);
    }
}

fn encode(request: &Request, view: Transform, width: u32, height: u32) -> Option<(vello::Scene, tiny_skia::Color)> {
    // During drags the CPU's small patches are cheaper than drawing the whole GPU texture.
    let theme = request.options.theme;
    let background = request.scene.canvas_background(theme);
    if !request.settled || request.options.grid.is_some() || background.alpha() != 1.0 {
        return None;
    }
    let items = || request.scene.visible_canvas_items(view, width, height);
    if items().any(|item| item.image.is_some()) {
        return None;
    }
    let mut scene = vello::Scene::new();
    for item in items() {
        let transform = affine(view.pre_concat(item.transform));
        if let Some(clip) = item.clip {
            scene.push_clip_layer(Fill::NonZero, affine(view), &rect(clip));
        }
        if let Some(hole) = item.knockout {
            // Match the CPU mask: a hole in a large rectangle in the arrow's local coordinates.
            let mut path = BezPath::new();
            path.extend(vello::kurbo::Shape::path_elements(&Rect::new(-1.0e5, -1.0e5, 1.0e5, 1.0e5), 0.0));
            path.extend(vello::kurbo::Shape::path_elements(&rect(hole), 0.0));
            scene.push_clip_layer(Fill::EvenOdd, transform, &path);
        }
        for styled in item.paths.iter() {
            let path = path(&styled.path);
            if let Some((color, rule)) = styled.fill {
                let fill = match rule {
                    FillRule::Winding => Fill::NonZero,
                    FillRule::EvenOdd => Fill::EvenOdd,
                };
                scene.fill(fill, transform, brush(theme.canvas(color), item.opacity), None, &path);
            }
            if let Some(stroke) = &styled.stroke {
                let mut style = Stroke::new(f64::from(stroke.width)).with_caps(Cap::Round).with_join(Join::Round);
                if let Some(dash) = &stroke.dash {
                    style = style.with_dashes(0.0, dash.iter().copied().map(f64::from));
                }
                scene.stroke(&style, transform, brush(theme.canvas(stroke.color), item.opacity), None, &path);
            }
        }
        if item.knockout.is_some() {
            scene.pop_layer();
        }
        if item.clip.is_some() {
            scene.pop_layer();
        }
    }
    Some((scene, background))
}

fn affine(t: Transform) -> Affine {
    Affine::new([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from))
}

fn rect(r: tiny_skia::Rect) -> Rect {
    let [x0, y0, x1, y1] = [r.left(), r.top(), r.right(), r.bottom()].map(f64::from);
    Rect::new(x0, y0, x1, y1)
}

fn brush(Rgba { r, g, b, a }: Rgba, opacity: f32) -> Color {
    Color::from_rgba8(r, g, b, a).multiply_alpha(opacity)
}

fn path(path: &tiny_skia::Path) -> BezPath {
    let point = |p: tiny_skia::Point| Point::new(f64::from(p.x), f64::from(p.y));
    let mut out = BezPath::new();
    for verb in path.segments() {
        match verb {
            PathSegment::MoveTo(p) => out.move_to(point(p)),
            PathSegment::LineTo(p) => out.line_to(point(p)),
            PathSegment::QuadTo(p, q) => out.quad_to(point(p), point(q)),
            PathSegment::CubicTo(p, q, r) => out.curve_to(point(p), point(q), point(r)),
            PathSegment::Close => out.close_path(),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_settled_vectors_and_falls_back_for_cpu_canvas_features() {
        let mut request = Request {
            scene: Arc::new(
                excalidraw_render::load_str(
                    r#"{"elements":[
                {"type":"rectangle","id":"vector","x":0,"y":0,"width":20,"height":20},
                {"type":"image","id":"raster","x":100,"y":0,"width":20,"height":20}
            ]}"#,
                )
                .unwrap(),
            ),
            scene_id: 0,
            view: crate::view::View::default(),
            canvas: eframe::egui::vec2(64.0, 64.0),
            margin: 0.0,
            ppp: 1.0,
            settled: true,
            options: excalidraw_render::CanvasOptions::default(),
            fresh: true,
        };
        assert!(encode(&request, Transform::identity(), 64, 64).is_some());
        assert!(encode(&request, Transform::identity(), 128, 64).is_none());
        request.settled = false;
        assert!(encode(&request, Transform::identity(), 64, 64).is_none());
        request.settled = true;
        request.options.grid = Some(excalidraw_render::Grid { size: 20.0, step: 5, zoom: 1.0 });
        assert!(encode(&request, Transform::identity(), 64, 64).is_none());
    }
}

#[cfg(test)]
mod benchmark;
