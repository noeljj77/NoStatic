//! Fades from the last picture of one scene into the next scene.

use super::gpu::Canvas;

const SECONDS: f32 = 0.9;

pub struct Fade {
    pipeline: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
    strength: wgpu::Buffer,
    /// The last picture, and when it started to go.
    old: Option<(wgpu::BindGroup, f32)>,
}

impl Fade {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("../../shaders/fade.wgsl"));
        let pipeline = |entry: &str, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("fade"),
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
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            pipeline: pipeline("fade", Some(wgpu::BlendState::ALPHA_BLENDING)),
            copy: pipeline("copy", None),
            format,
            strength: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fade"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            old: None,
        }
    }

    /// Keeps what is on the canvas now, before the next scene draws over it.
    pub fn start(&mut self, canvas: &Canvas, time: f32) {
        let device = canvas.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fade"),
            size: wgpu::Extent3d {
                width: canvas.size[0] as u32,
                height: canvas.size[1] as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let picture = |view| wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let from = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fade"),
            layout: &self.copy.get_bind_group_layout(0),
            entries: &[picture(canvas.view)],
        });
        let kept = Canvas {
            view: &view,
            ..*canvas
        };
        kept.pass("fade", Some([0.0; 3]), |pass| {
            pass.set_pipeline(&self.copy);
            pass.set_bind_group(0, &from, &[]);
            pass.draw(0..3, 0..1);
        });
        let old = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fade"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                picture(&view),
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.strength.as_entire_binding(),
                },
            ],
        });
        self.old = Some((old, time));
    }

    /// Draws what is left of the last scene over the new one.
    pub fn draw(&mut self, canvas: &Canvas, time: f32) {
        let Some((old, from)) = &self.old else { return };
        let gone = (time - from) / SECONDS;
        if !(0.0..1.0).contains(&gone) {
            self.old = None;
            return;
        }
        let left = 1.0 - gone * gone * (3.0 - 2.0 * gone);
        let strength = [left; 4];
        let bytes = bytemuck::bytes_of(&strength);
        canvas.queue.write_buffer(&self.strength, 0, bytes);
        canvas.pass("fade", None, |pass| {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, old, &[]);
            pass.draw(0..3, 0..1);
        });
    }

    /// The old picture is no use once the window has another size.
    pub fn stop(&mut self) {
        self.old = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::gpu::{Gpu, Preference, instance};
    use crate::render::offscreen::{FORMAT, Offscreen};

    #[test]
    fn goes_smoothly_from_the_old_picture_to_the_new_one() {
        let gpu = Gpu::open(instance(), None, Preference::Integrated).unwrap();
        let picture = Offscreen::new(&gpu.device, 8, 8);
        let view = picture.texture().create_view(&Default::default());
        let canvas = Canvas {
            device: &gpu.device,
            queue: &gpu.queue,
            view: &view,
            size: [8.0; 2],
            detail: 1.0,
        };
        let mut fade = Fade::new(&gpu.device, FORMAT);
        canvas.pass("old", Some([1.0; 3]), |_| {});
        fade.start(&canvas, 5.0);
        let mut last = 256;
        for step in 0..=10 {
            canvas.pass("new", Some([0.0; 3]), |_| {});
            fade.draw(&canvas, 5.0 + step as f32 * SECONDS / 10.0);
            let now = picture.read(&gpu).unwrap()[0] as i32;
            assert!(now <= last && last - now < 60, "{last} to {now}");
            last = now;
        }
        assert_eq!(last, 0);
        assert!(fade.old.is_none());
    }
}
