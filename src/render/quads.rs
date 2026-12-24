//! Draws flat rectangles in one call.

use bytemuck::{Pod, Zeroable};

use super::gpu::Canvas;

const INITIAL_CAPACITY: u64 = 4_096;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Quad {
    /// x, y, width and height in pixels, from the top left.
    pub place: [f32; 4],
    pub colour: [f32; 4],
}

pub struct QuadRenderer {
    pipeline: wgpu::RenderPipeline,
    viewport: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    instances: wgpu::Buffer,
}

impl QuadRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("../../shaders/quads.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quads"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Quad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let viewport = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("viewport"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            viewport,
            bindings,
            instances: instance_buffer(device, INITIAL_CAPACITY),
        }
    }

    /// Clears the canvas to `background`, then draws `quads` in order.
    /// Over `background`, or over what is there if it is `None`.
    pub fn draw(
        &mut self,
        canvas: &Canvas,
        background: impl Into<Option<[f32; 3]>>,
        quads: &[Quad],
    ) {
        let needed = quads.len() as u64;
        if needed * size_of::<Quad>() as u64 > self.instances.size() {
            self.instances = instance_buffer(canvas.device, needed.next_power_of_two());
        }
        let queue = canvas.queue;
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(quads));
        let viewport = [canvas.size[0], canvas.size[1], 0.0, 0.0];
        queue.write_buffer(&self.viewport, 0, bytemuck::cast_slice(&viewport));
        canvas.pass("quads", background.into(), |pass| {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            pass.draw(0..4, 0..quads.len() as u32);
        });
    }
}

fn instance_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("quads"),
        size: capacity * size_of::<Quad>() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
