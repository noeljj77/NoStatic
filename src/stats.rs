//! Measuring how smoothly the app runs.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How many recent frames the on-screen numbers cover.
const RECENT: usize = 240;
/// Ten minutes at 144 frames a second. Older frames are forgotten.
const KEPT: usize = 86_400;

#[derive(Clone, Copy)]
struct Sample {
    /// Time since the previous frame.
    frame: f32,
    /// Time spent preparing the frame on the processor.
    work: f32,
    /// Age of the newest sound in the frame.
    sound: Option<f32>,
}

#[derive(Default)]
pub struct Stats {
    last: Option<Instant>,
    samples: VecDeque<Sample>,
}

impl Stats {
    pub fn frame(&mut self, work: Duration, sound: Option<Duration>) {
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            self.samples.push_back(Sample {
                frame: milliseconds(now - last),
                work: milliseconds(work),
                sound: sound.map(milliseconds),
            });
            if self.samples.len() > KEPT {
                self.samples.pop_front();
            }
        }
    }

    /// Call when drawing stops for a while, so the gap isn't counted as a frame.
    pub fn pause(&mut self) {
        self.last = None;
    }

    /// Short lines for the debug view.
    pub fn notes(&self) -> Vec<String> {
        let recent = self.samples.len().saturating_sub(RECENT);
        let recent = || self.samples.range(recent..);
        let frames = sorted(recent().map(|s| s.frame));
        let sound = sorted(recent().filter_map(|s| s.sound));
        if frames.is_empty() {
            return Vec::new();
        }
        let mean = frames.iter().sum::<f32>() / frames.len() as f32;
        vec![
            format!(
                "{:.0} FPS  SLOWEST {:.1} MS",
                1000.0 / mean,
                at(&frames, 1.0)
            ),
            format!("SOUND DELAY {:.0} MS", at(&sound, 0.5)),
        ]
    }

    /// Measurements over the whole run.
    pub fn report(&self, gpu: &str) -> String {
        let frames = sorted(self.samples.iter().map(|s| s.frame));
        let work = sorted(self.samples.iter().map(|s| s.work));
        let sound = sorted(self.samples.iter().filter_map(|s| s.sound));
        let mean = frames.iter().sum::<f32>() / frames.len().max(1) as f32;
        let line = |name: &str, values: &[f32]| {
            format!(
                "{name:<12} median {:.2} ms, 99% within {:.2} ms, slowest {:.2} ms",
                at(values, 0.5),
                at(values, 0.99),
                at(values, 1.0)
            )
        };
        format!(
            "{gpu}\n{} frames, {:.1} fps\n{}\n{}\n{}",
            frames.len(),
            1000.0 / mean,
            line("Frame", &frames),
            line("Work", &work),
            line("Sound delay", &sound),
        )
    }
}

fn milliseconds(duration: Duration) -> f32 {
    duration.as_secs_f32() * 1000.0
}

fn sorted(values: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut values: Vec<f32> = values.collect();
    values.sort_by(f32::total_cmp);
    values
}

/// The value a `share` of the way through a sorted list, or 0 for an empty one.
fn at(sorted: &[f32], share: f32) -> f32 {
    let index = (sorted.len().saturating_sub(1) as f32 * share).round() as usize;
    sorted.get(index).copied().unwrap_or(0.0)
}
