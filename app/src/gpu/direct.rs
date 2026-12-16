//! Experimental direct wgpu renderer. Keep only the uploaded mesh and a private
//! multisample attachment. The resolved texture belongs to the presentation queue.
use super::{FORMAT, Request, Rgba, Transform};
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
    math::{Point, point},
    path::Path,
};
use tiny_skia::PathSegment;
use wgpu::{self as w, util::DeviceExt};

const SAMPLES: u32 = 4;
const MAX_MESH: usize = 16 * 1024 * 1024;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    color: [u8; 4],
    hole: [f32; 2],
}

fn path(src: &tiny_skia::Path) -> Path {
    let mut dst = Path::builder();
    let mut open = false;
    let p = |v: tiny_skia::Point| point(v.x, v.y);
    for s in src.segments() {
        match s {
            PathSegment::MoveTo(a) => {
                if open {
                    dst.end(false);
                }
                dst.begin(p(a));
                open = true;
            }
            PathSegment::LineTo(a) => {
                dst.line_to(p(a));
            }
            PathSegment::QuadTo(a, b) => {
                dst.quadratic_bezier_to(p(a), p(b));
            }
            PathSegment::CubicTo(a, b, c) => {
                dst.cubic_bezier_to(p(a), p(b), p(c));
            }
            PathSegment::Close => {
                dst.end(true);
                open = false;
            }
        }
    }
    if open {
        dst.end(false);
    }
    dst.build()
}

#[derive(Clone, Copy)]
struct Region {
    id: u64,
    theme: excalidraw_render::Theme,
    hooks: bool,
    view: Transform,
    size: [u32; 2],
}

impl Region {
    fn new(req: &Request, view: Transform, size: [u32; 2]) -> Self {
        Self { id: req.scene_id, theme: req.options.theme, hooks: excalidraw_render::ellipse_hooks(), view, size }
    }

    fn covers(&self, next: Self) -> bool {
        let k = next.view.sx / self.view.sx;
        let x = next.view.tx - self.view.tx * k;
        let y = next.view.ty - self.view.ty * k;
        let [w, h] = self.size.map(|n| n as f32 * k);
        self.id == next.id
            && self.theme == next.theme
            && self.hooks == next.hooks
            && (0.67..=1.5).contains(&k)
            && x <= 0.5 * w
            && y <= 0.5 * h
            && x + 1.5 * w >= next.size[0] as f32
            && y + 1.5 * h >= next.size[1] as f32
    }

    fn triangles(&self, req: &Request) -> Option<VertexBuffers<Vertex, u32>> {
        let [w, h] = self.size;
        let padded = self.view.post_translate(w as f32 * 0.5, h as f32 * 0.5);
        let mut mesh = VertexBuffers::new();
        let mut fills = FillTessellator::new();
        let mut strokes = StrokeTessellator::new();
        let scale = self.view.sx;
        let tolerance = 0.15 / scale;
        for item in req.scene.visible_canvas_items(padded, 2 * w, 2 * h) {
            if item.image.is_some() || item.clip.is_some() {
                return None;
            }
            let vertex = |p: Point, color: Rgba| {
                let mut q = tiny_skia::Point::from_xy(p.x, p.y);
                item.transform.map_point(&mut q);
                let hole = item.knockout.map_or([2., 2.], |r| {
                    [(p.x - r.left()) * 2. / r.width() - 1., (p.y - r.top()) * 2. / r.height() - 1.]
                });
                let Rgba { r, g, b, a } = self.theme.canvas(color);
                Vertex { pos: [q.x, q.y], color: [r, g, b, (a as f32 * item.opacity).round() as u8], hole }
            };
            for style in item.paths.iter() {
                let base = path(&style.path);
                if let Some((color, rule)) = style.fill {
                    let rule = match rule {
                        tiny_skia::FillRule::Winding => FillRule::NonZero,
                        tiny_skia::FillRule::EvenOdd => FillRule::EvenOdd,
                    };
                    fills
                        .tessellate_path(
                            &base,
                            &FillOptions::default().with_fill_rule(rule).with_tolerance(tolerance),
                            &mut BuffersBuilder::new(&mut mesh, |v: FillVertex| vertex(v.position(), color)),
                        )
                        .ok()?;
                }
                if let Some(stroke) = &style.stroke {
                    let dashed;
                    let line = if let Some(dash) = &stroke.dash {
                        dashed = path(&style.path.dash(&tiny_skia::StrokeDash::new(dash.clone(), 0.)?, scale)?);
                        &dashed
                    } else {
                        &base
                    };
                    let options = StrokeOptions::default()
                        .with_line_width(stroke.width)
                        .with_line_cap(LineCap::Round)
                        .with_line_join(LineJoin::Round)
                        .with_tolerance(tolerance);
                    strokes
                        .tessellate_path(
                            line,
                            &options,
                            &mut BuffersBuilder::new(&mut mesh, |v: StrokeVertex| vertex(v.position(), stroke.color)),
                        )
                        .ok()?;
                }
                if mesh.vertices.len() * size_of::<Vertex>() + mesh.indices.len() * 4 > MAX_MESH {
                    return None;
                }
            }
        }
        Some(mesh)
    }
}

struct Mesh {
    region: Region,
    vertices: w::Buffer,
    indices: w::Buffer,
    count: u32,
}

struct Pipeline {
    pipeline: w::RenderPipeline,
    camera: w::Buffer,
    bind: w::BindGroup,
}

impl Pipeline {
    fn new(device: &w::Device) -> Self {
        let shader = device.create_shader_module(w::include_wgsl!("direct.wgsl"));
        let pipeline = device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("Direct canvas"),
            layout: None,
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[w::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: w::VertexStepMode::Vertex,
                    attributes: &w::vertex_attr_array![0=>Float32x2,1=>Unorm8x4,2=>Float32x2],
                }],
            },
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(w::ColorTargetState {
                    format: FORMAT,
                    blend: Some(w::BlendState::ALPHA_BLENDING),
                    write_mask: w::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: w::MultisampleState { count: SAMPLES, ..Default::default() },
            multiview: None,
            cache: None,
        });
        let camera = device.create_buffer(&w::BufferDescriptor {
            label: Some("Camera"),
            size: 16,
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[w::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        Self { pipeline, camera, bind }
    }
}

#[derive(Default)]
pub(super) struct Canvas {
    pipeline: Option<Pipeline>,
    mesh: Option<Mesh>,
    samples: Option<w::TextureView>,
    #[cfg(test)]
    pub uploads: usize,
}

impl Canvas {
    pub fn active(&self) -> bool {
        self.pipeline.is_some()
    }

    #[cfg(test)]
    pub fn bytes(&self) -> u64 {
        self.mesh.as_ref().map_or(0, |m| m.vertices.size() + m.indices.size())
    }

    pub fn draw(
        &mut self,
        device: &w::Device,
        queue: &w::Queue,
        req: &Request,
        view: Transform,
        size: [u32; 2],
        bg: tiny_skia::Color,
    ) -> Option<(w::TextureView, w::SubmissionIndex)> {
        let [width, height] = size;
        // Limit the reusable MSAA surface to 128 MiB, including the app's pan margins.
        if u64::from(width) * u64::from(height) * u64::from(SAMPLES) * 4 > 128 * 1024 * 1024 {
            return None;
        }
        let region = Region::new(req, view, size);
        if self.mesh.as_ref().is_none_or(|m| !m.region.covers(region)) {
            self.mesh = None;
            let data = region.triangles(req)?;
            let buffer = |contents, usage| {
                device.create_buffer_init(&w::util::BufferInitDescriptor {
                    label: Some("Canvas geometry"),
                    contents,
                    usage,
                })
            };
            self.mesh = Some(Mesh {
                region,
                vertices: buffer(bytemuck::cast_slice(&data.vertices), w::BufferUsages::VERTEX),
                indices: buffer(bytemuck::cast_slice(&data.indices), w::BufferUsages::INDEX),
                count: data.indices.len() as u32,
            });
            #[cfg(test)]
            {
                self.uploads += 1;
            }
        }
        let mesh = self.mesh.as_ref()?;
        let p = self.pipeline.get_or_insert_with(|| Pipeline::new(device));
        let x = 2. / width as f32;
        let y = -2. / height as f32;
        queue.write_buffer(
            &p.camera,
            0,
            bytemuck::cast_slice(&[view.sx * x, view.sy * y, view.tx * x - 1., view.ty * y + 1.]),
        );
        let extent = w::Extent3d { width, height, depth_or_array_layers: 1 };
        let target = |sample_count, extra| {
            device
                .create_texture(&w::TextureDescriptor {
                    label: Some("Direct canvas"),
                    size: extent,
                    mip_level_count: 1,
                    sample_count,
                    dimension: w::TextureDimension::D2,
                    format: FORMAT,
                    usage: w::TextureUsages::RENDER_ATTACHMENT | extra,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        if self.samples.as_ref().is_none_or(|s| s.texture().size() != extent) {
            self.samples = Some(target(SAMPLES, w::TextureUsages::empty()));
        }
        let mut usage = w::TextureUsages::TEXTURE_BINDING;
        if cfg!(test) {
            usage |= w::TextureUsages::COPY_SRC;
        }
        let output = target(1, usage);
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: self.samples.as_ref()?,
                    resolve_target: Some(&output),
                    depth_slice: None,
                    ops: w::Operations {
                        load: w::LoadOp::Clear(w::Color {
                            r: bg.red() as f64,
                            g: bg.green() as f64,
                            b: bg.blue() as f64,
                            a: 1.,
                        }),
                        store: w::StoreOp::Discard,
                    },
                })],
                ..Default::default()
            });
            if mesh.count > 0 {
                pass.set_pipeline(&p.pipeline);
                pass.set_bind_group(0, &p.bind, &[]);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), w::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.count, 0, 0..1);
            }
        }
        Some((output, queue.submit([encoder.finish()])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use excalidraw_render::Theme;

    #[test]
    fn region_reuse_requires_coverage_and_unchanged_geometry() {
        let base = Region { id: 7, theme: Theme::Light, hooks: false, view: Transform::identity(), size: [100, 80] };
        let camera = |k, x, y| Region { view: Transform::from_scale(k, k).post_translate(x, y), ..base };
        assert!(base.covers(camera(1.19, -10., -5.)));
        assert!(base.covers(camera(1., 50., -40.)));
        assert!(!base.covers(camera(1., -51., 0.)));
        assert!(!base.covers(camera(1., 0., 41.)));
        assert!(!base.covers(camera(1.6, 0., 0.)));
        assert!(!base.covers(Region { id: 8, ..base }));
        assert!(!base.covers(Region { theme: Theme::Dark, ..base }));
        assert!(!base.covers(Region { hooks: true, ..base }));
        assert!(!base.covers(Region { size: [151, 80], ..base }));
    }

    #[test]
    fn image_in_padded_view_falls_back_instead_of_disappearing() {
        let req = Request {
            scene: std::sync::Arc::new(
                excalidraw_render::load_str(
                    r#"{"elements":[
              {"type":"rectangle","id":"a","x":0,"y":0,"width":20,"height":20},
              {"type":"image","id":"b","x":120,"y":0,"width":20,"height":20}
            ]}"#,
                )
                .unwrap(),
            ),
            scene_id: 1,
            view: Default::default(),
            canvas: eframe::egui::vec2(100., 80.),
            margin: 0.,
            ppp: 1.,
            settled: true,
            options: Default::default(),
            fresh: true,
        };
        let region = Region::new(&req, Transform::identity(), [100, 80]);
        assert!(region.triangles(&req).is_none());
        let small = Region { size: [40, 40], ..region };
        assert!(!small.triangles(&req).unwrap().indices.is_empty());
    }
}
