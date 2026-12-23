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
