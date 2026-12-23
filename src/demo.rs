//! Runs the visuals on a generated track and saves frames, without a window.

use std::path::Path;

use crate::audio::analysis::Analyser;
use crate::audio::{AudioFrame, synth};
use crate::render::gpu::{self, Error, Gpu, Preference};
use crate::render::offscreen::{self, Offscreen};
use crate::render::quads::QuadRenderer;
use crate::scenes::SceneInput;
use crate::scenes::debug::{self, DebugScene};

const RATE: u32 = 48_000;
const FPS: usize = 60;
/// Quiet intro, first full bar, mid song, last bar, just after the end, silence.
const SAVE_AT: [f32; 6] = [4.0, 8.62, 15.0, 21.3, 21.8, 23.8];

pub fn run(folder: &Path, preference: Preference) -> Result<(), Error> {
    const SIZE: [u32; 2] = [1920, 1080];
    std::fs::create_dir_all(folder)?;
    let gpu = Gpu::open(gpu::instance(), None, preference)?;
    let target = Offscreen::new(&gpu.device, SIZE[0], SIZE[1]);
    let mut renderer = QuadRenderer::new(&gpu.device, offscreen::FORMAT);
    let mut scene = DebugScene::default();
    let mut analyser = Analyser::new(RATE);
    let mut audio = AudioFrame::default();
    let notes = ["DEMO TRACK".to_string(), gpu.name()];

    let mut save_at = SAVE_AT.iter().peekable();
    for (index, samples) in synth::song(RATE).chunks(RATE as usize / FPS).enumerate() {
        audio.onset = false;
        analyser.push(samples, |frame| audio = audio.then(frame));
        let time = (index + 1) as f32 / FPS as f32;
        let quads = scene.draw(&SceneInput { time, audio }, SIZE.map(|s| s as f32), &notes);
        if save_at.next_if(|at| time >= **at).is_some() {
            let size = SIZE.map(|s| s as f32);
            let (device, queue) = (&gpu.device, &gpu.queue);
            renderer.draw(device, queue, &target.view, size, debug::BACKGROUND, quads);
            let path = folder.join(format!("{time:05.2}s.png"));
            target.save(&gpu, &path)?;
            println!("Saved {}", path.display());
        }
    }
    Ok(())
}
