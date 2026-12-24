//! What is behind the words. On a slow graphics card it is drawn smaller and
//! then enlarged, while the words stay as sharp as ever.

use super::gpu::Canvas;

pub struct Backdrop {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    small: Option<Small>,
}

struct Small {
    size: [f32; 2],
    view: wgpu::TextureView,
    bindings: wgpu::BindGroup,
}

impl Backdrop {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("../../shaders/enlarge.wgsl"));
        Self {
            pipeline: device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("enlarge"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            format,
            small: None,
        }
    }

    /// The size it is drawn at, in pixels.
    pub fn size(canvas: &Canvas) -> [f32; 2] {
        canvas
            .size
            .map(|side| (side * canvas.detail).round().max(1.0))
    }

    /// Draws over the whole canvas. `draw` has to fill a picture of `size`.
    pub fn draw(
        &mut self,
        canvas: &Canvas,
        label: &str,
        background: [f32; 3],
        draw: impl FnOnce(&mut wgpu::RenderPass),
    ) {
        let size = Self::size(canvas);
        if size == canvas.size {
            self.small = None;
            canvas.pass(label, Some(background), draw);
            return;
        }
        if self.small.as_ref().is_none_or(|small| small.size != size) {
            self.small = Some(self.make(canvas.device, size));
        }
        let small = self.small.as_ref().expect("just made");
        let picture = Canvas {
            view: &small.view,
            size,
            ..*canvas
        };
        picture.pass(label, Some(background), draw);
        canvas.pass("enlarge", Some(background), |pass| {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &small.bindings, &[]);
            pass.draw(0..3, 0..1);
        });
    }

    fn make(&self, device: &wgpu::Device, size: [f32; 2]) -> Small {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("small backdrop"),
            size: wgpu::Extent3d {
                width: size[0] as u32,
                height: size[1] as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("enlarge"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Small {
            size,
            view,
            bindings,
        }
    }
}
