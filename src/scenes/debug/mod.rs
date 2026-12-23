//! A plain view of what the analysis hears.
//!
//! Beats show as movement and as marks on the timeline, never as a flash.

mod font;

use std::collections::VecDeque;

use super::SceneInput;
use crate::audio::AudioFrame;
use crate::render::quads::Quad;

pub const BACKGROUND: [f32; 3] = [0.09, 0.10, 0.12];

const HISTORY_SECONDS: f32 = 8.0;
const TEXT: [f32; 4] = [0.78, 0.80, 0.82, 1.0];
const TRACK: [f32; 4] = [0.15, 0.17, 0.20, 1.0];
const BASS: [f32; 4] = [0.80, 0.52, 0.36, 1.0];
const MIDS: [f32; 4] = [0.55, 0.68, 0.50, 1.0];
const HIGHS: [f32; 4] = [0.45, 0.64, 0.76, 1.0];
const PLAIN: [f32; 4] = [0.62, 0.64, 0.68, 1.0];

type Level = fn(&AudioFrame) -> f32;

#[derive(Default)]
pub struct DebugScene {
    history: VecDeque<(f32, AudioFrame)>,
    quads: Vec<Quad>,
}

impl DebugScene {
    /// Lays the view out for a target of `size` pixels. `notes` are extra lines
    /// of text for the bottom of the view.
    pub fn draw(&mut self, input: &SceneInput, size: [f32; 2], notes: &[String]) -> &[Quad] {
        let oldest = input.time - HISTORY_SECONDS;
        self.history.push_back((input.time, input.audio));
        while self.history.front().is_some_and(|(time, _)| *time < oldest) {
            self.history.pop_front();
        }

        self.quads.clear();
        let [width, height] = size;
        let unit = (height / 1080.0).min(width / 1920.0);
        let margin = 96.0 * unit;
        let inner = width - 2.0 * margin;

        let audio = &input.audio;
        let meters = [
            ("BASS", audio.bass, BASS),
            ("MIDS", audio.mids, MIDS),
            ("HIGHS", audio.highs, HIGHS),
            ("LOUDNESS", audio.loudness, PLAIN),
            ("ENERGY", audio.energy, PLAIN),
            ("BEAT", audio.beat, PLAIN),
        ];
        let label = 220.0 * unit;
        let mut y = margin;
        for (name, level, colour) in meters {
            self.text(name, margin, y + 4.0 * unit, unit, TEXT);
            let (x, long, thick) = (margin + label, inner - label, 28.0 * unit);
            self.rect(x, y, long, thick, TRACK);
            self.rect(x, y, long * level, thick, colour);
            y += 56.0 * unit;
        }

        y += 40.0 * unit;
        let lane = 100.0 * unit;
        let lanes: [([f32; 4], Level); 3] =
            [(BASS, |f| f.bass), (MIDS, |f| f.mids), (HIGHS, |f| f.highs)];
        let place = |time: f32| margin + inner * (time - oldest) / HISTORY_SECONDS;
        for (colour, level) in lanes {
            self.rect(margin, y + lane, inner, unit.max(1.0), TRACK);
            for i in 1..self.history.len() {
                let (time, frame) = self.history[i];
                let (x, end) = (place(self.history[i - 1].0), place(time));
                let tall = lane * level(&frame);
                self.rect(x, y + lane - tall, end - x, tall, colour);
            }
            y += lane + 16.0 * unit;
        }

        for i in 0..self.history.len() {
            let (time, frame) = self.history[i];
            if frame.onset {
                self.rect(place(time), y, 4.0 * unit, 24.0 * unit, TEXT);
            }
        }

        let mut y = height - margin;
        for note in notes.iter().rev() {
            y -= 32.0 * unit;
            self.text(note, margin, y, unit, TEXT);
        }
        &self.quads
    }

    fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, colour: [f32; 4]) {
        self.quads.push(Quad {
            place: [x, y, width, height],
            colour,
        });
    }

    fn text(&mut self, text: &str, x: f32, y: f32, unit: f32, colour: [f32; 4]) {
        let dot = (4.0 * unit).max(1.0);
        font::draw(text, |column, row| {
            let (x, y) = (x + column as f32 * dot, y + row as f32 * dot);
            self.quads.push(Quad {
                place: [x, y, dot, dot],
                colour,
            });
        });
    }
}
