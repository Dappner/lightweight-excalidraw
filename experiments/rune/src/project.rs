//! Retain Rune's vector instances on the GPU. Only the camera changes during ordinary zooms and pans.
use super::State;
use rune::{
    compose::{Compositor, DeviceKey, Frame},
    render::{Instance, KIND_RECT, KIND_SEGMENT, KIND_TRIANGLE},
    wgpu::*,
};

#[derive(Default)]
pub struct Projector(Option<Resources>);

struct Resources {
    key: DeviceKey,
    format: TextureFormat,
    pipeline: RenderPipeline,
    camera: Buffer,
    bind: BindGroup,
    vertices: Option<Buffer>,
    stamp: (u64, f32),
    count: u32,
}

impl Resources {
    fn new(f: &Frame<'_, State>) -> Self {
        #[cfg(target_os = "linux")]
        let shader = {
            let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/canvas.spv"));
            let words: Vec<_> = bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
            f.device.create_shader_spv(&words)
        };
        #[cfg(not(target_os = "linux"))]
        let shader = f.device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Canvas projection"),
            source: ShaderSource::Wgsl(include_str!("canvas.wgsl").into()),
        });
        let attributes = [
            std::mem::offset_of!(Instance, rect),
            std::mem::offset_of!(Instance, radii),
            std::mem::offset_of!(Instance, fill),
            std::mem::offset_of!(Instance, params),
            std::mem::offset_of!(Instance, uv),
        ];
        let attributes: [VertexAttribute; 5] = std::array::from_fn(|i| VertexAttribute {
            format: VertexFormat::Float32x4,
            offset: attributes[i] as u64,
            shader_location: i as u32,
        });
        let group = f.device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = f.device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&group)],
            immediate_size: 0,
        });
        let pipeline = f.device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Rune vector canvas"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
                    step_mode: VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleStrip, ..Default::default() },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: f.format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multisample: Default::default(),
            depth_stencil: None,
            multiview_mask: None,
            cache: None,
        });
        let camera = f.device.create_buffer(&BufferDescriptor {
            label: Some("Camera"),
            size: 32,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = f.device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &group,
            entries: &[BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        Self { key: f.device_key(), format: f.format, pipeline, camera, bind, vertices: None, stamp: (0, 0.), count: 0 }
    }
}

impl Compositor<State> for Projector {
    fn release_gpu(&mut self) {
        self.0 = None;
    }
    fn render(&mut self, f: &mut Frame<'_, State>) {
        if self.0.as_ref().is_none_or(|r| r.key != f.device_key() || r.format != f.format) {
            self.0 = Some(Resources::new(f));
        }
        let r = self.0.as_mut().unwrap();
        let state = &f.rt.state;
        let cache = state.cache.borrow();
        let g = cache.as_ref().expect("canvas view");
        let scale = f.rt.input_scale();
        if r.stamp != (g.generation, scale) {
            let instances = f.rt.instances();
            assert!(instances.iter().all(|i| matches!(i.params[1], KIND_RECT | KIND_SEGMENT | KIND_TRIANGLE)));
            let bytes = bytemuck::cast_slice(instances);
            if !bytes.is_empty() {
                if r.vertices.as_ref().is_none_or(|v| v.size() < bytes.len() as u64) {
                    r.vertices = Some(f.device.create_buffer(&BufferDescriptor {
                        label: Some("Canvas geometry"),
                        size: bytes.len() as u64,
                        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                }
                f.queue.write_buffer(r.vertices.as_ref().unwrap(), 0, bytes);
            }
            r.count = instances.len() as u32;
            r.stamp = (g.generation, scale);
        }
        let [k, x, y] = g.camera(state);
        let uniform = [k, x * scale, y * scale, 0., f.size.0 as f32, f.size.1 as f32, KIND_RECT, KIND_SEGMENT];
        f.queue.write_buffer(&r.camera, 0, bytemuck::cast_slice(&uniform));
        let [red, green, blue, alpha] =
            if f.srgb_blend() { g.background.premul_srgb(1.) } else { g.background.premul(1.) };
        let clear = Color { r: red as f64, g: green as f64, b: blue as f64, a: alpha as f64 };
        let mut pass = f.encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: Operations { load: LoadOp::Clear(clear), store: StoreOp::Store },
            })],
            ..Default::default()
        });
        if r.count > 0 {
            pass.set_pipeline(&r.pipeline);
            pass.set_bind_group(0, &r.bind, &[]);
            pass.set_vertex_buffer(0, r.vertices.as_ref().unwrap().slice(..));
            pass.draw(0..4, 0..r.count);
        }
    }
}
