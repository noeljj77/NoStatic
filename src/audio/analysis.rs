//! Turns raw samples into smoothed levels that scenes can use.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use super::AudioFrame;
use super::beat::BeatDetector;

/// How often the analysis produces a new `AudioFrame`.
pub const UPDATES_PER_SECOND: u32 = 80;

const BASS_HZ: (f32, f32) = (30.0, 150.0);
const MIDS_HZ: (f32, f32) = (150.0, 2_500.0);
const HIGHS_HZ: (f32, f32) = (2_500.0, 14_000.0);

/// Below this level (about -90 dBFS) the sound counts as silence.
const SILENCE: f32 = 3e-5;
const SILENT_AFTER_SECONDS: f32 = 1.0;
/// Beats are found in this many bands, evenly spaced to the ear.
const BEAT_BANDS: usize = 24;
/// A rise only counts above the loudest of this many updates (100 ms).
const LOOK_BACK: usize = 8;

const RISE_SECONDS: f32 = 0.01;
const FALL_SECONDS: f32 = 0.2;
const BEAT_FADE_SECONDS: f32 = 0.15;
const ENERGY_SECONDS: f32 = 3.0;

/// One FFT size, with its window and reusable buffers.
struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    magnitudes: Vec<f32>,
    hz_per_bin: f32,
}

impl Spectrum {
    fn new(planner: &mut RealFftPlanner<f32>, size: usize, sample_rate: u32) -> Self {
        let fft = planner.plan_fft_forward(size);
        let window = (0..size)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
            .collect();
        Self {
            window,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            magnitudes: vec![0.0; size / 2 + 1],
            hz_per_bin: sample_rate as f32 / size as f32,
            fft,
        }
    }

    /// Analyses the newest samples. A sine of amplitude A peaks at about A.
    fn update(&mut self, samples: &[f32]) {
        let size = self.window.len();
        let newest = &samples[samples.len() - size..];
        for ((out, sample), weight) in self.input.iter_mut().zip(newest).zip(&self.window) {
            *out = sample * weight;
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .expect("buffers come from the same plan");
        let scale = 4.0 / size as f32;
        for (magnitude, bin) in self.magnitudes.iter_mut().zip(&self.output) {
            *magnitude = bin.norm() * scale;
        }
    }

    fn level(&self, (low, high): (f32, f32)) -> f32 {
        let last = self.magnitudes.len() - 1;
        let first = ((low / self.hz_per_bin).round() as usize).clamp(1, last);
        let end = ((high / self.hz_per_bin).round() as usize).clamp(first + 1, last + 1);
        let power: f32 = self.magnitudes[first..end].iter().map(|m| m * m).sum();
        power.sqrt()
    }
}

/// Follows the recent peak of a level, so quiet listening still moves.
struct AutoGain {
    peak: f32,
    decay: f32,
}

impl AutoGain {
    fn new(decay_seconds: f32) -> Self {
        Self {
            peak: SILENCE,
            decay: towards(decay_seconds),
        }
    }

    /// Returns the level relative to its recent peak. `floor` stops a band that
    /// is nearly empty from being blown up to full size.
    fn normalise(&mut self, level: f32, floor: f32) -> f32 {
        if level > self.peak {
            self.peak = level;
        } else {
            self.peak += (level - self.peak) * self.decay;
        }
        self.peak = self.peak.max(SILENCE);
        (level / self.peak.max(floor)).min(1.0)
    }
}

/// How far to move per update so a value settles in about `seconds`.
fn towards(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * UPDATES_PER_SECOND as f32)).exp()
}

/// Fast rise, slow fall. Raw values look jittery.
fn smooth(current: &mut f32, target: f32) {
    let seconds = if target > *current {
        RISE_SECONDS
    } else {
        FALL_SECONDS
    };
    *current += (target - *current) * towards(seconds);
}

pub struct Analyser {
    samples: Vec<f32>,
    hop: usize,
    until_update: usize,
    levels: Spectrum,
    /// A shorter window, so beats are noticed sooner.
    beats: Spectrum,
    detector: BeatDetector,
    /// Band levels from the last few updates, newest first.
    previous_bands: [[f32; LOOK_BACK]; BEAT_BANDS],
    gains: [AutoGain; 3],
    loudness_gain: AutoGain,
    energy_gain: AutoGain,
    silent_updates: u32,
    frame: AudioFrame,
}

impl Analyser {
    pub fn new(sample_rate: u32) -> Self {
        let mut planner = RealFftPlanner::new();
        // About 43 ms and 21 ms, whatever the sample rate.
        let long = (sample_rate as usize * 2048 / 48_000).next_power_of_two();
        let hop = (sample_rate / UPDATES_PER_SECOND) as usize;
        Self {
            samples: vec![0.0; long],
            hop,
            until_update: hop,
            levels: Spectrum::new(&mut planner, long, sample_rate),
            beats: Spectrum::new(&mut planner, long / 2, sample_rate),
            detector: BeatDetector::new(UPDATES_PER_SECOND as f32),
            previous_bands: [[0.0; LOOK_BACK]; BEAT_BANDS],
            gains: std::array::from_fn(|_| AutoGain::new(10.0)),
            loudness_gain: AutoGain::new(10.0),
            energy_gain: AutoGain::new(45.0),
            silent_updates: 0,
            frame: AudioFrame::default(),
        }
    }

    /// Takes mono samples and calls `on_frame` once for every update they complete.
    pub fn push(&mut self, mut mono: &[f32], mut on_frame: impl FnMut(AudioFrame)) {
        while !mono.is_empty() {
            let (now, later) = mono.split_at(self.until_update.min(mono.len()));
            self.samples.copy_within(now.len().., 0);
            let start = self.samples.len() - now.len();
            for (slot, sample) in self.samples[start..].iter_mut().zip(now) {
                *slot = if sample.is_finite() { *sample } else { 0.0 };
            }
            self.until_update -= now.len();
            mono = later;
            if self.until_update == 0 {
                self.until_update = self.hop;
                on_frame(self.update());
            }
        }
    }

    fn update(&mut self) -> AudioFrame {
        let recent = &self.samples[self.samples.len() - self.hop..];
        let rms = (recent.iter().map(|s| s * s).sum::<f32>() / self.hop as f32).sqrt();
        let audible = rms > SILENCE;
        self.silent_updates = if audible {
            0
        } else {
            self.silent_updates.saturating_add(1)
        };

        self.levels.update(&self.samples);
        self.beats.update(&self.samples);

        let loudness = self.loudness_gain.normalise(rms, 0.0);
        let floor = self.loudness_gain.peak * 0.05;
        let mut levels = [BASS_HZ, MIDS_HZ, HIGHS_HZ].map(|band| self.levels.level(band));
        for (level, gain) in levels.iter_mut().zip(&mut self.gains) {
            *level = gain.normalise(*level, floor);
        }
        let energy = self.energy_gain.normalise(rms, 0.0);

        let gate = if audible { 1.0 } else { 0.0 };
        let frame = &mut self.frame;
        smooth(&mut frame.bass, levels[0] * gate);
        smooth(&mut frame.mids, levels[1] * gate);
        smooth(&mut frame.highs, levels[2] * gate);
        smooth(&mut frame.loudness, loudness * gate);
        frame.energy += (energy * gate - frame.energy) * towards(ENERGY_SECONDS);
        frame.silent =
            self.silent_updates as f32 > SILENT_AFTER_SECONDS * UPDATES_PER_SECOND as f32;

        let rise = self.rise();
        let beat = self.detector.update(rise).filter(|_| audible);
        self.frame.onset = beat.is_some();
        self.frame.beat -= self.frame.beat * towards(BEAT_FADE_SECONDS);
        if let Some(strength) = beat {
            self.frame.beat = self.frame.beat.max(strength);
        }
        self.frame
    }

    /// How much the energy rose, averaged over all bands. Comparing with a recent
    /// peak ignores the wobble of two low notes playing together. The newest
    /// update is skipped, because a hit that lands between two updates would
    /// otherwise look half as strong. Low bands count for most, so hi-hats don't
    /// drown out the kick.
    fn rise(&mut self) -> f32 {
        let (low, high) = (BASS_HZ.0, HIGHS_HZ.1);
        let edge = |i: usize| low * (high / low).powf(i as f32 / BEAT_BANDS as f32);
        let reference = self.loudness_gain.peak;
        let mut total = 0.0;
        for (i, previous) in self.previous_bands.iter_mut().enumerate() {
            let level = self.beats.level((edge(i), edge(i + 1)));
            let level = (1.0 + 10.0 * level / reference).ln();
            let recent = previous[1..].iter().copied().fold(0.0, f32::max);
            let weight = 2.0 * (1.0 - i as f32 / BEAT_BANDS as f32).powi(2) + 0.2;
            total += weight * (level - recent).max(0.0);
            previous.rotate_right(1);
            previous[0] = level;
        }
        total / BEAT_BANDS as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::synth;

    const RATE: u32 = 48_000;

    fn analyse(samples: &[f32], rate: u32) -> Vec<AudioFrame> {
        let mut analyser = Analyser::new(rate);
        let mut frames = Vec::new();
        // An awkward packet size, to check that updates don't depend on it.
        for packet in samples.chunks(441) {
            analyser.push(packet, |frame| frames.push(frame));
        }
        frames
    }

    fn beat_times(frames: &[AudioFrame]) -> Vec<f32> {
        let onsets = frames.iter().enumerate().filter(|(_, f)| f.onset);
        onsets
            .map(|(i, _)| (i + 1) as f32 / UPDATES_PER_SECOND as f32)
            .collect()
    }

    /// Every expected beat is found within 40 ms, with nothing extra.
    fn assert_beats(samples: &[f32], rate: u32, bpm: f32, label: &str) {
        let found = beat_times(&analyse(samples, rate));
        let seconds = samples.len() as f32 / rate as f32;
        let expected = (0..).map(|i| i as f32 * 60.0 / bpm);
        let expected: Vec<f32> = expected.take_while(|t| *t < seconds - 0.1).collect();
        assert_eq!(found.len(), expected.len(), "{label}: {found:?}");
        for (found, expected) in found.iter().zip(&expected) {
            let late = found - expected;
            assert!((-0.001..0.04).contains(&late), "{label}: {late}s late");
        }
    }

    #[test]
    fn finds_every_click_at_known_speeds() {
        for bpm in [60.0, 92.0, 120.0, 150.0, 174.0] {
            let clicks = synth::clicks(RATE, bpm, 12.0);
            assert_beats(&clicks, RATE, bpm, &format!("{bpm} bpm"));
        }
    }

    #[test]
    fn finds_kicks_under_a_sustained_chord() {
        for bpm in [80.0, 128.0] {
            let mut track = synth::kicks(RATE, bpm, 12.0);
            synth::mix(&mut track, &synth::tone(RATE, 220.0, 12.0), 0.2);
            synth::mix(&mut track, &synth::tone(RATE, 277.2, 12.0), 0.2);
            assert_beats(&track, RATE, bpm, &format!("{bpm} bpm with chord"));
        }
    }

    #[test]
    fn finds_the_kicks_in_a_full_song() {
        let found = beat_times(&analyse(&synth::song(RATE), RATE));
        let beat = 60.0 / synth::SONG_BPM;
        let kicks = (16..78).map(|i| i as f32 * beat);
        for kick in kicks {
            let hit = found.iter().any(|t| (-0.001..0.04).contains(&(t - kick)));
            assert!(hit, "missed the kick at {kick}s: {found:?}");
        }
        let full: Vec<_> = found.iter().filter(|t| **t > 16.0 * beat - 0.01).collect();
        assert_eq!(full.len(), 62, "beats that aren't kicks: {full:?}");
    }

    #[test]
    fn works_at_other_sample_rates() {
        for rate in [44_100, 96_000, 192_000] {
            let clicks = synth::clicks(rate, 120.0, 6.0);
            assert_beats(&clicks, rate, 120.0, &format!("{rate} Hz"));
        }
    }

    #[test]
    fn finds_no_beats_in_silence() {
        let frames = analyse(&vec![0.0; RATE as usize * 5], RATE);
        assert!(beat_times(&frames).is_empty());
        let last = frames.last().unwrap();
        assert!(last.silent);
        assert_eq!((last.loudness, last.bass, last.energy), (0.0, 0.0, 0.0));
    }

    #[test]
    fn finds_no_beats_in_steady_tones() {
        for hz in [55.0, 440.0, 3_000.0] {
            let mut found = beat_times(&analyse(&synth::tone(RATE, hz, 8.0), RATE));
            // Going from silence to sound is a real rise. The tone itself isn't.
            found.retain(|time| *time > 0.1);
            assert!(found.is_empty(), "{hz} Hz: {found:?}");
        }
    }

    #[test]
    fn puts_each_tone_in_the_right_band() {
        for (hz, expected) in [(60.0, 0), (800.0, 1), (6_000.0, 2)] {
            let last = *analyse(&synth::tone(RATE, hz, 4.0), RATE).last().unwrap();
            for (i, level) in [last.bass, last.mids, last.highs].into_iter().enumerate() {
                if i == expected {
                    assert!(level > 0.9, "{hz} Hz, band {i}: {level}");
                } else {
                    // 60 Hz leaks a little: short windows can't fully split bass.
                    assert!(level < 0.3, "{hz} Hz, band {i}: {level}");
                }
            }
        }
    }

    #[test]
    fn quiet_listening_moves_as_much_as_loud() {
        let loud = synth::kicks(RATE, 110.0, 8.0);
        let quiet: Vec<f32> = loud.iter().map(|s| s * 0.01).collect();
        let (loud, quiet) = (analyse(&loud, RATE), analyse(&quiet, RATE));
        assert_eq!(beat_times(&loud), beat_times(&quiet));
        for (a, b) in loud.iter().zip(&quiet).skip(40) {
            assert!((a.bass - b.bass).abs() < 0.05);
            assert!((a.loudness - b.loudness).abs() < 0.05);
        }
    }

    #[test]
    fn levels_rise_fast_and_fall_slowly() {
        let mut samples = vec![0.0; RATE as usize];
        samples.extend(synth::noise(RATE, 1.0));
        samples.extend(vec![0.0; RATE as usize]);
        let frames = analyse(&samples, RATE);
        let rate = UPDATES_PER_SECOND as usize;
        assert!(frames[rate + 5].loudness > 0.7, "slow to rise");
        assert!(frames[2 * rate + 5].loudness > 0.5, "fell too fast");
        assert!(frames[3 * rate - 1].loudness < 0.05, "never settled");
    }

    #[test]
    fn a_chorus_has_more_energy_than_a_verse() {
        let noise = synth::noise(RATE, 20.0);
        let half = noise.len() / 2;
        let mut track: Vec<f32> = noise[..half].iter().map(|s| s * 0.2).collect();
        // Start loud, so the analyser knows what loud is for this song.
        track.splice(0..0, noise[..half].iter().copied());
        track.extend(&noise[half..]);
        let frames = analyse(&track, RATE);
        let verse = frames[frames.len() * 2 / 3 - 10].energy;
        let chorus = frames.last().unwrap().energy;
        assert!(chorus > verse * 2.0, "verse {verse}, chorus {chorus}");
    }

    #[test]
    fn survives_broken_samples() {
        let mut samples = synth::noise(RATE, 1.0);
        samples[1_000] = f32::NAN;
        samples[2_000] = f32::INFINITY;
        let frames = analyse(&samples, RATE);
        assert!(
            frames
                .iter()
                .all(|f| f.loudness.is_finite() && f.bass.is_finite())
        );
    }
}
