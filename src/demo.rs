//! Runs the visuals on a generated track and saves frames, without a window.

use std::path::Path;

use crate::audio::analysis::Analyser;
use crate::audio::{AudioFrame, synth};
use crate::lyrics::timing::{self, Script};
use crate::lyrics::{Lyrics, lrc};
use crate::render::flash::FlashLimiter;
use crate::render::gpu::{self, Canvas, Error, Gpu, Preference};
use crate::render::offscreen::{self, Offscreen};
use crate::render::quads::QuadRenderer;
use crate::render::text::TextRenderer;
use crate::scenes::SceneInput;
use crate::scenes::debug::{self, DebugScene};
use crate::scenes::paper::PaperScene;
use crate::styles::Style;
use crate::ui;

const SIZE: [u32; 2] = [1920, 1080];
const RATE: u32 = 48_000;
const FPS: usize = 60;
/// Original words, in every language the app must handle.
const LYRICS: &str = include_str!("../tests/demo.lrc");
/// In every line, at the changes between some, and in the gaps.
const SAVE_AT: [f32; 24] = [
    0.95, 1.4, 2.6, 3.5, 3.95, 4.5, 6.0, 8.62, 11.0, 12.0, 14.0, 17.0, 20.2, 21.3, 24.0, 26.2,
    26.9, 29.5, 32.6, 33.45, 35.2, 37.0, 40.5, 43.5,
];

pub fn run(folder: &Path, preference: Preference) -> Result<(), Error> {
    std::fs::create_dir_all(folder)?;
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let lyrics = lrc::parse(LYRICS).ok_or("the demo lyrics are broken")?;
    let words = timing::script(&lyrics);
    let none = timing::script(&Lyrics::default());
    // Each song gets its own colours, so use a different one every time.
    let runs = [
        ("glow", 1, Style::Glow, &words, &SAVE_AT[..]),
        ("kinetic", 4, Style::Kinetic, &words, &SAVE_AT[..]),
        ("no-lyrics", 3, Style::Glow, &none, &[3.0, 12.0, 30.0]),
    ];
    std::thread::scope(|threads| {
        let start = |(name, song, style, script, save_at)| {
            let gpu = &gpu;
            threads.spawn(move || {
                let saved = play(gpu, folder, name, song, style, script, save_at);
                saved.map_err(|error| error.to_string())
            })
        };
        for thread in runs.map(start) {
            thread.join().map_err(|_| "the demo stopped early")??;
        }
        Ok(())
    })
}

fn play(
    gpu: &Gpu,
    folder: &Path,
    name: &str,
    song: u64,
    style: Style,
    script: &Script,
    save_at: &[f32],
) -> Result<(), Error> {
    let (device, queue) = (&gpu.device, &gpu.queue);
    let picture = Offscreen::new(device, SIZE[0], SIZE[1]);
    let mut limiter = FlashLimiter::new(device, offscreen::FORMAT, SIZE);
    let view = limiter.canvas();
    let canvas = Canvas {
        device,
        queue,
        view: &view,
        size: SIZE.map(|side| side as f32),
    };
    let mut text = TextRenderer::new(device, offscreen::FORMAT);
    let mut paper = PaperScene::new(device, queue, offscreen::FORMAT);
    let mut debug_view = DebugScene::default();
    let mut analyser = Analyser::new(RATE);
    let mut audio = AudioFrame::default();

    let mut save_at = save_at.iter().peekable();
    for (index, samples) in synth::song(RATE).chunks(RATE as usize / FPS).enumerate() {
        audio.onset = false;
        analyser.push(samples, |frame| audio = audio.then(frame));
        let time = (index + 1) as f32 / FPS as f32;
        let (line, next) = timing::at(script, time as f64);
        let input = SceneInput {
            time,
            audio,
            song,
            style,
            lyrics_hidden: false,
            position: time as f64,
            line,
            next,
        };
        let mut sprites = paper.draw(&input, &canvas, &mut text.fonts).to_vec();
        if time < 4.0 {
            let colour = paper.ink(time);
            sprites.push(ui::line(
                "Paper Boats\nNoStatic Demo",
                1.0,
                canvas.size,
                colour,
            ));
        }
        text.draw(&canvas, &sprites);
        limiter.show(device, queue, 1.0 / FPS as f32, picture.texture());
        let quads = debug_view.draw(&input, canvas.size, &[]);
        if save_at.next_if(|at| time >= **at).is_some() {
            let path = folder.join(format!("{name}-{time:05.2}s.png"));
            picture.save(gpu, &path)?;
            println!("Saved {}", path.display());
            // The analysis hears the same thing every time, so once is enough.
            if script.is_empty() {
                let mut renderer = QuadRenderer::new(device, offscreen::FORMAT);
                renderer.draw(&canvas, debug::BACKGROUND, quads);
                limiter.show(device, queue, 2.0, picture.texture());
                picture.save(gpu, &folder.join(format!("debug-{time:05.2}s.png")))?;
            }
        }
    }
    Ok(())
}
