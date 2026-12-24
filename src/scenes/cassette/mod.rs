//! Cassette: a small pixel world at night. Someone walks along a street of tape
//! in time with the music, under a moon that is a turning reel.

mod walker;

use bytemuck::{Pod, Zeroable};

use self::walker::Stride;
use super::{Scene, SceneInput};
use crate::render::fonts::Face;
use crate::render::gpu::Canvas;
use crate::render::text::TextRenderer;
use crate::styles::{Look, Performer, Style};

const CREAM: [f32; 3] = [0.94, 0.89, 0.78];
const LOOK: Look = Look {
    paper: [0.07, 0.06, 0.10],
    ink: CREAM,
    accent: [0.96, 0.70, 0.36],
    hot: [1.0, 0.93, 0.76],
    halo: [0.55, 0.36, 0.18],
    face: Face::Poster,
    gravity: 1.0,
};
/// About how many cells there are from top to bottom.
const ROWS: f32 = 270.0;
/// Rows below the street.
const BELOW: f32 = 34.0;
/// Cells to a step.
const STEP: f64 = 9.0;
/// Where the walker is, across the screen.
const PLACE: f32 = 0.27;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct World {
    size: [f32; 2],
    ground: f32,
    scroll: f32,
    spin: f32,
    swell: f32,
    calm: f32,
    time: f32,
    walker: [f32; 4],
}

/// The picture everything is drawn on, before it is made big.
struct Small {
    canvas: [f32; 2],
    size: [f32; 2],
    view: wgpu::TextureView,
    bindings: wgpu::BindGroup,
}

pub struct CassetteScene {
    format: wgpu::TextureFormat,
    back: wgpu::RenderPipeline,
    front: wgpu::RenderPipeline,
    show: wgpu::RenderPipeline,
    world: wgpu::Buffer,
    side: wgpu::Buffer,
    back_bindings: wgpu::BindGroup,
    front_bindings: wgpu::BindGroup,
    small: Option<Small>,
    words: Performer,
    stride: Stride,
    last: f32,
    spin: f32,
    swell: f32,
    lamp: f32,
    calm: f32,
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cassette"),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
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
}

fn draw_walker(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let [wide, tall] = walker::SIZE;
    let extent = wgpu::Extent3d {
        width: (wide * walker::FRAMES) as u32,
        height: tall as u32,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("walker"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        texture.as_image_copy(),
        &walker::picture(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(extent.width * 4),
            rows_per_image: None,
        },
        extent,
    );
    texture.create_view(&Default::default())
}

impl CassetteScene {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/cassette.wgsl"));
        let pixels =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/pixels.wgsl"));
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let back = pipeline(device, &shader, "back", format, None);
        let front = pipeline(device, &shader, "front", format, over);
        let show = pipeline(device, &pixels, "fragment", format, None);
        let buffer = |size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cassette"),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let world = buffer(size_of::<World>());
        let picture = draw_walker(device, queue);
        let entries = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: world.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&picture),
            },
        ];
        let bind = |pipeline: &wgpu::RenderPipeline, entries: &[wgpu::BindGroupEntry]| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cassette"),
                layout: &pipeline.get_bind_group_layout(0),
                entries,
            })
        };
        Self {
            format,
            back_bindings: bind(&back, &entries[..1]),
            front_bindings: bind(&front, &entries),
            back,
            front,
            show,
            side: buffer(16),
            world,
            small: None,
            words: Performer::default(),
            stride: Stride::default(),
            last: 0.0,
            spin: 0.0,
            swell: 0.0,
            lamp: 0.0,
            calm: 1.0,
        }
    }

    /// Makes the small picture again if the screen has a new size.
    fn small(&mut self, canvas: &Canvas) -> &Small {
        let old = self
            .small
            .take()
            .filter(|small| small.canvas == canvas.size);
        let small = old.unwrap_or_else(|| {
            let side = (canvas.size[1] / ROWS).round().max(1.0);
            let size = canvas.size.map(|long| (long / side).ceil());
            canvas
                .queue
                .write_buffer(&self.side, 0, bytemuck::bytes_of(&[side; 4]));
            let texture = canvas.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("cassette"),
                size: wgpu::Extent3d {
                    width: size[0] as u32,
                    height: size[1] as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&Default::default());
            let bindings = canvas.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cassette"),
                layout: &self.show.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.side.as_entire_binding(),
                    },
                ],
            });
            Small {
                canvas: canvas.size,
                size,
                view,
                bindings,
            }
        });
        self.small.insert(small)
    }

    /// Moves everything on by a frame.
    fn follow(&mut self, input: &SceneInput, size: [f32; 2]) -> World {
        let step = (input.time - self.last).clamp(0.0, 0.1);
        self.last = input.time;
        let audio = &input.audio;
        let towards = |now: &mut f32, goal: f32, seconds: f32| {
            *now += (goal - *now) * (1.0 - (-step / seconds).exp());
        };
        let words = !input.lyrics_hidden && input.line.is_some();
        towards(&mut self.calm, if words { 0.0 } else { 1.0 }, 0.8);
        let seconds = if audio.bass > self.swell { 0.12 } else { 0.5 };
        towards(&mut self.swell, audio.bass, seconds);
        let seconds = if audio.beat > self.lamp { 0.08 } else { 0.5 };
        towards(&mut self.lamp, audio.beat, seconds);

        self.stride.walk(step as f64, audio.onset, audio.silent);
        self.spin += step * self.stride.going as f32 * (0.35 + 0.5 * audio.energy);
        self.spin %= std::f32::consts::TAU;
        let ground = size[1] - BELOW;
        let [_, tall] = walker::SIZE;
        World {
            size,
            ground,
            // Different songs start in different streets.
            scroll: (self.stride.steps * STEP) as f32 + (input.song % 4096) as f32,
            spin: self.spin,
            swell: self.swell,
            calm: self.calm,
            time: input.time % 1000.0,
            walker: [
                (size[0] * PLACE).floor(),
                ground - tall as f32,
                self.stride.frame(input.time) as f32,
                self.lamp,
            ],
        }
    }
}

impl Scene for CassetteScene {
    fn name(&self) -> &'static str {
        "Cassette"
    }

    fn style(&self) -> Style {
        Style::Kinetic
    }

    fn lively(&self) -> f32 {
        0.9
    }

    fn draw(&mut self, input: &SceneInput, canvas: &Canvas, text: &mut TextRenderer) {
        let small = self.small(canvas);
        let (size, view) = (small.size, small.view.clone());
        let world = self.follow(input, size);
        canvas
            .queue
            .write_buffer(&self.world, 0, bytemuck::bytes_of(&world));
        let grid = Canvas {
            view: &view,
            size,
            ..*canvas
        };
        grid.pass("cassette", Some([0.0; 3]), |pass| {
            pass.set_pipeline(&self.back);
            pass.set_bind_group(0, &self.back_bindings, &[]);
            pass.draw(0..3, 0..1);
        });
        // The words stay above the street.
        let sky = [size[0], world.ground];
        let words = self.words.perform(input, &LOOK, sky, &mut text.fonts);
        text.draw(&grid, words);
        grid.pass("cassette", None, |pass| {
            pass.set_pipeline(&self.front);
            pass.set_bind_group(0, &self.front_bindings, &[]);
            pass.draw(0..3, 0..1);
        });
        let Some(small) = &self.small else { return };
        canvas.pass("cassette", Some([0.0; 3]), |pass| {
            pass.set_pipeline(&self.show);
            pass.set_bind_group(0, &small.bindings, &[]);
            pass.draw(0..3, 0..1);
        });
    }

    fn ink(&self, _: f32) -> [f32; 3] {
        CREAM
    }
}
