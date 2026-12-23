//! Draws text in any language, using the fonts Windows comes with.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight,
};

/// Text not drawn for this many frames is forgotten.
const FORGET_AFTER: u64 = 600;
/// The most pieces of text on screen at once.
const MOST: usize = 32;
const LINE_HEIGHT: f32 = 1.35;

#[derive(Clone, Debug)]
pub struct Text {
    pub text: String,
    /// Pixels, from the top left to the middle of the text.
    pub centre: [f32; 2],
    pub size: f32,
    /// Longer text is wrapped between words.
    pub max_width: f32,
    pub colour: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    place: [f32; 4],
    colour: [f32; 4],
}

/// Text that has been shaped and drawn into a texture.
struct Block {
    texture: wgpu::BindGroup,
    size: [f32; 2],
    used: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    text: String,
    size: u32,
    max_width: u32,
}

pub struct TextRenderer {
    fonts: FontSystem,
    glyphs: SwashCache,
    pipeline: wgpu::RenderPipeline,
    viewport: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    instances: wgpu::Buffer,
    blocks: HashMap<Key, Option<Block>>,
    frame: u64,
}

impl TextRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("../../shaders/text.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("text"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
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
            label: Some("text viewport"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("text"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("text"),
            size: (MOST * size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            fonts: FontSystem::new(),
            glyphs: SwashCache::new(),
            pipeline,
            viewport,
            bindings,
            instances,
            blocks: HashMap::new(),
            frame: 0,
        }
    }

    /// Draws over what is already in `target`. Fully transparent text isn't
    /// drawn, but is made ready, so it can appear later without a stutter.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        size: [f32; 2],
        texts: &[Text],
    ) {
        self.frame += 1;
        let mut instances = Vec::new();
        let mut keys = Vec::new();
        for text in texts.iter().take(MOST) {
            let key = Key {
                text: text.text.clone(),
                size: text.size.round() as u32,
                max_width: text.max_width.round() as u32,
            };
            if !self.blocks.contains_key(&key) {
                let block = self.make(device, queue, &key);
                self.blocks.insert(key.clone(), block);
            }
            let Some(Some(block)) = self.blocks.get_mut(&key) else {
                continue;
            };
            block.used = self.frame;
            if text.colour[3] > 0.0 {
                let [width, height] = block.size;
                // On whole pixels, so letters stay sharp.
                let x = (text.centre[0] - width / 2.0).round();
                let y = (text.centre[1] - height / 2.0).round();
                instances.push(Instance {
                    place: [x, y, width, height],
                    colour: text.colour,
                });
                keys.push(key);
            }
        }
        let oldest = self.frame.saturating_sub(FORGET_AFTER);
        self.blocks
            .retain(|_, block| block.as_ref().is_some_and(|block| block.used >= oldest));
        if instances.is_empty() {
            return;
        }

        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
        let viewport = [size[0], size[1], 0.0, 0.0];
        queue.write_buffer(&self.viewport, 0, bytemuck::cast_slice(&viewport));
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("text"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for (index, key) in (0u32..).zip(&keys) {
            if let Some(Some(block)) = self.blocks.get(key) {
                pass.set_bind_group(1, &block.texture, &[]);
                pass.draw(0..4, index..index + 1);
            }
        }
        drop(pass);
        queue.submit([encoder.finish()]);
    }

    /// Shapes text and draws it into a texture. `None` if there is nothing to see.
    fn make(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: &Key) -> Option<Block> {
        let size = key.size.max(1) as f32;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * LINE_HEIGHT));
        buffer.set_size(Some(key.max_width as f32), None);
        let attributes = Attrs::new()
            .family(Family::Name("Segoe UI"))
            .weight(Weight::SEMIBOLD);
        buffer.set_text(
            &key.text,
            &attributes,
            Shaping::Advanced,
            Some(Align::Center),
        );
        buffer.shape_until_scroll(&mut self.fonts, false);

        // Marks can reach outside their line, so leave some room all round.
        let margin = (size * 0.4).ceil();
        let bottom = buffer
            .layout_runs()
            .map(|run| run.line_top + run.line_height);
        let limit = device.limits().max_texture_dimension_2d as f32;
        let width = (key.max_width as f32 + 2.0 * margin).min(limit) as usize;
        let height = (bottom.fold(0.0, f32::max) + 2.0 * margin).min(limit) as usize;
        let mut pixels = vec![0u8; width * height];
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let glyph = glyph.physical((margin, margin + run.line_y), 1.0);
                let image = self.glyphs.get_image(&mut self.fonts, glyph.cache_key);
                let Some(image) = image else { continue };
                let step = match image.content {
                    SwashContent::Mask => 1,
                    SwashContent::Color | SwashContent::SubpixelMask => 4,
                };
                let left = glyph.x + image.placement.left;
                let top = glyph.y - image.placement.top;
                let across = image.placement.width as usize;
                for (i, pixel) in image.data.chunks_exact(step).enumerate() {
                    let x = left + (i % across) as i32;
                    let y = top + (i / across) as i32;
                    if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                        let slot = &mut pixels[y as usize * width + x as usize];
                        *slot = slot.saturating_add(pixel[step - 1]);
                    }
                }
            }
        }
        // Large glyphs add up, and each line is only drawn into a texture once.
        self.glyphs.image_cache.clear();
        if pixels.iter().all(|pixel| *pixel == 0) {
            return None;
        }

        let extent = wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("text"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width as u32),
                rows_per_image: None,
            },
            extent,
        );
        let view = texture.create_view(&Default::default());
        let texture = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("text block"),
            layout: &self.pipeline.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        Some(Block {
            texture,
            size: [width as f32, height as f32],
            used: self.frame,
        })
    }
}
