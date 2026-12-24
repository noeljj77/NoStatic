//! The graphics card's side of the rain: its pictures, and the order they are
//! made in.

use bytemuck::{Pod, Zeroable};
use wgpu::BindingResource::{Sampler, TextureView};

use super::city::{Light, MOST_LIGHTS};
use super::drops::{MOST_DROPS, MOST_TRACKS};
use super::fog;
use crate::render::gpu::Canvas;

/// The city is drawn this tall. It is out of focus, so more would be wasted.
const CITY_TALL: f32 = 288.0;
/// Room for real light, which goes far above 1.
const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const TRACKS: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;

/// The same as in `rain_city.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct CityUniforms {
    pub sky: [f32; 4],
    pub haze: [f32; 4],
    pub street: [f32; 4],
    pub horizon: [f32; 4],
}

/// The same as in `rain_glass.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct GlassUniforms {
    pub size: [f32; 2],
    pub time: f32,
    pub words: f32,
    pub fog: [f32; 4],
    pub pale: [f32; 4],
    pub warm: [f32; 4],
    pub limit: [f32; 4],
}

/// A piece of cleared track.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct TrackInstance {
    pub ends: [f32; 4],
    pub state: [f32; 4],
    pub lit: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct DropInstance {
    pub place: [f32; 4],
    pub state: [f32; 4],
}

/// Everything for one frame.
pub struct Frame<'a> {
    pub city: CityUniforms,
    pub glass: GlassUniforms,
    pub lights: &'a [Light],
    pub tracks: &'a [TrackInstance],
    pub drops: &'a [DropInstance],
}

pub struct Rain {
    sky: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    shrink: wgpu::RenderPipeline,
    across: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    track: wgpu::RenderPipeline,
    window: wgpu::RenderPipeline,
    drop: wgpu::RenderPipeline,
    city_uniforms: wgpu::Buffer,
    glass_uniforms: wgpu::Buffer,
    lights: wgpu::Buffer,
    tracks: wgpu::Buffer,
    drops: wgpu::Buffer,
    sampler: wgpu::Sampler,
    repeating: wgpu::Sampler,
    beads: wgpu::TextureView,
    sky_bindings: wgpu::BindGroup,
    light_bindings: wgpu::BindGroup,
    track_bindings: wgpu::BindGroup,
    format: wgpu::TextureFormat,
    pictures: Option<Pictures>,
}

/// The pictures that depend on the size of the canvas.
struct Pictures {
    size: [f32; 2],
    city: wgpu::TextureView,
    small: wgpu::TextureView,
    half_soft: wgpu::TextureView,
    soft: wgpu::TextureView,
    tracks: wgpu::TextureView,
    words: wgpu::TextureView,
    shrink: wgpu::BindGroup,
    across: wgpu::BindGroup,
    down: wgpu::BindGroup,
    window: wgpu::BindGroup,
    drop: wgpu::BindGroup,
}

/// How a pipeline puts its colours over what is there.
const ADD: wgpu::BlendState = blending(
    wgpu::BlendFactor::One,
    wgpu::BlendFactor::One,
    wgpu::BlendOperation::Add,
);
const BRIGHTEST: wgpu::BlendState = blending(
    wgpu::BlendFactor::One,
    wgpu::BlendFactor::One,
    wgpu::BlendOperation::Max,
);

const fn blending(
    src_factor: wgpu::BlendFactor,
    dst_factor: wgpu::BlendFactor,
    operation: wgpu::BlendOperation,
) -> wgpu::BlendState {
    let part = wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    wgpu::BlendState {
        color: part,
        alpha: part,
    }
}

/// What makes one pipeline different from another.
struct Recipe<'a> {
    shader: &'a wgpu::ShaderModule,
    vertex: &'a str,
    fragment: &'a str,
    /// Bytes for each thing drawn, and what is in them. None for a whole screen.
    each: Option<(u64, &'a [wgpu::VertexAttribute])>,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
}

impl Recipe<'_> {
    fn make(self, device: &wgpu::Device) -> wgpu::RenderPipeline {
        let layout = self
            .each
            .map(|(array_stride, attributes)| wgpu::VertexBufferLayout {
                array_stride,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(self.fragment),
            layout: None,
            vertex: wgpu::VertexState {
                module: self.shader,
                entry_point: Some(self.vertex),
                compilation_options: Default::default(),
                buffers: if layout.is_some() {
                    std::slice::from_ref(&layout)
                } else {
                    &[]
                },
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: self.shader,
                entry_point: Some(self.fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend: self.blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

impl Rain {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let city =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/rain_city.wgsl"));
        let glass =
            device.create_shader_module(wgpu::include_wgsl!("../../../shaders/rain_glass.wgsl"));
        let copy = |fragment| {
            let recipe = Recipe {
                shader: &city,
                vertex: "whole",
                fragment,
                each: None,
                format: LIGHT,
                blend: None,
            };
            recipe.make(device)
        };
        let sky = copy("sky");
        let light = Recipe {
            shader: &city,
            vertex: "light_vertex",
            fragment: "light_fragment",
            each: Some((
                size_of::<Light>() as u64,
                &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
            )),
            format: LIGHT,
            blend: Some(ADD),
        }
        .make(device);
        let track = Recipe {
            shader: &glass,
            vertex: "track_vertex",
            fragment: "track_fragment",
            each: Some((
                size_of::<TrackInstance>() as u64,
                &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32],
            )),
            format: TRACKS,
            blend: Some(BRIGHTEST),
        }
        .make(device);
        let window = Recipe {
            shader: &glass,
            vertex: "whole",
            fragment: "window",
            each: None,
            format,
            blend: None,
        }
        .make(device);
        let drop = Recipe {
            shader: &glass,
            vertex: "drop_vertex",
            fragment: "drop_fragment",
            each: Some((
                size_of::<DropInstance>() as u64,
                &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
            )),
            format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        }
        .make(device);

        let buffer = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let (uniform, vertex) = (wgpu::BufferUsages::UNIFORM, wgpu::BufferUsages::VERTEX);
        let city_uniforms = buffer("rain city", size_of::<CityUniforms>(), uniform);
        let glass_uniforms = buffer("rain glass", size_of::<GlassUniforms>(), uniform);
        let sampler = |mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            })
        };
        Self {
            sky_bindings: bind(device, &sky, 0, &[(0, city_uniforms.as_entire_binding())]),
            light_bindings: bind(device, &light, 0, &[(0, city_uniforms.as_entire_binding())]),
            track_bindings: bind(
                device,
                &track,
                0,
                &[(0, glass_uniforms.as_entire_binding())],
            ),
            sky,
            light,
            shrink: copy("shrink"),
            across: copy("soften_across"),
            down: copy("soften_down"),
            track,
            window,
            drop,
            city_uniforms,
            glass_uniforms,
            lights: buffer("rain lights", MOST_LIGHTS * size_of::<Light>(), vertex),
            tracks: buffer(
                "rain tracks",
                MOST_TRACKS * size_of::<TrackInstance>(),
                vertex,
            ),
            drops: buffer("rain drops", MOST_DROPS * size_of::<DropInstance>(), vertex),
            sampler: sampler(wgpu::AddressMode::MirrorRepeat),
            repeating: sampler(wgpu::AddressMode::Repeat),
            beads: beads(device, queue),
            format,
            pictures: None,
        }
    }

    /// Draws everything that the window needs, and gives back an empty picture
    /// to write the words in.
    pub fn prepare(&mut self, canvas: &Canvas, frame: &Frame) -> wgpu::TextureView {
        if self
            .pictures
            .as_ref()
            .is_none_or(|pictures| pictures.size != canvas.size)
        {
            self.pictures = Some(self.make_pictures(canvas.device, canvas.size));
        }
        let pictures = self.pictures.as_ref().expect("just made");
        let queue = canvas.queue;
        queue.write_buffer(&self.city_uniforms, 0, bytemuck::bytes_of(&frame.city));
        queue.write_buffer(&self.glass_uniforms, 0, bytemuck::bytes_of(&frame.glass));
        queue.write_buffer(&self.lights, 0, bytemuck::cast_slice(frame.lights));
        queue.write_buffer(&self.tracks, 0, bytemuck::cast_slice(frame.tracks));
        queue.write_buffer(&self.drops, 0, bytemuck::cast_slice(frame.drops));

        let mut encoder = canvas.device.create_command_encoder(&Default::default());
        {
            let mut pass = begin(&mut encoder, "rain city", &pictures.city);
            pass.set_pipeline(&self.sky);
            pass.set_bind_group(0, &self.sky_bindings, &[]);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.light);
            pass.set_bind_group(0, &self.light_bindings, &[]);
            pass.set_vertex_buffer(0, self.lights.slice(..));
            pass.draw(0..4, 0..frame.lights.len() as u32);
        }
        let copies = [
            (&self.shrink, &pictures.shrink, &pictures.small),
            (&self.across, &pictures.across, &pictures.half_soft),
            (&self.down, &pictures.down, &pictures.soft),
        ];
        for (pipeline, bindings, view) in copies {
            let mut pass = begin(&mut encoder, "rain copy", view);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = begin(&mut encoder, "rain tracks", &pictures.tracks);
            pass.set_pipeline(&self.track);
            pass.set_bind_group(0, &self.track_bindings, &[]);
            pass.set_vertex_buffer(0, self.tracks.slice(..));
            pass.draw(0..4, 0..frame.tracks.len() as u32);
        }
        if frame.glass.words > 0.0 {
            begin(&mut encoder, "rain words", &pictures.words);
        }
        queue.submit([encoder.finish()]);
        pictures.words.clone()
    }

    /// Puts it all together on the canvas.
    pub fn finish(&self, canvas: &Canvas, drops: usize) {
        let Some(pictures) = &self.pictures else {
            return;
        };
        canvas.pass("rain glass", Some([0.0; 3]), |pass| {
            pass.set_pipeline(&self.window);
            pass.set_bind_group(0, &pictures.window, &[]);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.drop);
            pass.set_bind_group(0, &pictures.drop, &[]);
            pass.set_vertex_buffer(0, self.drops.slice(..));
            pass.draw(0..4, 0..drops as u32);
        });
    }

    fn make_pictures(&self, device: &wgpu::Device, size: [f32; 2]) -> Pictures {
        let make = |label, format, [width, height]: [f32; 2]| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: (width.round() as u32).max(1),
                    height: (height.round() as u32).max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            texture.create_view(&Default::default())
        };
        let wide = (size[0] / size[1]).clamp(0.2, 5.0);
        let city_size = [CITY_TALL * wide, CITY_TALL];
        let city = make("rain city", LIGHT, city_size);
        let quarter = city_size.map(|side| side / 4.0);
        let small = make("rain small city", LIGHT, quarter);
        let half_soft = make("rain half soft city", LIGHT, quarter);
        let soft = make("rain soft city", LIGHT, quarter);
        let tracks = make("rain tracks", TRACKS, size.map(|side| side / 2.0));
        let words = make("rain words", self.format, size);

        let copy = |pipeline, from| {
            let entries = [(0, Sampler(&self.sampler)), (1, TextureView(from))];
            bind(device, pipeline, 1, &entries)
        };
        let uniforms = || (0, self.glass_uniforms.as_entire_binding());
        Pictures {
            size,
            shrink: copy(&self.shrink, &city),
            across: copy(&self.across, &small),
            down: copy(&self.down, &half_soft),
            window: bind(
                device,
                &self.window,
                0,
                &[
                    uniforms(),
                    (1, Sampler(&self.sampler)),
                    (2, Sampler(&self.repeating)),
                    (3, TextureView(&city)),
                    (5, TextureView(&soft)),
                    (6, TextureView(&self.beads)),
                    (7, TextureView(&tracks)),
                    (8, TextureView(&words)),
                ],
            ),
            drop: bind(
                device,
                &self.drop,
                0,
                &[
                    uniforms(),
                    (1, Sampler(&self.sampler)),
                    (4, TextureView(&small)),
                    (5, TextureView(&soft)),
                    (8, TextureView(&words)),
                ],
            ),
            city,
            small,
            half_soft,
            soft,
            tracks,
            words,
        }
    }
}

/// Starts drawing on an empty picture.
fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    group: u32,
    entries: &[(u32, wgpu::BindingResource)],
) -> wgpu::BindGroup {
    let entries: Vec<_> = entries
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rain"),
        layout: &pipeline.get_bind_group_layout(group),
        entries: &entries,
    })
}

fn beads(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let side = fog::SIDE as u32;
    let extent = wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rain beads"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(side * 4),
        rows_per_image: None,
    };
    queue.write_texture(texture.as_image_copy(), &fog::make(), layout, extent);
    texture.create_view(&Default::default())
}
