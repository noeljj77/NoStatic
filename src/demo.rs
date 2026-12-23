//! Runs the visuals on a generated track and saves frames, without a window.

use std::path::Path;

use crate::audio::analysis::Analyser;
use crate::audio::{AudioFrame, synth};
use crate::lyrics::{lrc, timing};
use crate::render::flash::FlashLimiter;
use crate::render::gpu::{self, Error, Gpu, Preference};
use crate::render::offscreen::{self, Offscreen};
use crate::render::quads::QuadRenderer;
use crate::render::text::TextRenderer;
use crate::scenes::SceneInput;
use crate::scenes::debug::{self, DebugScene};
use crate::scenes::plain::{self, PlainScene};
use crate::ui;

const RATE: u32 = 48_000;
const FPS: usize = 60;
/// Original words, in every language the app must handle.
const LYRICS: &str = include_str!("../tests/demo.lrc");
/// Once in every line, and once in the gap after the last.
const SAVE_AT: [f32; 8] = [2.0, 5.0, 8.62, 11.0, 14.0, 17.0, 21.3, 23.8];

pub fn run(folder: &Path, preference: Preference) -> Result<(), Error> {
    const SIZE: [u32; 2] = [1920, 1080];
    std::fs::create_dir_all(folder)?;
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let target = Offscreen::new(&gpu.device, SIZE[0], SIZE[1]);
    let mut limiter = FlashLimiter::new(&gpu.device, offscreen::FORMAT, SIZE);
    let canvas = limiter.canvas();
    let mut renderer = QuadRenderer::new(&gpu.device, offscreen::FORMAT);
    let mut text = TextRenderer::new(&gpu.device, offscreen::FORMAT);
    let mut scene = DebugScene::default();
    let mut plain = PlainScene::default();
    let lyrics = lrc::parse(LYRICS).ok_or("the demo lyrics are broken")?;
    let script = timing::script(&lyrics);
    let mut analyser = Analyser::new(RATE);
    let mut audio = AudioFrame::default();
    let notes = ["DEMO TRACK".to_string(), gpu.name()];

    let mut save_at = SAVE_AT.iter().peekable();
    for (index, samples) in synth::song(RATE).chunks(RATE as usize / FPS).enumerate() {
        audio.onset = false;
        analyser.push(samples, |frame| audio = audio.then(frame));
        let time = (index + 1) as f32 / FPS as f32;
        let size = SIZE.map(|side| side as f32);
        let (line, next) = timing::at(&script, time as f64);
        let input = SceneInput {
            time,
            audio,
            position: time as f64,
            line,
            next,
        };
        let quads = scene.draw(&input, size, &notes);
        let mut texts = plain.draw(&input, size).to_vec();
        texts.push(ui::line("Paper Boats\nNoStatic Demo", 1.0, size));
        if save_at.next_if(|at| time >= **at).is_some() {
            let (device, queue) = (&gpu.device, &gpu.queue);
            let mut save = |name: &str| {
                let path = folder.join(format!("{name}-{time:05.2}s.png"));
                println!("Saved {}", path.display());
                limiter.show(device, queue, 1.0, target.texture());
                target.save(&gpu, &path)
            };
            renderer.draw(device, queue, &canvas, size, debug::BACKGROUND, quads);
            save("debug")?;
            renderer.draw(device, queue, &canvas, size, plain::BACKGROUND, &[]);
            text.draw(device, queue, &canvas, size, &texts);
            save("plain")?;
        }
    }

    // How it looks before any song has started.
    let size = SIZE.map(|side| side as f32);
    let (device, queue) = (&gpu.device, &gpu.queue);
    let quads = [ui::pulse(0.5, size)];
    renderer.draw(device, queue, &canvas, size, plain::BACKGROUND, &quads);
    let waiting = ui::waiting(false, true, None).map(|reason| ui::line(reason, 1.0, size));
    text.draw(device, queue, &canvas, size, waiting.as_slice());
    limiter.show(device, queue, 1.0, target.texture());
    target.save(&gpu, &folder.join("waiting.png"))
}
