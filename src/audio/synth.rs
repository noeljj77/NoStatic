//! Generated sound for tests and the demo, so no real music is needed.

use std::f32::consts::TAU;

fn render(rate: u32, seconds: f32, mut sample: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(seconds * rate as f32) as usize)
        .map(|i| sample((i as f64 / rate as f64) as f32))
        .collect()
}

/// Seconds since the last beat.
fn since_beat(time: f32, bpm: f32) -> f32 {
    time % (60.0 / bpm)
}

fn kick(age: f32) -> f32 {
    // The pitch falls from about 150 Hz to 50 Hz.
    let phase = 50.0 * age + 100.0 * 0.03 * (1.0 - (-age / 0.03).exp());
    (TAU * phase).sin() * (-age / 0.12).exp()
}

/// A cheap repeatable random value between -1 and 1.
fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// Short clicks at a steady speed.
pub fn clicks(rate: u32, bpm: f32, seconds: f32) -> Vec<f32> {
    render(rate, seconds, |t| {
        let age = since_beat(t, bpm);
        0.6 * (TAU * 1_500.0 * age).sin() * (-age / 0.015).exp()
    })
}

/// Kick drums at a steady speed.
pub fn kicks(rate: u32, bpm: f32, seconds: f32) -> Vec<f32> {
    render(rate, seconds, |t| 0.7 * kick(since_beat(t, bpm)))
}

/// A steady tone that fades in, so its start isn't a beat.
pub fn tone(rate: u32, hz: f32, seconds: f32) -> Vec<f32> {
    let step = hz as f64 / rate as f64;
    let mut phase = 0.0f64;
    render(rate, seconds, |t| {
        phase = (phase + step).fract();
        0.5 * (TAU * phase as f32).sin() * (t / 1.5).min(1.0)
    })
}

/// White noise.
pub fn noise(rate: u32, seconds: f32) -> Vec<f32> {
    let mut state = 0x9E37_79B9;
    render(rate, seconds, |_| 0.4 * random(&mut state))
}

/// Adds `other` into `track`.
pub fn mix(track: &mut [f32], other: &[f32], gain: f32) {
    for (sample, extra) in track.iter_mut().zip(other) {
        *sample += extra * gain;
    }
}

pub const SONG_SECONDS: f32 = 44.0;
pub const SONG_BPM: f32 = 112.0;

/// A small original track: a quiet chord intro, a full section, then silence.
pub fn song(rate: u32) -> Vec<f32> {
    const CHORDS: [[f32; 3]; 4] = [
        [220.0, 261.6, 329.6],
        [174.6, 220.0, 261.6],
        [130.8, 196.0, 329.6],
        [196.0, 246.9, 293.7],
    ];
    let beat = 60.0 / SONG_BPM;
    let full_from = beat * 16.0;
    let end = beat * 78.0;
    let mut state = 0x1234_5678;
    render(rate, SONG_SECONDS, |t| {
        if t >= end {
            return 0.0;
        }
        let bar = (t / (beat * 4.0)) as usize;
        let chord = CHORDS[bar % CHORDS.len()];
        let bar_age = t % (beat * 4.0);
        let swell = (bar_age / 0.3).min(1.0) * (((beat * 4.0) - bar_age) / 0.2).min(1.0);
        let pad: f32 = chord.iter().map(|hz| (TAU * hz * t).sin()).sum();
        let mut out = 0.05 * pad * swell;
        if t >= full_from {
            let age = since_beat(t, SONG_BPM);
            out += 0.55 * kick(age);
            out += 0.12 * (TAU * chord[0] / 2.0 * t).sin() * (age / 0.1).min(1.0);
            let hat_age = (t + beat / 2.0) % beat;
            out += 0.12 * random(&mut state) * (-hat_age / 0.03).exp();
        }
        out
    })
}
