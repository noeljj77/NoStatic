//! Deep Field: drifting through dust and stars that have real depth.
//!
//! Beats are shells of light that start far ahead and pass the viewer. It is
//! nearly all dark: one veil of light, fine stars, and room for the words.

mod palette;

use bytemuck::{Pod, Zeroable};

use self::palette::{CALM, OPEN, Palette};
use super::{Scene, SceneInput};
use crate::render::backdrop::Backdrop;
use crate::render::gpu::Canvas;
use crate::render::text::TextRenderer;
use crate::styles::{Performer, Style, mix, with};

/// How far away the furthest things are, in screen heights at arm's length.
const DEPTH: f32 = 3.2;
/// Dust this near is out of the way.
const NEAR: f32 = 0.35;
/// Stars and motes are back where they were after this far. A whole number of
/// both their depths, and small enough that they move smoothly.
const AROUND: f64 = 28.8;
const LAYERS: usize = 3;
const SHELLS: usize = 4;
/// How far a shell of light travels in a second.
const SHELL_SPEED: f32 = 1.5;
const SHELL_WIDTH: f32 = 0.34;
/// Shells are past everything after going this far.
const SHELL_END: f32 = DEPTH + 1.5;
/// How much brighter a shell makes the dust it passes.
const SHELL_LIGHT: f32 = 0.55;
const STARS: u32 = 3600;
const MOTES: u32 = 26;
/// The most that a mote adds in front of a word.
const MOTE: f32 = 0.045;
/// The dust is drawn this many pixels high. It has no sharp edges to lose.
const DUST_HEIGHT: f32 = 270.0;
const DUST_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Random numbers across and down. The same as in the shader.
const CHANCES: u32 = 256;
/// Seconds for one song's colours to become the next one's.
const REPAINT_SECONDS: f32 = 2.0;

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Uniforms {
    size: [f32; 2],
    camera: [f32; 2],
    travel: f32,
    depth: f32,
    stars: f32,
    ceiling: f32,
    /// How bright the dust is altogether, then which way its threads lie.
    exposure: [f32; 4],
    /// x and y on screen, strength, and the ceiling at the bottom.
    light: [f32; 4],
    /// The size of the dust picture, then the width and strength of shells.
    shell: [f32; 4],
    /// Distance, how solid, and where in the dust.
    layers: [[f32; 4]; LAYERS],
    /// How far each has come, and its strength.
    shells: [[f32; 4]; SHELLS],
    /// The veil of light: which way it runs, then how wide and how long.
    band: [f32; 4],
    deep: [f32; 4],
    veil: [f32; 4],
    /// And the most that a mote may add.
    edge: [f32; 4],
}

/// The small picture of the dust, and the size of canvas it is for.
struct Dust {
    canvas: [f32; 2],
    size: [f32; 2],
    view: wgpu::TextureView,
    bindings: wgpu::BindGroup,
}

pub struct SpaceScene {
    dust: wgpu::RenderPipeline,
    backdrop: wgpu::RenderPipeline,
    behind: Backdrop,
    stars: wgpu::RenderPipeline,
    motes: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    /// For making the dust.
    chances: wgpu::BindGroup,
    clouds: Option<Dust>,
    words: Performer,
    song: Option<u64>,
    palette: Palette,
    before: Palette,
    repainted: f32,
    last: f32,
    /// The song this part of space belongs to, and how lit it is. It goes dark
    /// before the next song's takes its place.
    place: u64,
    lit: f32,
    /// How open the dust is, from 0 to 1.
    presence: f32,
    /// The bass, followed slowly.
    swell: f32,
    /// How fast the viewer is flying, and how far they have come.
    speed: f32,
    travel: f64,
    shells: [[f32; 4]; SHELLS],
    beats: usize,
}

/// Mixes up a number, so near ones become very different.
fn scramble(number: u64) -> u64 {
    let mixed = (number ^ (number >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}

/// Light as it adds up, from a colour as it is written down.
fn linear(colour: [f32; 3]) -> [f32; 4] {
    with(colour.map(light), 1.0)
}

fn light(level: f32) -> f32 {
    level.powf(2.2)
}

/// The layers of dust, far to near. Each comes nearer until it has passed, and
/// then starts again far away as a different part of the dust.
fn layers(travel: f64, song: u64) -> [[f32; 4]; LAYERS] {
    let depth = (DEPTH - NEAR) as f64;
    let mut layers = std::array::from_fn(|index| {
        let come = travel / depth + index as f64 / LAYERS as f64;
        let left = 1.0 - come.rem_euclid(1.0) as f32;
        let round = come.floor() as u64 * LAYERS as u64 + index as u64;
        let part = scramble(song.wrapping_mul(31).wrapping_add(round));
        // Far dust gathers slowly out of the haze. Near dust thins out.
        let solid = smooth((1.0 - left) / 0.22) * smooth(left / 0.3);
        let offset = |shift: u32| (part >> shift & 1023) as f32 / 8.0;
        [NEAR + left * depth as f32, solid, offset(0), offset(20)]
    });
    layers.sort_by(|a, b| b[0].total_cmp(&a[0]));
    layers
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn make_chances(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let extent = wgpu::Extent3d {
        width: CHANCES,
        height: CHANCES,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("chances"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let numbers: Vec<u32> = (1..=(CHANCES * CHANCES) as u64)
        .map(|index| scramble(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)) as u32)
        .collect();
    queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(&numbers),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(CHANCES * 4),
            rows_per_image: None,
        },
        extent,
    );
    texture.create_view(&Default::default())
}

fn make_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("space"),
        entries: &[
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(
                1,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
            entry(
                2,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
        ],
    })
}

/// The settings and a picture, for a shader to use.
fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    picture: &wgpu::TextureView,
    edges: wgpu::AddressMode,
) -> wgpu::BindGroup {
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: edges,
        address_mode_v: edges,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("space"),
        layout,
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
                resource: wgpu::BindingResource::TextureView(picture),
            },
        ],
    })
}

impl SpaceScene {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/space.wgsl"));
        let layout = make_layout(device);
        let pipelines = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("space"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex, fragment, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipelines),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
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
        // Light on top of light, without ever going past white.
        let shine = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("space"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let chances = make_chances(device, queue);
        let palette = palette::PALETTES[0];
        Self {
            dust: pipeline("whole_screen", "dust", DUST_FORMAT, None),
            backdrop: pipeline("whole_screen", "backdrop", format, None),
            behind: Backdrop::new(device, format),
            stars: pipeline("star", "star_light", format, shine),
            motes: pipeline("mote", "mote_light", format, shine),
            chances: bind(
                device,
                &layout,
                &uniforms,
                &chances,
                wgpu::AddressMode::Repeat,
            ),
            layout,
            uniforms,
            clouds: None,
            words: Performer::default(),
            song: None,
            palette,
            before: palette,
            repainted: f32::NEG_INFINITY,
            last: 0.0,
            place: 0,
            lit: 1.0,
            presence: 1.0,
            swell: 0.0,
            speed: 0.0,
            travel: 0.0,
            shells: [[SHELL_END, 0.0, 0.0, 0.0]; SHELLS],
            beats: 0,
        }
    }

    /// Makes the small picture of the dust again when the canvas has changed.
    fn fit(&mut self, canvas: &Canvas) -> [f32; 2] {
        if let Some(dust) = self.clouds.as_ref().filter(|it| it.canvas == canvas.size) {
            return dust.size;
        }
        let height = DUST_HEIGHT.min(canvas.size[1]).max(1.0);
        let width = (height * canvas.size[0] / canvas.size[1]).round();
        let size = [width.clamp(1.0, 4096.0), height.round()];
        let texture = canvas.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dust"),
            size: wgpu::Extent3d {
                width: size[0] as u32,
                height: size[1] as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DUST_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let edges = wgpu::AddressMode::ClampToEdge;
        self.clouds = Some(Dust {
            canvas: canvas.size,
            size,
            bindings: bind(canvas.device, &self.layout, &self.uniforms, &view, edges),
            view,
        });
        size
    }

    fn repaint(&self, time: f32) -> Palette {
        let t = (time - self.repainted) / REPAINT_SECONDS;
        self.before.towards(&self.palette, smooth(t))
    }

    fn colours(&mut self, input: &SceneInput) -> Palette {
        if self.song != Some(input.song) {
            self.before = self.repaint(input.time);
            // The first song doesn't need to change from anything.
            let first = self.song.is_none();
            self.repainted = if first { f32::NEG_INFINITY } else { input.time };
            // Start somewhere else in the dust for each song.
            if first {
                self.travel = (scramble(input.song) % 1000) as f64;
                self.place = input.song;
            }
            self.song = Some(input.song);
            self.palette = Palette::of(input.song);
        }
        self.repaint(input.time)
    }

    /// Moves everything on by a frame.
    fn follow(&mut self, input: &SceneInput) {
        let step = (input.time - self.last).clamp(0.0, 0.1);
        self.last = input.time;
        let audio = &input.audio;
        let towards = |now: &mut f32, goal: f32, seconds: f32| {
            *now += (goal - *now) * (1.0 - (-step / seconds).exp());
        };
        let moved = self.place != input.song;
        towards(
            &mut self.lit,
            if moved { 0.0 } else { 1.0 },
            if moved { 0.25 } else { 0.7 },
        );
        if moved && self.lit < 0.01 {
            self.place = input.song;
        }
        // Go dark in time for the words, and open up slowly after them.
        let soon = |line: &std::sync::Arc<crate::lyrics::timing::Cue>| {
            line.enters() - input.position < 1.2
        };
        let words = !input.lyrics_hidden && (input.line.is_some() || input.next.is_some_and(soon));
        let presence = if words { 0.0 } else { 1.0 };
        towards(&mut self.presence, presence, if words { 0.45 } else { 1.4 });
        let bass = audio.bass;
        let seconds = if bass > self.swell { 0.3 } else { 0.8 };
        towards(&mut self.swell, bass, seconds);
        // Changing speed takes a while, as it does for anything heavy.
        towards(&mut self.speed, 0.035 + 0.085 * audio.energy, 1.2);
        self.travel += (self.speed * step) as f64;

        for shell in &mut self.shells {
            shell[0] = (shell[0] + SHELL_SPEED * step).min(SHELL_END);
        }
        if audio.onset {
            self.beats += 1;
            let strength = 0.4 + 0.6 * audio.bass.max(audio.loudness);
            self.shells[self.beats % SHELLS] = [-SHELL_WIDTH * 2.0, strength, 0.0, 0.0];
        }
    }

    fn settings(&self, input: &SceneInput, size: [f32; 2], dust: [f32; 2]) -> Uniforms {
        let colours = self.repaint(input.time);
        let song = scramble(self.place);
        let start = (song % 628) as f32 / 100.0;
        let slow = input.time * 0.045 + start;
        // The veil leans across one side of the screen. The middle stays dark
        // and empty.
        let side = if song >> 40 & 1 == 0 { 1.0 } else { -1.0 };
        let rise = if song >> 41 & 1 == 0 { 1.0 } else { -1.0 };
        let wide = size[0] / size[1];
        let from = [
            side * wide * (0.31 + 0.04 * slow.sin()),
            rise * (-0.17 + 0.05 * (slow * 1.3).cos()),
        ];
        let grain = -side * rise * 0.75;
        let lean = grain + 0.12 * (slow * 0.8).sin();
        let wide_veil = mix(0.17, 0.23, self.presence) + 0.03 * self.swell;
        Uniforms {
            size,
            camera: [
                0.35 * (slow * 0.9).sin() + 0.02 * input.time,
                0.16 * (slow * 0.7).cos(),
            ],
            travel: self.travel.rem_euclid(AROUND) as f32,
            depth: DEPTH,
            stars: self.lit * mix(0.6, 1.1, self.presence),
            ceiling: mix(CALM, OPEN, self.presence),
            exposure: [mix(0.55, 1.0, self.presence), grain.cos(), grain.sin(), 0.0],
            light: [
                from[0],
                from[1],
                self.lit * (0.75 + 0.45 * self.swell),
                CALM,
            ],
            shell: [dust[0], dust[1], SHELL_WIDTH, SHELL_LIGHT],
            layers: layers(self.travel, self.place),
            shells: self.shells,
            band: [lean.cos(), lean.sin(), wide_veil, 0.62],
            deep: linear(colours.deep),
            veil: linear(colours.veil),
            edge: with(colours.edge.map(light), MOTE),
        }
    }
}

impl Scene for SpaceScene {
    fn name(&self) -> &'static str {
        "Deep Field"
    }

    fn style(&self) -> Style {
        Style::Drift
    }

    fn lively(&self) -> f32 {
        0.32
    }

    fn draw(&mut self, input: &SceneInput, canvas: &Canvas, text: &mut TextRenderer) {
        let colours = self.colours(input);
        self.follow(input);
        let size = self.fit(canvas);
        let settings = self.settings(input, canvas.size, size);
        let bytes = bytemuck::bytes_of(&settings);
        canvas.queue.write_buffer(&self.uniforms, 0, bytes);
        let Some(clouds) = &self.clouds else {
            return;
        };
        let small = Canvas {
            view: &clouds.view,
            size,
            ..*canvas
        };
        small.pass("dust", Some([0.0; 3]), |pass| {
            pass.set_pipeline(&self.dust);
            pass.set_bind_group(0, &self.chances, &[]);
            pass.draw(0..3, 0..1);
        });
        let smooth = Uniforms {
            size: Backdrop::size(canvas),
            ..settings
        };
        let bytes = bytemuck::bytes_of(&smooth);
        canvas.queue.write_buffer(&self.uniforms, 0, bytes);
        let pipeline = &self.backdrop;
        self.behind.draw(canvas, "backdrop", [0.0; 3], |pass| {
            pass.set_bind_group(0, &clouds.bindings, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        });
        let bytes = bytemuck::bytes_of(&settings);
        canvas.queue.write_buffer(&self.uniforms, 0, bytes);
        canvas.pass("stars", None, |pass| {
            pass.set_bind_group(0, &clouds.bindings, &[]);
            pass.set_pipeline(&self.stars);
            pass.draw(0..4, 0..STARS);
        });
        let words = self
            .words
            .perform(input, &colours.look, canvas.size, &mut text.fonts);
        text.draw(canvas, words);
        canvas.pass("motes", None, |pass| {
            pass.set_bind_group(0, &clouds.bindings, &[]);
            pass.set_pipeline(&self.motes);
            pass.draw(0..4, 0..MOTES);
        });
    }

    fn ink(&self, time: f32) -> [f32; 3] {
        self.repaint(time).look.ink
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dust_never_jumps() {
        // A layer may only start again where it can't be seen.
        for step in 0..4000 {
            let travel = 10.0 + step as f64 * 0.002;
            let (now, then) = (layers(travel, 5), layers(travel + 0.002, 5));
            let solid = |layers: &[[f32; 4]; LAYERS]| layers.iter().map(|l| l[1]).sum::<f32>();
            assert!((solid(&now) - solid(&then)).abs() < 0.05, "at {travel}");
            assert!(now.windows(2).all(|pair| pair[0][0] >= pair[1][0]));
        }
    }

    #[test]
    fn stars_never_jump() {
        for depth in [DEPTH as f64, 0.9] {
            let turns = AROUND / depth;
            assert!((turns - turns.round()).abs() < 1e-5);
        }
    }
}
