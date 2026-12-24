//! Runs the visuals on a generated track and saves frames, without a window.

use std::path::Path;

use crate::audio::analysis::Analyser;
use crate::audio::{AudioFrame, synth};
use crate::lyrics::source::Record;
use crate::lyrics::timing::{self, Script};
use crate::lyrics::{Lyrics, lrc};
use crate::render::flash::FlashLimiter;
use crate::render::fonts::Fonts;
use crate::render::gpu::{self, Canvas, Error, Gpu, Preference};
use crate::render::offscreen::{self, Offscreen};
use crate::render::quads::{Quad, QuadRenderer};
use crate::render::text::{Sprite, TextRenderer};
use crate::scenes::debug::{self, DebugScene};
use crate::scenes::{SCENES, SceneInput};
use crate::styles::Style;
use crate::ui;
use crate::ui::menu::{self, Menu, Row};
use crate::ui::search::{Search, State};

const SIZE: [u32; 2] = [1920, 1080];
const RATE: u32 = 48_000;
const FPS: usize = 60;
/// Original words, in every language the app must handle.
const LYRICS: &str = include_str!("../tests/demo.lrc");
/// In every line, at the changes between some, and in the gaps.
const SAVE_AT: [f32; 24] = [
    0.95, 1.4, 2.6, 3.8, 4.1, 4.5, 6.0, 8.62, 11.0, 12.0, 14.0, 17.0, 20.2, 21.3, 24.0, 26.2, 26.9,
    29.5, 32.6, 33.45, 35.2, 37.0, 40.5, 43.5,
];
/// Fewer, for styles that are looked at closely somewhere else.
const SOME: [f32; 8] = [1.4, 3.9, 6.0, 11.0, 14.0, 20.2, 32.6, 35.6];
/// When there are no words.
const EMPTY: [f32; 4] = [3.0, 12.0, 21.0, 30.0];

/// Each line of the table is a song. `only` picks the ones whose name has it.
pub fn run(folder: &Path, preference: Preference, only: Option<&str>) -> Result<(), Error> {
    std::fs::create_dir_all(folder)?;
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let lyrics = lrc::parse(LYRICS).ok_or("the demo lyrics are broken")?;
    let words = timing::script(&lyrics);
    let none = timing::script(&Lyrics::default());
    // Each song gets its own colours, so use a different one every time.
    let runs = [
        ("midnight-angles", 0, 1, Style::Angles, &words, &SAVE_AT[..]),
        ("midnight-trace", 0, 1, Style::Trace, &words, &SAVE_AT[..]),
        (
            "midnight-menu",
            0,
            1,
            Style::Angles,
            &words,
            &[1.4, 6.0, 9.0][..],
        ),
        ("midnight-empty", 0, 2, Style::Angles, &none, &EMPTY[..]),
        ("tape-kinetic", 3, 1, Style::Kinetic, &words, &SAVE_AT[..]),
        ("tape-angles", 3, 2, Style::Angles, &words, &SOME[..]),
        ("tape-trace", 3, 4, Style::Trace, &words, &SOME[..]),
        ("tape-empty", 3, 3, Style::Glow, &none, &EMPTY[..]),
        ("paper-glow", 4, 1, Style::Glow, &words, &SAVE_AT[..]),
        ("paper-kinetic", 4, 4, Style::Kinetic, &words, &SAVE_AT[..]),
        ("paper-ink", 4, 5, Style::Ink, &words, &SOME[..]),
        ("paper-shatter", 4, 3, Style::Shatter, &words, &SAVE_AT[..]),
        ("paper-empty", 4, 3, Style::Glow, &none, &EMPTY[..]),
        ("space-angles", 2, 1, Style::Angles, &words, &SOME[..]),
        ("space-drift", 2, 1, Style::Drift, &words, &SAVE_AT[..]),
        ("space-kinetic", 2, 4, Style::Kinetic, &words, &SAVE_AT[..]),
        ("space-shatter", 2, 3, Style::Shatter, &words, &SAVE_AT[..]),
        ("space-empty", 2, 2, Style::Drift, &none, &EMPTY[..]),
        ("rain-angles", 1, 1, Style::Angles, &words, &SOME[..]),
        ("rain-ink", 1, 1, Style::Ink, &words, &SAVE_AT[..]),
        ("rain-kinetic", 1, 2, Style::Kinetic, &words, &SAVE_AT[..]),
        ("rain-glow", 1, 3, Style::Glow, &words, &SAVE_AT[..]),
        ("rain-empty", 1, 4, Style::Ink, &none, &EMPTY[..]),
        ("paper-drift", 4, 2, Style::Drift, &words, &SOME[..]),
    ];
    std::thread::scope(|threads| {
        let start = |(name, scene, song, style, script, save_at)| {
            let gpu = &gpu;
            threads.spawn(move || {
                let saved = play(gpu, folder, name, (scene, song, style), script, save_at);
                saved.map_err(|error| error.to_string())
            })
        };
        let wanted = |run: &(&str, _, _, _, _, _)| only.is_none_or(|only| run.0.contains(only));
        let started: Vec<_> = runs.into_iter().filter(wanted).map(start).collect();
        for thread in started {
            thread.join().map_err(|_| "the demo stopped early")??;
        }
        Ok(())
    })
}

/// The settings screen with something in every row.
fn example_menu(size: [f32; 2]) -> (Vec<Quad>, Vec<Sprite>) {
    let rows = [
        ("Scene", "Midnight"),
        ("Lyric style", "Angles"),
        ("Movement", "Normal"),
        ("Text size", "Normal"),
        ("Lyrics, this song", "50 ms earlier"),
        ("Sound delay", "120 ms, Headphones (Example)"),
        ("Monitor", "1 of 2"),
        ("Calm mode", "Same as Windows, off"),
        ("Find lyrics", "Search for this song"),
        ("Look online", "Yes"),
    ];
    let rows = rows.map(|(name, value)| Row {
        name,
        value: value.into(),
    });
    let menu = Menu { open: true, row: 2 };
    menu.draw(&rows, ui::menu::NOTES, size)
}

/// The search with a few made-up answers.
fn example_search(size: [f32; 2], fonts: &mut Fonts) -> (Vec<Quad>, Vec<Sprite>) {
    let mut search = Search::new("paper boats nostatic".into(), true);
    let records = [
        ("Paper Boats", "NoStatic Demo", 191.0),
        ("Paper Boats (Live)", "NoStatic Demo", 244.0),
        ("കടലാസ് തോണി", "NoStatic Demo", 203.0),
    ];
    let records = records.map(|(title, artist, seconds)| Record {
        track_name: title.into(),
        artist_name: artist.into(),
        duration: Some(seconds),
        ..Record::default()
    });
    search.state = State::Found(records.into());
    search.draw(Some(191.0), size, fonts)
}

fn play(
    gpu: &Gpu,
    folder: &Path,
    name: &str,
    (scene, song, style): (usize, u64, Style),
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
        detail: 1.0,
    };
    let mut text = TextRenderer::new(device, offscreen::FORMAT);
    let mut scene = SCENES[scene](device, queue, offscreen::FORMAT);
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
            bigger: 0.0,
            calm: false,
            position: time as f64,
            line,
            next,
        };
        scene.draw(&input, &canvas, &mut text);
        if time < 4.0 {
            let colour = scene.ink(time);
            let title = ui::line("Paper Boats\nNoStatic Demo", 1.0, canvas.size, colour);
            text.draw(&canvas, &[title]);
        }
        if name == "midnight-menu" {
            let (quads, sprites) = match time {
                ..4.0 => menu::warning(canvas.size),
                ..8.0 => example_menu(canvas.size),
                _ => example_search(canvas.size, &mut text.fonts),
            };
            QuadRenderer::new(device, offscreen::FORMAT).draw(&canvas, None, &quads);
            text.draw(&canvas, &sprites);
        }
        limiter.show(device, queue, 1.0 / FPS as f32, picture.texture());
        let quads = debug_view.draw(&input, canvas.size, &[]);
        if save_at.next_if(|at| time >= **at).is_some() {
            let path = folder.join(format!("{name}-{time:05.2}s.png"));
            picture.save(gpu, &path)?;
            println!("Saved {}", path.display());
            // The analysis hears the same thing every time, so once is enough.
            if name == "paper-empty" {
                let mut renderer = QuadRenderer::new(device, offscreen::FORMAT);
                renderer.draw(&canvas, debug::BACKGROUND, quads);
                limiter.show(device, queue, 2.0, picture.texture());
                picture.save(gpu, &folder.join(format!("debug-{time:05.2}s.png")))?;
            }
        }
    }
    Ok(())
}
