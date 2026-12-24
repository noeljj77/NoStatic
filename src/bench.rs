//! Measures how long each scene takes to draw, without a window.

use std::time::{Duration, Instant};

use crate::audio::AudioFrame;
use crate::lyrics::timing::{self, Script};
use crate::lyrics::{Lyrics, lrc};
use crate::render::flash::FlashLimiter;
use crate::render::gpu::{self, Canvas, Error, Gpu, Preference};
use crate::render::offscreen::{self, Offscreen};
use crate::render::text::TextRenderer;
use crate::scenes::{SCENES, Scene, SceneInput};

const SIZE: [u32; 2] = [1920, 1080];
const LYRICS: &str = include_str!("../tests/demo.lrc");
const FRAME: f32 = 1.0 / 60.0;
/// Frames before measuring, so that everything has been made and has settled.
const WARM_UP: usize = 120;
/// Frames drawn in one go. Enough to keep the graphics card busy.
const FRAMES: usize = 24;
const ROUNDS: usize = 21;
/// A slow graphics card gets fewer rounds than that.
const LONGEST: Duration = Duration::from_secs(40);

/// A scene playing a song of its own.
struct Run {
    scene: Box<dyn Scene>,
    text: TextRenderer,
    script: Script,
    frame: usize,
}

impl Run {
    fn draw(&mut self, canvas: &Canvas) {
        self.frame += 1;
        let time = self.frame as f32 * FRAME;
        let (line, next) = timing::at(&self.script, time as f64);
        // Two beats a second.
        let since_beat = self.frame % 30;
        let input = SceneInput {
            time,
            audio: AudioFrame {
                bass: 0.6,
                mids: 0.5,
                highs: 0.4,
                loudness: 0.6,
                beat: (-(since_beat as f32) * FRAME / 0.15).exp(),
                onset: since_beat == 0,
                energy: 0.7,
                silent: false,
            },
            style: self.scene.style(),
            position: time as f64,
            line,
            next,
            ..SceneInput::default()
        };
        self.scene.draw(&input, canvas, &mut self.text);
    }
}

pub fn run(preference: Preference) -> Result<(), Error> {
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let picture = Offscreen::new(device, SIZE[0], SIZE[1]);
    let mut limiter = FlashLimiter::new(device, offscreen::FORMAT, SIZE);
    let canvas = Canvas {
        device,
        queue,
        view: &limiter.canvas(),
        size: SIZE.map(|side| side as f32),
    };
    let lyrics = lrc::parse(LYRICS).ok_or("the demo lyrics are broken")?;
    // Each scene twice: with words, then without.
    let mut runs = Vec::new();
    for make in SCENES {
        for lyrics in [&lyrics, &Lyrics::default()] {
            runs.push(Run {
                scene: make(device, queue, offscreen::FORMAT),
                text: TextRenderer::new(device, offscreen::FORMAT),
                script: timing::script(lyrics),
                frame: 0,
            });
        }
    }
    for run in &mut runs {
        measure(&gpu, WARM_UP, || run.draw(&canvas))?;
    }
    let mut show = || limiter.show(device, queue, FRAME, picture.texture());
    measure(&gpu, WARM_UP, &mut show)?;

    // Taking turns, so another program using the graphics card for a moment
    // can't make one scene look slower than the others.
    let mut times = vec![Vec::new(); runs.len()];
    let mut limiter_times = Vec::new();
    let started = Instant::now();
    while limiter_times.len() < ROUNDS && (limiter_times.is_empty() || started.elapsed() < LONGEST)
    {
        for (run, times) in runs.iter_mut().zip(&mut times) {
            times.push(measure(&gpu, FRAMES, || run.draw(&canvas))?);
        }
        limiter_times.push(measure(&gpu, FRAMES, &mut show)?);
    }

    println!("{}, {} x {}", gpu.name(), SIZE[0], SIZE[1]);
    println!(
        "Milliseconds for each frame, the median of {} rounds\n",
        limiter_times.len()
    );
    println!("{:<14}{:>12}{:>15}", "", "with words", "without words");
    for (runs, times) in runs.chunks(2).zip(times.chunks_mut(2)) {
        let [with, without] = [0, 1].map(|index| median(&mut times[index]));
        println!("{:<14}{with:>12.2}{without:>15.2}", runs[0].scene.name());
    }
    println!(
        "{:<14}{:>12.2}",
        "Flash limiter",
        median(&mut limiter_times)
    );
    Ok(())
}

/// Average milliseconds for each frame, until the graphics card has finished.
fn measure(gpu: &Gpu, frames: usize, mut draw: impl FnMut()) -> Result<f32, Error> {
    let started = Instant::now();
    for _ in 0..frames {
        draw();
    }
    gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    })?;
    Ok(started.elapsed().as_secs_f32() * 1000.0 / frames as f32)
}

fn median(times: &mut [f32]) -> f32 {
    times.sort_by(f32::total_cmp);
    times[times.len() / 2]
}
