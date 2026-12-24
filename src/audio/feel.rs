//! How strongly the visuals follow the sound, and calm mode.

use super::AudioFrame;

/// Calm mode follows the sound this slowly, in seconds.
const CALM_SECONDS: f32 = 0.9;

#[derive(Default)]
pub struct Feel {
    slow: [f32; 5],
}

impl Feel {
    /// Changes what scenes hear. `strength` is 1 normally. Calm mode has no
    /// jumps in it at all, so nothing can flash, shake or zoom in time with it.
    pub fn apply(
        &mut self,
        frame: AudioFrame,
        seconds: f32,
        strength: f32,
        calm: bool,
    ) -> AudioFrame {
        let mut levels = [
            frame.bass,
            frame.mids,
            frame.highs,
            frame.loudness,
            frame.energy,
        ];
        let share = 1.0 - (-seconds / CALM_SECONDS).exp();
        for (slow, level) in self.slow.iter_mut().zip(&mut levels) {
            *slow += (*level - *slow) * share;
            if calm {
                *level = *slow * 0.6;
            }
            *level = (*level * strength).clamp(0.0, 1.0);
        }
        let [bass, mids, highs, loudness, energy] = levels;
        AudioFrame {
            bass,
            mids,
            highs,
            loudness,
            energy,
            beat: if calm {
                0.0
            } else {
                (frame.beat * strength).min(1.0)
            },
            ..frame
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_mode_never_jumps() {
        let mut feel = Feel::default();
        let mut last = AudioFrame::default();
        for index in 0..600 {
            let level = (index / 7 % 2) as f32;
            let harsh = AudioFrame {
                bass: level,
                mids: level,
                highs: level,
                loudness: level,
                energy: level,
                beat: level,
                ..AudioFrame::default()
            };
            let now = feel.apply(harsh, 1.0 / 60.0, 1.0, true);
            assert_eq!(now.beat, 0.0);
            for (a, b) in [(now.bass, last.bass), (now.energy, last.energy)] {
                assert!((a - b).abs() < 0.02);
            }
            last = now;
        }
    }

    #[test]
    fn strength_stays_in_range() {
        let loud = AudioFrame {
            bass: 0.9,
            beat: 0.5,
            onset: true,
            ..AudioFrame::default()
        };
        let mut feel = Feel::default();
        let strong = feel.apply(loud, 0.01, 1.4, false);
        assert_eq!((strong.bass, strong.onset), (1.0, true));
        assert!(feel.apply(loud, 0.01, 0.5, false).bass < 0.5);
    }
}
