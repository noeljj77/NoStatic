//! Stops anything on screen from flashing too fast. See `shaders/flash.wgsl`.
//!
//! Flashing lights can cause seizures. Everything is drawn onto a canvas that
//! only this can put on screen, so no scene can get around it.

/// Cells across and down. The same as in the shader.
const GRID: [u32; 2] = [64, 36];
/// Bytes the shader keeps for each cell.
const CELL: u64 = 68;
/// Larger areas that are followed as well.
const AREAS: u32 = 683;
/// Bytes for what a frame would do to one cell.
const SUMMARY: u64 = 32;

pub struct FlashLimiter {
    format: wgpu::TextureFormat,
    measure: wgpu::ComputePipeline,
    measure_areas: wgpu::ComputePipeline,
    soften: wgpu::ComputePipeline,
    show: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    cells: wgpu::Buffer,
    amounts: wgpu::Buffer,
    summaries: wgpu::Buffer,
    areas: wgpu::Buffer,
    area_amounts: wgpu::Buffer,
    spread: wgpu::TextureView,
    sampler: wgpu::Sampler,
    pictures: Pictures,
}

struct Pictures {
    /// What the scenes drew.
    canvas: wgpu::Texture,
    /// What was last put on screen.
    shown: wgpu::Texture,
    /// Where the next picture for the screen is made.
    next: wgpu::Texture,
}

impl Pictures {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, [width, height]: [u32; 2]) -> Self {
        let make = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[format.add_srgb_suffix()],
                texture_binding_view_dimension: None,
            })
        };
        Self {
            canvas: make("canvas"),
            shown: make("shown"),
            next: make("next"),
        }
    }
}

impl FlashLimiter {
    /// `format` is the screen's, and must not be an sRGB one.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: [u32; 2]) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("../../shaders/flash.wgsl"));
        let compute = |entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let show = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("flash limiter"),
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
                targets: &[(); 2].map(|_| Some(format.add_srgb_suffix().into())),
            }),
            multiview_mask: None,
            cache: None,
        });
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let count = (GRID[0] * GRID[1]) as u64;
        let storage = wgpu::BufferUsages::STORAGE;
        let uniform = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
        let spread = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("flash amounts"),
            size: wgpu::Extent3d {
                width: GRID[0],
                height: GRID[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            format,
            measure: compute("measure"),
            measure_areas: compute("measure_areas"),
            soften: compute("soften"),
            show,
            frame: buffer("flash frame", 16, uniform),
            cells: buffer("flash cells", count * CELL, storage),
            amounts: buffer("flash amounts", count * 4, storage),
            summaries: buffer("flash summaries", count * SUMMARY, storage),
            areas: buffer("flash areas", AREAS as u64 * CELL, storage),
            area_amounts: buffer("flash area amounts", AREAS as u64 * 4, storage),
            spread: spread.create_view(&Default::default()),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            pictures: Pictures::new(device, format, size),
        }
    }

    /// Where to draw the next picture.
    pub fn canvas(&self) -> wgpu::TextureView {
        self.pictures.canvas.create_view(&Default::default())
    }

    /// What was shown before is kept, so changing size can't hide a flash.
    pub fn resize(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let mut pictures = Pictures::new(device, self.format, size);
        std::mem::swap(&mut pictures.shown, &mut self.pictures.shown);
        self.pictures = pictures;
    }

    /// Puts the canvas onto `screen`, which must be the same size and allow sRGB
    /// views, as far as is
    /// safe. `seconds` is the time since the last picture.
    pub fn show(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        seconds: f32,
        screen: &wgpu::Texture,
    ) {
        queue.write_buffer(
            &self.frame,
            0,
            bytemuck::cast_slice(&[seconds, 0.0, 0.0, 0.0]),
        );
        // Blending has to happen in real light, not in the screen's numbers.
        let light = |texture: &wgpu::Texture| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(self.format.add_srgb_suffix()),
                ..Default::default()
            })
        };
        let (canvas, shown) = (light(&self.pictures.canvas), light(&self.pictures.shown));
        let next = light(&self.pictures.next);
        use wgpu::BindingResource::{Sampler, TextureView};
        let measure = bind(
            device,
            self.measure.get_bind_group_layout(0),
            &[
                (0, self.frame.as_entire_binding()),
                (1, Sampler(&self.sampler)),
                (2, TextureView(&canvas)),
                (3, TextureView(&shown)),
                (4, self.cells.as_entire_binding()),
                (5, self.amounts.as_entire_binding()),
                (8, self.summaries.as_entire_binding()),
            ],
        );
        let measure_areas = bind(
            device,
            self.measure_areas.get_bind_group_layout(0),
            &[
                (0, self.frame.as_entire_binding()),
                (8, self.summaries.as_entire_binding()),
                (9, self.areas.as_entire_binding()),
                (10, self.area_amounts.as_entire_binding()),
            ],
        );
        let soften = bind(
            device,
            self.soften.get_bind_group_layout(0),
            &[
                (5, self.amounts.as_entire_binding()),
                (6, TextureView(&self.spread)),
                (10, self.area_amounts.as_entire_binding()),
            ],
        );
        let show = bind(
            device,
            self.show.get_bind_group_layout(0),
            &[
                (1, Sampler(&self.sampler)),
                (2, TextureView(&canvas)),
                (3, TextureView(&shown)),
                (7, TextureView(&self.spread)),
            ],
        );

        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let cells = [GRID[0] / 8, GRID[1] / 4];
        for (pipeline, bindings, [across, down]) in [
            (&self.measure, &measure, cells),
            (&self.measure_areas, &measure_areas, [AREAS.div_ceil(32), 1]),
            (&self.soften, &soften, cells),
        ] {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bindings, &[]);
            pass.dispatch_workgroups(across, down, 1);
        }
        drop(pass);
        let screen = light(screen);
        let target = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flash limiter"),
            color_attachments: &[target(&screen), target(&next)],
            ..Default::default()
        });
        pass.set_pipeline(&self.show);
        pass.set_bind_group(0, &show, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        queue.submit([encoder.finish()]);
        std::mem::swap(&mut self.pictures.shown, &mut self.pictures.next);
        if self.pictures.next.size() != self.pictures.shown.size() {
            let size = self.pictures.shown.size();
            let size = [size.width, size.height];
            self.pictures.next = Pictures::new(device, self.format, size).next;
        }
    }
}

fn bind(
    device: &wgpu::Device,
    layout: wgpu::BindGroupLayout,
    entries: &[(u32, wgpu::BindingResource)],
) -> wgpu::BindGroup {
    let mut bound = Vec::new();
    for (binding, resource) in entries {
        bound.push(wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("flash limiter"),
        layout: &layout,
        entries: &bound,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::render::gpu::{Canvas, Gpu, Preference, instance};
    use crate::render::offscreen::{FORMAT, Offscreen};
    use crate::render::quads::{Quad, QuadRenderer};

    pub const SIZE: [u32; 2] = [256, 144];
    pub const FPS: usize = 60;
    pub const SECONDS: usize = 2;
    /// Pixels along each side of the squares that are checked.
    const BLOCK: usize = 16;
    const WHITE: [f32; 3] = [1.0; 3];
    const BLACK: [f32; 3] = [0.0; 3];
    const RED: [f32; 3] = [1.0, 0.0, 0.0];

    pub type Level = fn([f32; 3]) -> f32;

    pub fn light([r, g, b]: [f32; 3]) -> f32 {
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub fn redness([r, g, b]: [f32; 3]) -> f32 {
        (r - g - b).max(0.0)
    }

    fn quad(place: [f32; 4], [r, g, b]: [f32; 3]) -> Quad {
        Quad {
            place,
            colour: [r, g, b, 1.0],
        }
    }

    fn whole(colour: [f32; 3]) -> Vec<Quad> {
        vec![quad([0.0, 0.0, 256.0, 144.0], colour)]
    }

    /// Runs a picture through the limiter. Returns every frame that was shown.
    fn run(mut picture: impl FnMut(usize) -> Vec<Quad>) -> Vec<Vec<u8>> {
        // The test machine has no graphics card, but Windows has a software one.
        let gpu = Gpu::open(instance(), None, Preference::Integrated).unwrap();
        let (device, queue) = (&gpu.device, &gpu.queue);
        let screen = Offscreen::new(device, SIZE[0], SIZE[1]);
        let mut quads = QuadRenderer::new(device, FORMAT);
        let mut limiter = FlashLimiter::new(device, FORMAT, SIZE);
        let size = SIZE.map(|side| side as f32);
        let mut frame = |index| {
            let view = limiter.canvas();
            let canvas = Canvas {
                device,
                queue,
                view: &view,
                size,
                detail: 1.0,
            };
            quads.draw(&canvas, BLACK, &picture(index));
            limiter.show(device, queue, 1.0 / FPS as f32, screen.texture());
            screen.read(&gpu).unwrap()
        };
        (0..FPS * SECONDS).map(&mut frame).collect()
    }

    /// The most flashes in any one second, anywhere on screen. This is written
    /// separately from the shader on purpose, following the usual guideline: a
    /// flash is a rise and a fall, or a fall and a rise, of 10% or more.
    pub fn most_flashes(frames: &[Vec<u8>], level: Level, step: f32) -> f32 {
        const TILE: usize = BLOCK / 2;
        let [width, height] = SIZE.map(|side| side as usize);
        let linear: Vec<f32> = (0..256).map(|i| (i as f32 / 255.0).powf(2.2)).collect();
        let across = width / TILE;
        let tiles = |frame: &Vec<u8>| {
            let mut tiles = vec![0.0f32; across * height / TILE];
            for (at, pixel) in frame.as_chunks::<4>().0.iter().enumerate() {
                let tile = at / width / TILE * across + at % width / TILE;
                let [r, g, b, _] = pixel.map(|byte| linear[byte as usize]);
                tiles[tile] += level([r, g, b]) / (BLOCK * BLOCK) as f32;
            }
            tiles
        };
        let frames: Vec<Vec<f32>> = frames.iter().map(tiles).collect();
        let mut most = 0;
        // Overlapping squares, so none of them lines up with the limiter's cells.
        for top in 0..height / TILE - 1 {
            for left in 0..across - 1 {
                let at = top * across + left;
                let mean = |t: &Vec<f32>| t[at] + t[at + 1] + t[at + across] + t[at + across + 1];
                let levels: Vec<f32> = frames.iter().map(mean).collect();
                let changes = changes(&levels, step);
                let within = |from: usize| {
                    let recent = |at: &&usize| (from..from + FPS).contains(at);
                    changes.iter().filter(recent).count()
                };
                most = most.max(changes.iter().map(|at| within(*at)).max().unwrap_or(0));
            }
        }
        most as f32 / 2.0
    }

    /// The frames where the level turned round and moved at least `step`.
    fn changes(levels: &[f32], step: f32) -> Vec<usize> {
        let (mut low, mut high, mut rising) = (levels[0], levels[0], None);
        let mut changes = Vec::new();
        for (index, level) in levels.iter().enumerate() {
            (low, high) = (low.min(*level), high.max(*level));
            let rose = rising != Some(true) && level - low >= step;
            let fell = rising != Some(false) && high - level >= step;
            if rose || fell {
                changes.push(index);
                rising = Some(rose);
                (low, high) = (*level, *level);
            }
        }
        changes
    }

    fn check(name: &str, picture: impl Fn(usize) -> Vec<Quad>) {
        let frames = run(picture);
        let flashes = most_flashes(&frames, light, 0.1);
        assert!(flashes <= 3.0, "{name}: {flashes} flashes in a second");
        let flashes = most_flashes(&frames, redness, 0.1);
        assert!(flashes <= 2.0, "{name}: {flashes} red flashes in a second");
    }

    #[test]
    fn counts_flashes_correctly() {
        let strobe: Vec<f32> = (0..60).map(|i| (i / 6 % 2) as f32).collect();
        assert_eq!(changes(&strobe, 0.1).len(), 9);
        assert!(changes(&[0.5, 0.55, 0.5, 0.55], 0.1).is_empty());
    }

    #[test]
    fn stops_a_strobe_of_the_whole_screen() {
        for frames in [1, 2, 3, 5, 8] {
            let strobe = |i: usize| {
                if (i / frames).is_multiple_of(2) {
                    WHITE
                } else {
                    BLACK
                }
            };
            check(&format!("every {frames} frames"), |i| whole(strobe(i)));
        }
    }

    #[test]
    fn stops_a_strobe_of_part_of_the_screen() {
        let on = |i: usize| i.is_multiple_of(4) || i % 4 == 1;
        check("small square", |i| {
            let square = quad([101.0, 53.0, 23.0, 23.0], WHITE);
            if on(i) { vec![square] } else { Vec::new() }
        });
        check("halves taking turns", |i| {
            let left = if on(i) { 0.0 } else { 128.0 };
            vec![quad([left, 0.0, 128.0, 144.0], WHITE)]
        });
        check("squares taking turns", |i| {
            let squares = (0..16 * 9).filter(|n| (n % 16 + n / 16) % 2 == on(i) as usize);
            let place = |n: usize| [(n % 16) as f32 * 16.0, (n / 16) as f32 * 16.0, 16.0, 16.0];
            squares.map(|n| quad(place(n), WHITE)).collect()
        });
        check("bars rushing past", |i| {
            let bar = |n: usize| (n * 64 + i * 11) as f32 % 320.0 - 32.0;
            (0..5)
                .map(|n| quad([bar(n), 0.0, 32.0, 144.0], WHITE))
                .collect()
        });
    }

    #[test]
    fn stops_smooth_and_faint_flashing() {
        let wave = |i: usize| (i as f32 / FPS as f32 * 6.0 * std::f32::consts::TAU).sin();
        check("wave", |i| whole([0.5 + 0.5 * wave(i); 3]));
        check("faint", |i| whole([0.7 + 0.12 * wave(i); 3]));
    }

    #[test]
    fn stops_red_flashing_sooner() {
        let on = |i: usize| (i / 5).is_multiple_of(2);
        check("red and black", |i| whole(if on(i) { RED } else { BLACK }));
        let blue = [0.0, 0.0, 1.0];
        check("red and blue", |i| whole(if on(i) { RED } else { blue }));
        let teal = [0.0, 0.5, 0.5];
        check("red and teal", |i| whole(if on(i) { RED } else { teal }));
    }

    #[test]
    fn leaves_ordinary_pictures_alone() {
        // One beat a second: up for a moment, then down.
        let wanted = |i: usize| if i % FPS < 12 { 204u8 } else { 51 };
        let frames = run(|i| whole([wanted(i) as f32 / 255.0; 3]));
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(frame[..3], [wanted(index); 3], "frame {index}");
        }
    }

    #[test]
    fn lets_the_picture_through_again_afterwards() {
        let strobe = |i: usize| if i.is_multiple_of(2) { WHITE } else { BLACK };
        let frames = run(|i| whole(if i < FPS { strobe(i) } else { [0.6; 3] }));
        assert_eq!(frames.last().unwrap()[..3], [153; 3]);
    }
}
