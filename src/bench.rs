//! Measures how long each scene takes to draw, without a window.

use std::time::{Duration, Instant};

use crate::audio::AudioFrame;
use crate::lyrics::timing::{self, Script};
use crate::lyrics::{Lyrics, lrc};
use crate::render::fade::Fade;
use crate::render::flash::FlashLimiter;
use crate::render::gpu::{self, Canvas, Error, Gpu, Preference};
use crate::render::offscreen::{self, Offscreen};
use crate::render::text::TextRenderer;
use crate::scenes::{SCENES, Scene, SceneInput, Stage};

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
    detail: f32,
    frame: usize,
}

impl Run {
    fn draw(&mut self, canvas: &Canvas) {
        self.frame += 1;
        let time = self.frame as f32 * FRAME;
        let (line, next) = timing::at(&self.script, time as f64);
        let input = SceneInput {
            time,
            audio: sound(self.frame),
            style: self.scene.style(),
            position: time as f64,
            line,
            next,
            ..SceneInput::default()
        };
        let canvas = Canvas {
            detail: self.detail,
            ..*canvas
        };
        self.scene.draw(&input, &canvas, &mut self.text);
    }
}

/// `height` is of a 16:9 screen, in pixels.
pub fn run(preference: Preference, height: u32) -> Result<(), Error> {
    let size = [height * 16 / 9, height];
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let picture = Offscreen::new(device, size[0], size[1]);
    let mut limiter = FlashLimiter::new(device, offscreen::FORMAT, size);
    let canvas = Canvas {
        device,
        queue,
        view: &limiter.canvas(),
        size: size.map(|side| side as f32),
        detail: 1.0,
    };
    let lyrics = lrc::parse(LYRICS).ok_or("the demo lyrics are broken")?;
    // Each scene three times: with words, without, and with the least detail.
    let mut runs = Vec::new();
    for make in SCENES {
        for (lyrics, detail) in [(&lyrics, 1.0), (&Lyrics::default(), 1.0), (&lyrics, 0.5)] {
            runs.push(Run {
                scene: make(device, queue, offscreen::FORMAT),
                text: TextRenderer::new(device, offscreen::FORMAT),
                script: timing::script(lyrics),
                detail,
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

    println!("{}, {} x {}", gpu.name(), size[0], size[1]);
    println!(
        "Milliseconds for each frame, the median of {} rounds\n",
        limiter_times.len()
    );
    println!(
        "{:<14}{:>12}{:>15}{:>14}",
        "", "with words", "without words", "less detail"
    );
    for (runs, times) in runs.chunks(3).zip(times.chunks_mut(3)) {
        let [with, without, less] = [0, 1, 2].map(|index| median(&mut times[index]));
        println!(
            "{:<14}{with:>12.2}{without:>15.2}{less:>14.2}",
            runs[0].scene.name()
        );
    }
    println!(
        "{:<14}{:>12.2}",
        "Flash limiter",
        median(&mut limiter_times)
    );
    Ok(())
}

/// Plays one song after another as fast as it can, changing scenes and styles,
/// and shows how much memory it uses. This finds leaks without waiting hours.
#[cfg(windows)]
pub fn endure(preference: Preference, minutes: usize) -> Result<(), Error> {
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let (device, queue) = (&gpu.device, &gpu.queue);
    let size = [640, 360];
    let picture = Offscreen::new(device, size[0], size[1]);
    let mut limiter = FlashLimiter::new(device, offscreen::FORMAT, size);
    let view = limiter.canvas();
    let canvas = Canvas {
        device,
        queue,
        view: &view,
        size: size.map(|side| side as f32),
        detail: 1.0,
    };
    let lyrics = lrc::parse(LYRICS).ok_or("the demo lyrics are broken")?;
    let mut stage = Stage::new(device, queue, offscreen::FORMAT);
    let mut fade = Fade::new(device, offscreen::FORMAT);
    let mut text = TextRenderer::new(device, offscreen::FORMAT);
    let mut script = Script::new();
    const SONG: usize = 45 * 60;
    println!("Minutes played   Megabytes");
    for frame in 0..minutes * 60 * 60 {
        let time = frame as f32 * FRAME;
        let (song, within) = (frame / SONG, frame % SONG);
        if within == 0 {
            // Other words in every song, as in real life.
            let mut lyrics = lyrics.clone();
            for line in &mut lyrics.lines {
                line.words.clear();
                if !line.text.is_empty() {
                    line.text = format!("{} {song}", line.text);
                }
            }
            script = timing::script(&lyrics);
            fade.start(&canvas, time);
            stage.next();
            stage.next_style();
        }
        let position = within as f64 * FRAME as f64;
        let (line, next) = timing::at(&script, position);
        let input = SceneInput {
            time,
            audio: sound(frame),
            song: song as u64 * 7919,
            style: stage.style(),
            position,
            line,
            next,
            ..SceneInput::default()
        };
        stage.scene().draw(&input, &canvas, &mut text);
        fade.draw(&canvas, time);
        limiter.show(device, queue, FRAME, picture.texture());
        if frame % 30 == 0 {
            device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })?;
        }
        if frame % (10 * 60 * 60) == 0 || frame + 1 == minutes * 60 * 60 {
            let played = frame as f32 * FRAME / 60.0;
            println!("{played:>14.0}{:>12.0}", crate::system::memory());
        }
    }
    Ok(())
}

/// Two beats a second.
fn sound(frame: usize) -> AudioFrame {
    let since_beat = frame % 30;
    AudioFrame {
        bass: 0.6,
        mids: 0.5,
        highs: 0.4,
        loudness: 0.6,
        beat: (-(since_beat as f32) * FRAME / 0.15).exp(),
        onset: since_beat == 0,
        energy: 0.7,
        silent: false,
    }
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
