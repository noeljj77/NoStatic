//! Midnight: near-black, off-white, and nothing else. The words are the show.
//!
//! While nobody sings, two hairlines cross at a right angle. Beats run along
//! them, and the crossing glides somewhere new now and then.

use bytemuck::{Pod, Zeroable};

use super::{Scene, SceneInput};
use crate::render::fonts::Face;
use crate::render::gpu::Canvas;
use crate::render::text::TextRenderer;
use crate::styles::{Look, Performer, Style, with};

const DARK: [f32; 3] = [0.039, 0.039, 0.043];
const PALE: [f32; 3] = [0.937, 0.925, 0.894];

const LOOK: Look = Look {
    paper: DARK,
    ink: PALE,
    accent: PALE,
    hot: [1.0, 0.985, 0.95],
    halo: [0.42, 0.41, 0.39],
    face: Face::Poster,
    gravity: 0.6,
};

const RIPPLES: usize = 4;
/// The same as in the shader.
const RIPPLE_SECONDS: f32 = 2.0;
/// How visible the lines are with words on screen, and without.
const LINES: [f32; 2] = [0.0, 0.85];
/// Beats between moves of the crossing.
const BEATS: usize = 8;
/// Where the lines can cross, in screen heights from the middle.
const PLACES: [[f32; 2]; 6] = [
    [-0.42, 0.14],
    [0.38, -0.12],
    [0.12, 0.2],
    [-0.2, -0.18],
    [0.5, 0.16],
    [-0.55, -0.06],
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    size: [f32; 2],
    time: f32,
    lines: f32,
    dark: [f32; 4],
    pale: [f32; 4],
    cross: [f32; 4],
    ripples: [[f32; 4]; RIPPLES],
}

pub struct MidnightScene {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    words: Performer,
    song: u64,
    last: f32,
    /// How present the lines are, from 0 to 1.
    presence: f32,
    /// Bass, followed slowly.
    swell: f32,
    cross: [f32; 2],
    /// How fast the crossing is moving.
    speed: [f32; 2],
    beats: usize,
    /// Age and strength.
    ripples: [[f32; 4]; RIPPLES],
}

impl MidnightScene {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/midnight.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("midnight"),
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
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("midnight"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("midnight"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            uniforms,
            bindings,
            words: Performer::default(),
            song: 0,
            last: 0.0,
            presence: 1.0,
            swell: 0.0,
            cross: PLACES[0],
            speed: [0.0; 2],
            beats: 0,
            ripples: [[RIPPLE_SECONDS, 0.0, 0.0, 0.0]; RIPPLES],
        }
    }

    /// Moves everything on by a frame.
    fn follow(&mut self, input: &SceneInput, size: [f32; 2]) -> Uniforms {
        let step = (input.time - self.last).clamp(0.0, 0.1);
        self.last = input.time;
        let audio = &input.audio;
        let towards = |now: &mut f32, goal: f32, seconds: f32| {
            *now += (goal - *now) * (1.0 - (-step / seconds).exp());
        };
        let coming = input
            .next
            .is_some_and(|cue| cue.enters() - input.position < 1.0);
        let words = !input.lyrics_hidden && (input.line.is_some() || coming);
        let (presence, seconds) = if words { (0.0, 0.3) } else { (1.0, 1.2) };
        towards(&mut self.presence, presence, seconds);
        let seconds = if audio.bass > self.swell { 0.3 } else { 0.8 };
        towards(&mut self.swell, audio.bass, seconds);

        if self.song != input.song {
            self.song = input.song;
            self.beats = (input.song % 97) as usize * BEATS;
        }
        for ripple in &mut self.ripples {
            ripple[0] = (ripple[0] + step).min(RIPPLE_SECONDS);
        }
        if audio.onset {
            self.beats += 1;
            let strength = 0.4 + 0.6 * audio.bass.max(audio.loudness);
            self.ripples[self.beats % RIPPLES] = [0.0, strength, 0.0, 0.0];
        }
        // A heavy, gentle spring, so it starts and stops slowly.
        let goal = PLACES[self.beats / BEATS % PLACES.len()];
        for axis in 0..2 {
            let pull = 5.0 * (goal[axis] - self.cross[axis]) - 4.5 * self.speed[axis];
            self.speed[axis] += pull * step;
            self.cross[axis] += self.speed[axis] * step;
        }
        let [hidden, shown] = LINES;
        let pool = (0.012 + 0.05 * self.swell) * (0.35 + 0.65 * self.presence);
        Uniforms {
            size,
            time: input.time % 1000.0,
            lines: hidden + (shown - hidden) * self.presence,
            dark: with(DARK, pool),
            pale: with(PALE, 1.0),
            cross: [self.cross[0], self.cross[1], 0.0, 0.0],
            ripples: self.ripples,
        }
    }
}

impl Scene for MidnightScene {
    fn name(&self) -> &'static str {
        "Midnight"
    }

    fn style(&self) -> Style {
        Style::Angles
    }

    fn lively(&self) -> f32 {
        0.5
    }

    fn draw(&mut self, input: &SceneInput, canvas: &Canvas, text: &mut TextRenderer) {
        let uniforms = self.follow(input, canvas.size);
        let bytes = bytemuck::bytes_of(&uniforms);
        canvas.queue.write_buffer(&self.uniforms, 0, bytes);
        canvas.pass("midnight", Some(DARK), |pass| {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.draw(0..3, 0..1);
        });
        let words = self
            .words
            .perform(input, &LOOK, canvas.size, &mut text.fonts);
        text.draw(canvas, words);
    }

    fn ink(&self, _: f32) -> [f32; 3] {
        PALE
    }
}
