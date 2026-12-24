//! Draws words and messages as pictures that can move, burn and dissolve.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};

use super::fonts::{Face, Fonts, Picture};
use super::gpu::Canvas;
use super::trail::{Trail, trace};

/// Text not used the last this many times something was drawn is forgotten. That
/// happens twice a frame: once for the scene, and once for messages over it.
const FORGET_AFTER: u64 = 1200;
/// The most pieces of text on screen at once.
const MOST: usize = 2048;
/// The size of the pieces letters break into, in font sizes.
const SHARD: f32 = 0.55;
/// The halo is stored this many times smaller than the letters.
const HALO_SHRINK: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// `at` is where the baseline starts, on the left.
    Baseline,
    /// `at` is the middle.
    Centre,
}

/// How letters are breaking apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Break {
    /// From 0 to 1.
    pub gone: f32,
    /// Where it was hit, in pixels.
    pub from: [f32; 2],
    pub force: f32,
    /// 0 is floating.
    pub gravity: f32,
}

/// A word, or a message with several lines.
#[derive(Clone, Debug)]
pub struct Sprite {
    pub text: String,
    pub face: Face,
    /// Pixels.
    pub size: f32,
    /// Break into centred lines of this width.
    pub wrap: Option<f32>,
    /// Pixels, from the top left of the screen.
    pub at: [f32; 2],
    pub anchor: Anchor,
    /// Grows and turns around the middle of the word.
    pub scale: f32,
    /// Radians, clockwise.
    pub angle: f32,

    /// The colour before it is sung.
    pub rest: [f32; 4],
    /// The colour after it is sung.
    pub ink: [f32; 4],
    /// The colour where it burns, and how hot it is.
    pub hot: [f32; 4],
    /// The light around it.
    pub halo: [f32; 4],
    /// How much of it has been sung, from 0 to 1.
    pub lit: f32,
    /// How wide the edge between sung and unsung is, as a share of the word.
    pub soft: f32,
    /// 0 is whole, 1 is gone.
    pub dissolve: f32,
    /// 0 is sharp, 1 is a cloud of ink.
    pub bleed: f32,
    /// 0 is sharp, 1 is far out of focus.
    pub blur: f32,
    pub broken: Option<Break>,
    /// Only for text that is drawn as an outline. From 0 to 1 the line is drawn,
    /// and from 1 to 2 it fills in.
    pub trace: Option<f32>,
    pub right_to_left: bool,
}

impl Sprite {
    /// A word in one colour.
    pub fn new(text: impl Into<String>, face: Face, size: f32, colour: [f32; 4]) -> Self {
        Self {
            text: text.into(),
            face,
            size,
            wrap: None,
            at: [0.0; 2],
            anchor: Anchor::Baseline,
            scale: 1.0,
            angle: 0.0,
            rest: colour,
            ink: colour,
            hot: [0.0; 4],
            halo: [0.0; 4],
            lit: 1.0,
            soft: 0.1,
            dissolve: 0.0,
            bleed: 0.0,
            blur: 0.0,
            broken: None,
            trace: None,
            right_to_left: false,
        }
    }

    /// Changes how solid it is, without changing its colours.
    pub fn fade(&mut self, alpha: f32) {
        for colour in [&mut self.rest, &mut self.ink, &mut self.halo] {
            colour[3] *= alpha.clamp(0.0, 1.0);
        }
    }

    fn visible(&self) -> bool {
        self.dissolve < 1.0 && self.rest[3].max(self.ink[3]) > 0.0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    /// Left, top, width and height around the pivot, before turning.
    place: [f32; 4],
    /// The pivot on screen, then scale and angle.
    turn: [f32; 4],
    rest: [f32; 4],
    ink: [f32; 4],
    hot: [f32; 4],
    halo: [f32; 4],
    /// Lit, soft, dissolve and size.
    burn: [f32; 4],
    /// Where the word starts and ends across the picture, in reading order, then
    /// how far out of focus it is, then `trace`, or -1.
    span: [f32; 4],
    /// Bleed, how far it has broken, then the force and gravity.
    state: [f32; 4],
    /// Where it was hit, from the pivot, then which piece this is.
    piece: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    text: String,
    face: Face,
    size: u32,
    wrap: u32,
    traced: bool,
}

impl Key {
    fn of(sprite: &Sprite) -> Self {
        Self {
            text: sprite.text.clone(),
            face: sprite.face,
            size: (sprite.size.round() as u32).max(1),
            wrap: sprite.wrap.unwrap_or(0.0).round() as u32,
            traced: sprite.trace.is_some(),
        }
    }
}

/// Text that has been drawn into a texture.
struct Printed {
    texture: wgpu::BindGroup,
    size: [f32; 2],
    origin: [f32; 2],
    advance: f32,
}

pub struct TextRenderer {
    pub fonts: Fonts,
    pipeline: wgpu::RenderPipeline,
    viewport: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    instances: wgpu::Buffer,
    /// Each with the last drawing it was used in. `None` if there is nothing to
    /// see.
    printed: HashMap<Key, (u64, Option<Printed>)>,
    /// How many times something was drawn.
    drawings: u64,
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
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4,
                        4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4,
                        8 => Float32x4, 9 => Float32x4,
                    ],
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
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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
            fonts: Fonts::default(),
            pipeline,
            viewport,
            bindings,
            instances,
            printed: HashMap::new(),
            drawings: 0,
        }
    }

    /// Draws over what is already on the canvas. Text that can't be seen yet is
    /// made ready, a piece each frame, so it can appear later without a stutter.
    pub fn draw(&mut self, canvas: &Canvas, sprites: &[Sprite]) {
        self.drawings += 1;
        let mut instances = Vec::new();
        let mut keys = Vec::new();
        let mut made_ready = false;
        for sprite in sprites {
            let key = Key::of(sprite);
            let visible = sprite.visible() && instances.len() < MOST;
            if !self.printed.contains_key(&key) {
                if !visible && made_ready {
                    continue;
                }
                made_ready |= !visible;
                let printed = self.print(canvas, &key);
                self.printed.insert(key.clone(), (self.drawings, printed));
            }
            let Some((used, printed)) = self.printed.get_mut(&key) else {
                continue;
            };
            *used = self.drawings;
            if let Some(printed) = printed
                && visible
            {
                let start = instances.len() as u32;
                pieces(sprite, printed, &mut instances);
                keys.push((key, start..instances.len() as u32));
            }
        }
        let oldest = self.drawings.saturating_sub(FORGET_AFTER);
        self.printed.retain(|_, (used, _)| *used >= oldest);
        if instances.is_empty() {
            return;
        }

        let queue = canvas.queue;
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
        let viewport = [canvas.size[0], canvas.size[1], 0.0, 0.0];
        queue.write_buffer(&self.viewport, 0, bytemuck::cast_slice(&viewport));
        canvas.pass("text", None, |pass| {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            for (key, pieces) in &keys {
                if let Some((_, Some(printed))) = self.printed.get(key) {
                    pass.set_bind_group(1, &printed.texture, &[]);
                    pass.draw(0..4, pieces.clone());
                }
            }
        });
    }

    fn print(&mut self, canvas: &Canvas, key: &Key) -> Option<Printed> {
        let limit = canvas.device.limits().max_texture_dimension_2d as usize;
        let wrap = (key.wrap > 0).then_some(key.wrap as f32);
        let picture = self
            .fonts
            .draw(&key.text, key.face, key.size as f32, wrap, limit)?;
        let (halo, size) = halo(&picture, key.size as f32);
        let letters = upload(canvas, &picture.ink, [picture.width, picture.height]);
        let halo = upload(canvas, &halo, size);
        let trail = match key.traced {
            true => trace(&picture.ink, picture.width, key.size as f32),
            false => Trail {
                width: 1,
                height: 1,
                pixels: vec![0; 2],
            },
        };
        let trail = upload(canvas, &trail.pixels, [trail.width, trail.height]);
        let texture = canvas.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("printed text"),
            layout: &self.pipeline.get_bind_group_layout(1),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&letters),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&halo),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&trail),
                },
            ],
        });
        Some(Printed {
            texture,
            size: [picture.width as f32, picture.height as f32],
            origin: picture.origin,
            advance: picture.advance,
        })
    }
}

/// One instance for a whole word, or one for each piece of a broken one.
fn pieces(sprite: &Sprite, printed: &Printed, instances: &mut Vec<Instance>) {
    let whole = place(sprite, printed);
    let Some(Break {
        gone,
        from,
        force,
        gravity,
    }) = sprite.broken
    else {
        instances.push(whole);
        return;
    };
    let [columns, rows] = printed
        .size
        .map(|side| (side / sprite.size / SHARD).ceil() as usize);
    let hit = [from[0] - whole.turn[0], from[1] - whole.turn[1]];
    let room = MOST - instances.len();
    let cells = (0..rows).flat_map(|y| (0..columns).map(move |x| [x as f32, y as f32]));
    instances.extend(cells.take(room).map(|[x, y]| Instance {
        state: [sprite.bleed, gone.max(0.001), force, gravity],
        piece: [hit[0], hit[1], x, y],
        ..whole
    }));
}

fn place(sprite: &Sprite, printed: &Printed) -> Instance {
    let [width, height] = printed.size;
    // The pivot, in the picture.
    let (pivot, at) = match sprite.anchor {
        Anchor::Centre => {
            // On whole pixels, so small letters stay sharp.
            let at = [
                (sprite.at[0] - width / 2.0).round() + width / 2.0,
                (sprite.at[1] - height / 2.0).round() + height / 2.0,
            ];
            ([width / 2.0, height / 2.0], at)
        }
        Anchor::Baseline => {
            let middle = [printed.advance / 2.0, -0.3 * sprite.size];
            let pivot = [printed.origin[0] + middle[0], printed.origin[1] + middle[1]];
            (pivot, [sprite.at[0] + middle[0], sprite.at[1] + middle[1]])
        }
    };
    let start = printed.origin[0] / width;
    let end = (printed.origin[0] + printed.advance) / width;
    Instance {
        place: [-pivot[0], -pivot[1], width, height],
        turn: [at[0], at[1], sprite.scale, sprite.angle],
        rest: sprite.rest,
        ink: sprite.ink,
        hot: sprite.hot,
        halo: sprite.halo,
        burn: [
            sprite.lit.clamp(0.0, 1.0),
            sprite.soft.max(0.001),
            sprite.dissolve.clamp(0.0, 1.0),
            sprite.size,
        ],
        span: {
            let (from, to) = match sprite.right_to_left {
                true => (end, start),
                false => (start, end),
            };
            let trace = sprite.trace.map_or(-1.0, |trace| trace.clamp(0.0, 2.0));
            [from, to, sprite.blur.clamp(0.0, 1.0), trace]
        },
        state: [sprite.bleed.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
        piece: [0.0; 4],
    }
}

/// A small, soft copy of the letters.
fn halo(picture: &Picture, size: f32) -> (Vec<u8>, [usize; 2]) {
    let width = picture.width.div_ceil(HALO_SHRINK);
    let height = picture.height.div_ceil(HALO_SHRINK);
    let mut small = vec![0.0f32; width * height];
    for (y, row) in picture.ink.chunks(picture.width).enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            small[y / HALO_SHRINK * width + x / HALO_SHRINK] += *pixel as f32;
        }
    }
    let reach = (size * 0.08 / HALO_SHRINK as f32).round().max(1.0) as usize;
    let mut other = vec![0.0; small.len()];
    // Three box blurs one after another look like a proper soft one.
    for _ in 0..3 {
        for y in 0..height {
            blur(&small, &mut other, y * width, 1, width, reach);
        }
        for x in 0..width {
            blur(&other, &mut small, x, width, height, reach);
        }
    }
    let whole = (HALO_SHRINK * HALO_SHRINK) as f32;
    let bytes = small.iter().map(|sum| (sum / whole * 1.6).min(255.0) as u8);
    (bytes.collect(), [width, height])
}

/// Averages each of `count` values with those up to `reach` away.
fn blur(from: &[f32], to: &mut [f32], start: usize, step: usize, count: usize, reach: usize) {
    let value = |i: usize| from.get(start + i * step).copied().unwrap_or(0.0);
    let mut sum: f32 = (0..reach.min(count)).map(value).sum();
    for i in 0..count {
        if i + reach < count {
            sum += value(i + reach);
        }
        if i > reach {
            sum -= value(i - reach - 1);
        }
        to[start + i * step] = sum.max(0.0) / (2 * reach + 1) as f32;
    }
}

/// One byte for each pixel, or two.
fn upload(canvas: &Canvas, pixels: &[u8], [width, height]: [usize; 2]) -> wgpu::TextureView {
    let bytes = pixels.len() / (width * height);
    let extent = wgpu::Extent3d {
        width: width as u32,
        height: height as u32,
        depth_or_array_layers: 1,
    };
    let texture = canvas.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("text"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: match bytes {
            1 => wgpu::TextureFormat::R8Unorm,
            _ => wgpu::TextureFormat::Rg8Unorm,
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    canvas.queue.write_texture(
        texture.as_image_copy(),
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some((width * bytes) as u32),
            rows_per_image: None,
        },
        extent,
    );
    texture.create_view(&Default::default())
}
