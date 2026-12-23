//! Beat detection from sudden rises in energy.

use std::collections::VecDeque;

const HISTORY_SECONDS: f32 = 1.2;
const MIN_GAP_SECONDS: f32 = 0.2;
/// How far above its recent average a rise must be, in standard deviations.
const SENSITIVITY: f32 = 1.8;
/// Rises smaller than this are never beats, however quiet the recent past.
const FLOOR: f32 = 0.08;

/// Picks beats out of a stream of "how much did the energy just rise" values.
pub struct BeatDetector {
    history: VecDeque<f32>,
    capacity: usize,
    min_gap: usize,
    since_beat: usize,
}

impl BeatDetector {
    pub fn new(updates_per_second: f32) -> Self {
        let capacity = (updates_per_second * HISTORY_SECONDS) as usize;
        let min_gap = (updates_per_second * MIN_GAP_SECONDS) as usize;
        Self {
            history: VecDeque::with_capacity(capacity + 1),
            capacity,
            min_gap,
            since_beat: min_gap,
        }
    }

    /// Returns the strength of the beat, from 0 to 1, if this rise is one.
    pub fn update(&mut self, rise: f32) -> Option<f32> {
        let count = self.history.len().max(1) as f32;
        let mean = self.history.iter().sum::<f32>() / count;
        let variance = self.history.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / count;
        let threshold = mean + SENSITIVITY * variance.sqrt() + FLOOR;

        self.history.push_back(rise);
        if self.history.len() > self.capacity {
            self.history.pop_front();
        }
        self.since_beat = self.since_beat.saturating_add(1);

        if rise <= threshold || self.since_beat < self.min_gap {
            return None;
        }
        self.since_beat = 0;
        Some((0.4 + 0.6 * (rise - threshold) / threshold).min(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_a_flat_signal() {
        let mut detector = BeatDetector::new(80.0);
        assert!((0..800).all(|_| detector.update(0.05).is_none()));
    }

    #[test]
    fn never_fires_twice_within_the_minimum_gap() {
        let mut detector = BeatDetector::new(80.0);
        let beats: Vec<usize> = (0..800)
            .filter(|i| {
                let rise = if i % 5 == 0 { 2.0 } else { 0.0 };
                detector.update(rise).is_some()
            })
            .collect();
        assert!(beats.windows(2).all(|pair| pair[1] - pair[0] >= 16));
    }
}
