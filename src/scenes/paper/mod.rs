//! Paper: almost nothing. Words on a sheet of paper, in changing light.
//!
//! Beats travel through the sheet as ripples. While nobody sings, printed
//! shapes swell with the sound and overlap. They step back for the words.

mod palette;
mod sheet;

use bytemuck::{Pod, Zeroable};

use self::palette::Palette;
use super::{Scene, SceneInput};
use crate::render::backdrop::Backdrop;
use crate::render::gpu::Canvas;
use crate::render::text::TextRenderer;
use crate::styles::{Performer, Style, with};

/// How strong the printed shapes are while there are words over them.
const PALE: f32 = 0.10;
/// How strong they are the rest of the time.
const FULL: f32 = 0.9;
const RIPPLES: usize = 4;
/// Ripples have faded away after this long.
const RIPPLE_SECONDS: f32 = 2.0;
/// Seconds for one song's colours to become the next one's.
const REPAINT_SECONDS: f32 = 2.0;

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Uniforms {
    size: [f32; 2],
    time: f32,
    loudness: f32,
    paper: [f32; 4],
    /// x, y and radius in screen heights from the middle, then strength.
    shapes: [[f32; 4]; 3],
    inks: [[f32; 4]; 3],
    /// x, y, age in seconds, strength.
    ripples: [[f32; 4]; RIPPLES],
    /// Where the light comes from, x and y, then how far the sheet is bent.
    light: [f32; 4],
}

pub struct PaperScene {
    backdrop: Backdrop,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    words: Performer,
    song: Option<u64>,
    palette: Palette,
    before: Palette,
    repainted: f32,
    last: f32,
    /// How present the printed shapes are, from 0 to 1.
    presence: f32,
    /// Bass, mids and highs, followed slowly. An edge that jumped on every beat
    /// would flicker, so beats show as ripples instead.
    swell: [f32; 3],
    /// How far the shapes have moved around, which depends on the sound.
    turned: f32,
    ripples: [[f32; 4]; RIPPLES],
    drops: usize,
    /// Where the big shape is.
    drum: [f32; 2],
}

impl PaperScene {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/paper.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("paper"),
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
        });
        let extent = wgpu::Extent3d {
            width: sheet::WIDTH as u32,
            height: sheet::HEIGHT as u32,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sheet"),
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
            &sheet::make(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(sheet::WIDTH as u32 * 4),
                rows_per_image: None,
            },
            extent,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("paper"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("paper"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        let palette = palette::PALETTES[0];
        Self {
            backdrop: Backdrop::new(device, format),
            pipeline,
            uniforms,
            bindings,
            words: Performer::default(),
            song: None,
            palette,
            before: palette,
            repainted: f32::NEG_INFINITY,
            last: 0.0,
            presence: 0.0,
            swell: [0.0; 3],
            turned: 0.0,
            ripples: [[0.0, 0.0, RIPPLE_SECONDS, 0.0]; RIPPLES],
            drops: 0,
            drum: [0.0; 2],
        }
    }

    fn repaint(&self, time: f32) -> Palette {
        let t = ((time - self.repainted) / REPAINT_SECONDS).clamp(0.0, 1.0);
        self.before.towards(&self.palette, t * t * (3.0 - 2.0 * t))
    }

    fn colours(&mut self, input: &SceneInput) -> Palette {
        if self.song != Some(input.song) {
            self.before = self.repaint(input.time);
            // The first song doesn't need to change from anything.
            let first = self.song.is_none();
            self.repainted = if first { f32::NEG_INFINITY } else { input.time };
            self.song = Some(input.song);
            self.palette = Palette::of(input.song);
        }
        self.repaint(input.time)
    }

    /// Moves everything on by a frame.
    fn follow(&mut self, input: &SceneInput, size: [f32; 2], colours: &Palette) -> Uniforms {
        let step = (input.time - self.last).clamp(0.0, 0.1);
        self.last = input.time;
        let audio = &input.audio;
        let towards = |now: &mut f32, goal: f32, seconds: f32| {
            *now += (goal - *now) * (1.0 - (-step / seconds).exp());
        };
        // Step back in time for the words, and come forward slowly after them.
        let soon = |line: &std::sync::Arc<crate::lyrics::timing::Cue>| {
            line.enters() - input.position < 1.2
        };
        let words = !input.lyrics_hidden && (input.line.is_some() || input.next.is_some_and(soon));
        let presence = if words { 0.0 } else { 1.0 };
        towards(&mut self.presence, presence, if words { 0.45 } else { 1.4 });
        for (now, level) in self
            .swell
            .iter_mut()
            .zip([audio.bass, audio.mids, audio.highs])
        {
            towards(now, level, if level > *now { 0.3 } else { 0.8 });
        }
        // The shapes step round on each beat. They only ever go one way, so
        // nothing flickers.
        self.turned += step * (0.05 + 0.15 * audio.energy + 1.1 * audio.beat * audio.loudness);
        for ripple in &mut self.ripples {
            ripple[2] = (ripple[2] + step).min(RIPPLE_SECONDS);
        }
        if audio.onset {
            // Beats spread out from the big shape, as if it were a drum.
            self.drops += 1;
            let strength = 0.4 + 0.6 * audio.bass.max(audio.loudness);
            let [x, y] = self.drum;
            self.ripples[self.drops % RIPPLES] = [x, y, 0.0, strength];
        }

        let wide = size[0] / size[1];
        let strength = PALE + (FULL - PALE) * self.presence;
        // A big one that follows the bass, and smaller ones that move around it.
        let orbit = |speed: f32, start: f32, far: f32| {
            let angle = self.turned * speed + start;
            [angle.cos() * far * wide.min(1.6), angle.sin() * far]
        };
        let start = (input.song % 628) as f32 / 100.0;
        let shape = |[x, y]: [f32; 2], radius: f32, strength: f32| [x, y, radius, strength];
        let [bass, mids, highs] = self.swell;
        let breath = 0.012 * (input.time * 0.5).sin();
        let shapes = [
            shape(
                orbit(0.31, start, 0.10),
                0.27 + breath + 0.075 * bass,
                strength,
            ),
            shape(
                orbit(-0.47, start + 2.2, 0.27),
                0.15 - breath + 0.065 * mids,
                strength,
            ),
            shape(
                orbit(0.83, start + 4.1, 0.36),
                0.065 + 0.055 * highs,
                strength,
            ),
        ];
        self.drum = [shapes[0][0], shapes[0][1]];
        let sway = input.time * 0.11 + start;
        Uniforms {
            size,
            time: input.time,
            loudness: audio.loudness,
            paper: with(colours.look.paper, 1.0),
            shapes,
            inks: colours.prints.map(|ink| with(ink, 1.0)),
            ripples: self.ripples,
            light: [
                sway.cos(),
                0.75 + 0.35 * (sway * 0.7).sin(),
                0.6 + 0.4 * bass,
                0.0,
            ],
        }
    }
}

impl Scene for PaperScene {
    fn name(&self) -> &'static str {
        "Paper"
    }

    fn style(&self) -> Style {
        Style::Glow
    }

    fn lively(&self) -> f32 {
        0.68
    }

    fn draw(&mut self, input: &SceneInput, canvas: &Canvas, text: &mut TextRenderer) {
        let colours = self.colours(input);
        let mut uniforms = self.follow(input, Backdrop::size(canvas), &colours);
        // The grain keeps its size in a smaller picture.
        uniforms.light[3] = canvas.detail;
        let bytes = bytemuck::bytes_of(&uniforms);
        canvas.queue.write_buffer(&self.uniforms, 0, bytes);
        let (pipeline, bindings) = (&self.pipeline, &self.bindings);
        let background = colours.look.paper;
        self.backdrop.draw(canvas, "paper", background, |pass| {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bindings, &[]);
            pass.draw(0..3, 0..1);
        });
        let words = self
            .words
            .perform(input, &colours.look, canvas.size, &mut text.fonts);
        text.draw(canvas, words);
    }

    fn ink(&self, time: f32) -> [f32; 3] {
        self.repaint(time).look.ink
    }
}
