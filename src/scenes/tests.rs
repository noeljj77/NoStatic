//! What has to be true of every scene, whatever it looks like.
//!
//! Nothing here is about one scene: a new one is checked as soon as it is in
//! `SCENES`.

use super::*;
use crate::lyrics::timing::{self, Script};
use crate::lyrics::{Line, Lyrics};
use crate::render::flash::FlashLimiter;
use crate::render::flash::tests::{FPS, SECONDS, SIZE, light, most_flashes, redness};
use crate::render::gpu::{Gpu, Preference, instance};
use crate::render::offscreen::{FORMAT, Offscreen};

const FRAME: f32 = 1.0 / FPS as f32;
/// Frames for the harsh song to go from loud to silent, or back. This makes
/// about 4 beats a second, which is slow enough for a scene to follow each one.
const HALF_BEAT: usize = 7;

/// Draws scenes the way the app does, but into a picture instead of a window.
struct Show {
    gpu: Gpu,
    limiter: FlashLimiter,
    picture: Offscreen,
    text: TextRenderer,
    size: [u32; 2],
    detail: f32,
}

impl Show {
    fn new() -> Self {
        let gpu = Gpu::open(instance(), None, Preference::Integrated).unwrap();
        Self {
            limiter: FlashLimiter::new(&gpu.device, FORMAT, SIZE),
            picture: Offscreen::new(&gpu.device, SIZE[0], SIZE[1]),
            text: TextRenderer::new(&gpu.device, FORMAT),
            gpu,
            size: SIZE,
            detail: 1.0,
        }
    }

    fn scene(&self, make: Make) -> Box<dyn Scene> {
        make(&self.gpu.device, &self.gpu.queue, FORMAT)
    }

    fn stage(&self) -> Stage {
        Stage::new(&self.gpu.device, &self.gpu.queue, FORMAT)
    }

    fn resize(&mut self, size: [u32; 2]) {
        self.limiter.resize(&self.gpu.device, size);
        self.picture = Offscreen::new(&self.gpu.device, size[0], size[1]);
        self.size = size;
    }

    /// Draws one frame, `seconds` after the last one. Returns what is shown.
    fn frame(&mut self, scene: &mut dyn Scene, input: &SceneInput, seconds: f32) -> Vec<u8> {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let canvas = Canvas {
            device,
            queue,
            view: &self.limiter.canvas(),
            size: self.size.map(|side| side as f32),
            detail: self.detail,
        };
        scene.draw(input, &canvas, &mut self.text);
        self.limiter
            .show(device, queue, seconds, self.picture.texture());
        self.picture.read(&self.gpu).unwrap()
    }
}

/// Runs `check` with every one of `cases` at once, each on its own thread.
fn at_once<T: Send>(cases: impl IntoIterator<Item = T>, check: impl Fn(T) + Sync) {
    std::thread::scope(|threads| {
        for case in cases {
            let check = &check;
            threads.spawn(move || check(case));
        }
    });
}

/// Five lines a second, with a gap after every two.
fn hurried_lyrics() -> Script {
    let line = |index: usize| Line {
        start: index as f64 * 0.2,
        text: ["Rise up now", "Fall", ""][index % 3].into(),
        ..Line::default()
    };
    let lines = (0..SECONDS * 5).map(line).collect();
    timing::script(&Lyrics::new(lines))
}

/// Sound that jumps between nothing and everything, with a beat every time.
fn harsh_sound(index: usize) -> AudioFrame {
    let level = (index / HALF_BEAT).is_multiple_of(2) as u8 as f32;
    AudioFrame {
        bass: level,
        mids: level,
        highs: level,
        loudness: level,
        beat: level,
        onset: index.is_multiple_of(HALF_BEAT * 2),
        energy: 1.0,
        silent: false,
    }
}

fn harsh_input(index: usize, script: &Script) -> SceneInput<'_> {
    let time = index as f32 * FRAME;
    let (line, next) = timing::at(script, time as f64);
    SceneInput {
        time,
        audio: harsh_sound(index),
        position: time as f64,
        line,
        next,
        ..SceneInput::default()
    }
}

/// Checks some runs, each with a name and all the frames that were shown.
fn check_flashes(runs: Vec<(String, Vec<Vec<u8>>)>) {
    at_once(runs, |(name, frames)| {
        let flashes = most_flashes(&frames, light, 0.1);
        assert!(flashes <= 3.0, "{name}: {flashes} flashes in a second");
        let flashes = most_flashes(&frames, redness, 0.1);
        assert!(flashes <= 3.0, "{name}: {flashes} red flashes in a second");
    });
}

#[test]
fn no_scene_flashes_too_fast_in_any_style() {
    let script = hurried_lyrics();
    at_once(SCENES, |make| {
        let mut show = Show::new();
        // Making a scene takes longer than playing it, so all the styles share.
        let mut scene = show.scene(make);
        let runs = Style::ALL.map(|style| {
            let mut frame = |index| {
                let input = SceneInput {
                    style,
                    // Other colours for each style, so more of them are checked.
                    song: style as u64,
                    ..harsh_input(index, &script)
                };
                show.frame(&mut *scene, &input, FRAME)
            };
            let frames = (0..FPS * SECONDS).map(&mut frame).collect();
            (format!("{} in {style:?}", scene.name()), frames)
        });
        check_flashes(runs.into());
    });
}

/// Calm mode has to be calm by itself, not because the limiter steps in.
#[test]
fn calm_mode_hardly_changes_the_picture_in_time_with_the_music() {
    use crate::audio::feel::Feel;
    at_once(SCENES, |make| {
        let mut show = Show::new();
        let mut scene = show.scene(make);
        let mut feel = Feel::default();
        let script = Script::new();
        let frame = |index| {
            let mut input = harsh_input(index, &script);
            input.audio = feel.apply(input.audio, FRAME, 1.0, true);
            input.calm = true;
            show.frame(&mut *scene, &input, FRAME)
        };
        let frames: Vec<_> = (0..FPS * SECONDS).map(frame).collect();
        let flashes = most_flashes(&frames, light, 0.05);
        assert!(flashes <= 1.0, "{}: {flashes} flashes", scene.name());
    });
}

/// Nobody should see it when the detail changes on a slow graphics card.
#[test]
fn less_detail_looks_almost_the_same() {
    at_once(SCENES, |make| {
        let script = Script::new();
        let [full, less] = [1.0, 0.5].map(|detail| {
            let mut show = Show::new();
            show.detail = detail;
            let mut scene = show.scene(make);
            let frame = |index| show.frame(&mut *scene, &harsh_input(index, &script), FRAME);
            (0..FPS).map(frame).last().unwrap()
        });
        let differences = full.iter().zip(&less).map(|(a, b)| a.abs_diff(*b) as f32);
        let average = differences.sum::<f32>() / full.len() as f32;
        assert!(average < 2.0, "{average}");
    });
}

#[test]
fn switching_quickly_does_not_flash() {
    let script = hurried_lyrics();
    let mut show = Show::new();
    let mut stage = show.stage();
    // Frames between key presses.
    let runs = [1, 4, 9].map(|pause| {
        let mut frame = |index: usize| {
            if index.is_multiple_of(pause) {
                stage.next();
            }
            if index.is_multiple_of(pause + 3) {
                stage.next_style();
            }
            let input = SceneInput {
                style: stage.style(),
                song: (index / 15) as u64,
                lyrics_hidden: index / (pause + 5) % 2 == 1,
                ..harsh_input(index, &script)
            };
            show.frame(stage.scene(), &input, FRAME)
        };
        let frames = (0..FPS * SECONDS).map(&mut frame).collect();
        (format!("switching every {pause} frames"), frames)
    });
    check_flashes(runs.into());
}

/// The biggest difference between two pixels, in any one colour.
fn contrast(frame: &[u8]) -> u8 {
    let pixels = frame.as_chunks::<4>().0;
    let range = |colour: usize| {
        let values = || pixels.iter().map(|pixel| pixel[colour]);
        values().max().unwrap_or(0) - values().min().unwrap_or(0)
    };
    (0..3).map(range).max().unwrap_or(0)
}

#[test]
fn every_scene_shows_something_without_words_or_sound() {
    let script = hurried_lyrics();
    let quiet = AudioFrame {
        silent: true,
        ..AudioFrame::default()
    };
    at_once(SCENES, |make| {
        let mut show = Show::new();
        let mut scene = show.scene(make);
        let mut check = |case: &str, change: &dyn Fn(&mut SceneInput)| {
            for index in 0..FPS / 2 {
                let mut input = harsh_input(index, &script);
                change(&mut input);
                let contrast = contrast(&show.frame(&mut *scene, &input, FRAME));
                let name = scene.name();
                assert!(contrast >= 8, "{name} with {case} is flat: {contrast}");
            }
        };
        check("silence", &|input| {
            input.audio = quiet;
            (input.line, input.next) = (None, None);
        });
        check("no lyrics", &|input| {
            (input.line, input.next) = (None, None)
        });
        check("hidden lyrics", &|input| input.lyrics_hidden = true);
    });
}

#[test]
fn every_scene_can_change_size_at_any_time() {
    let script = hurried_lyrics();
    at_once(SCENES, |make| {
        let mut show = Show::new();
        let mut scene = show.scene(make);
        // One pixel is what is left of a window that has been squashed flat.
        let sizes = [[64, 36], [400, 60], [1, 1], [60, 400], [255, 143], SIZE];
        // A scene may be dark for a moment between two lines, but not every time.
        let mut most = [0; 6];
        for index in 0..sizes.len() * 3 {
            let size = sizes[index % sizes.len()];
            show.resize(size);
            let input = SceneInput {
                style: Style::ALL[index % Style::ALL.len()],
                ..harsh_input(index * 5, &script)
            };
            let frame = show.frame(&mut *scene, &input, FRAME * 5.0);
            let most = &mut most[index % sizes.len()];
            *most = contrast(&frame).max(*most);
        }
        for (size, most) in sizes.into_iter().zip(most) {
            let name = scene.name();
            assert!(size == [1, 1] || most >= 8, "{name} is flat at {size:?}");
        }
    });
}

#[test]
fn every_scene_carries_on_after_a_pause() {
    let script = hurried_lyrics();
    at_once(SCENES, |make| {
        let mut show = Show::new();
        let mut scene = show.scene(make);
        for pause in [0.0, 10.0, 20.0] {
            // A scene may be dark for a moment while the first word comes.
            let mut most = 0;
            for index in 0..10 {
                let mut input = harsh_input(index, &script);
                input.time += pause;
                let seconds = if index == 0 { 10.0 } else { FRAME };
                let frame = show.frame(&mut *scene, &input, seconds);
                most = contrast(&frame).max(most);
            }
            assert!(most >= 8, "{} is flat after a pause", scene.name());
        }
    });
}

#[test]
fn scenes_go_round_and_remember_their_styles() {
    let mut stage = Show::new().stage();
    let mut seen: Vec<(&str, Style)> = Vec::new();
    for index in 0..SCENES.len() {
        let name = stage.scene().name();
        assert!(!name.trim().is_empty());
        assert!(seen.iter().all(|(other, _)| *other != name), "two {name}s");
        // A different number of steps in each, so that they can't be mixed up.
        for _ in 0..=index {
            let before = stage.style();
            stage.next_style();
            assert_eq!(stage.style(), before.next());
        }
        seen.push((name, stage.style()));
        stage.next();
    }
    for expected in &seen {
        assert_eq!((stage.scene().name(), stage.style()), *expected);
        stage.next();
    }
    for expected in seen.iter().rev() {
        stage.previous();
        assert_eq!((stage.scene().name(), stage.style()), *expected);
    }
}
