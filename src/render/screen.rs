//! The part of the GPU setup that shows frames in a window.

use std::sync::Arc;
use std::time::Instant;

use winit::window::Window;

use super::flash::FlashLimiter;
use super::gpu::{self, Error, Gpu, Preference};

pub struct Screen {
    pub gpu: Gpu,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    limiter: FlashLimiter,
    presented_at: Instant,
}

/// A frame waiting to be shown. Only `Screen::present` can do that.
pub struct Frame(wgpu::SurfaceTexture);

pub enum Acquired {
    Frame(Frame),
    TryLater,
}

impl Screen {
    pub fn new(
        window: Arc<Window>,
        size: [u32; 2],
        preference: Preference,
        uncapped: bool,
    ) -> Result<Self, Error> {
        let instance = gpu::instance();
        let surface = instance.create_surface(window.clone())?;
        let gpu = Gpu::open(instance, Some(&surface), preference)?;
        let [width, height] = size.map(|side| side.max(1));
        let mut config = surface
            .get_default_config(&gpu.adapter, width, height)
            .ok_or("this graphics card can't draw to the window")?;
        let formats = surface.get_capabilities(&gpu.adapter).formats;
        config.format = formats
            .into_iter()
            .find(|format| {
                use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
                matches!(format, Bgra8Unorm | Rgba8Unorm)
            })
            .ok_or("this graphics card has no ordinary colours for the window")?;
        // Finished pictures are copied in by the flash limiter.
        config.usage |= wgpu::TextureUsages::COPY_DST;
        config.present_mode = if uncapped {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::AutoVsync
        };
        // Fewer frames waiting in line means the visuals follow the sound sooner.
        config.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.device, &config);
        Ok(Self {
            limiter: FlashLimiter::new(&gpu.device, config.format, [width, height]),
            presented_at: Instant::now(),
            gpu,
            window,
            surface,
            config,
        })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    pub fn size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }

    pub fn resize(&mut self, [width, height]: [u32; 2]) {
        if self.size() != [width, height] {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.gpu.device, &self.config);
            self.limiter.resize(&self.gpu.device, [width, height]);
        }
    }

    /// Where to draw.
    pub fn canvas(&self) -> wgpu::TextureView {
        self.limiter.canvas()
    }

    /// Puts what has been drawn on screen, held back if it would flash.
    pub fn present(&mut self, Frame(frame): Frame) {
        let now = Instant::now();
        let seconds = (now - self.presented_at).as_secs_f32();
        self.presented_at = now;
        let Gpu { device, queue, .. } = &self.gpu;
        self.limiter.show(device, queue, seconds, &frame.texture);
        queue.present(frame);
    }

    /// Waits for the next frame to draw into.
    pub fn acquire(&mut self) -> Result<Acquired, Error> {
        use wgpu::CurrentSurfaceTexture::{
            Lost, Occluded, Outdated, Suboptimal, Success, Timeout, Validation,
        };
        match self.surface.get_current_texture() {
            Success(frame) | Suboptimal(frame) => Ok(Acquired::Frame(Frame(frame))),
            Timeout | Occluded => Ok(Acquired::TryLater),
            Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                Ok(Acquired::TryLater)
            }
            Lost => {
                self.surface = self.gpu.instance.create_surface(self.window.clone())?;
                self.surface.configure(&self.gpu.device, &self.config);
                Ok(Acquired::TryLater)
            }
            Validation => Err("the graphics card refused to give a frame".into()),
        }
    }
}
