//! Choosing a graphics card and opening it.

pub type Error = Box<dyn std::error::Error>;

/// Which graphics card to use on a PC that has two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    Integrated,
    Dedicated,
}

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

impl Gpu {
    pub fn open(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface>,
        preference: Preference,
    ) -> Result<Self, Error> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: match preference {
                Preference::Integrated => wgpu::PowerPreference::LowPower,
                Preference::Dedicated => wgpu::PowerPreference::HighPerformance,
            },
            compatible_surface: surface,
            ..Default::default()
        }))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }

    pub fn name(&self) -> String {
        self.adapter.get_info().name
    }
}

/// Something to draw on.
#[derive(Clone, Copy)]
pub struct Canvas<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub view: &'a wgpu::TextureView,
    /// Pixels.
    pub size: [f32; 2],
    /// How large to draw what is behind the words, up to 1. See `Backdrop`.
    pub detail: f32,
}

impl Canvas<'_> {
    /// Draws one layer over what is there, or over `background` if given.
    pub fn pass(
        &self,
        label: &str,
        background: Option<[f32; 3]>,
        draw: impl FnOnce(&mut wgpu::RenderPass),
    ) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: match background.map(|colour| colour.map(f64::from)) {
                        Some([r, g, b]) => wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        None => wgpu::LoadOp::Load,
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        draw(&mut pass);
        drop(pass);
        self.queue.submit([encoder.finish()]);
    }
}
