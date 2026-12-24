//! Listening to the PC: analysis and beat detection.
//!
//! `analysis`, `beat` and `synth` are pure code with no Windows or GPU imports.

pub mod analysis;
pub mod beat;
#[cfg(windows)]
pub mod capture;
pub mod feel;
pub mod synth;

/// What the sound is doing at one moment. Every level is between 0 and 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioFrame {
    pub bass: f32,
    pub mids: f32,
    pub highs: f32,
    pub loudness: f32,
    /// Jumps up on a beat, then fades over a fraction of a second.
    pub beat: f32,
    /// True only on the update where a beat was detected.
    pub onset: bool,
    /// Slow-moving energy, for telling a verse from a chorus.
    pub energy: f32,
    /// True after the sound has been silent for a while.
    pub silent: bool,
}

impl AudioFrame {
    /// Moves on to a newer frame without losing a beat between the two.
    pub fn then(self, newer: AudioFrame) -> AudioFrame {
        AudioFrame {
            onset: self.onset || newer.onset,
            ..newer
        }
    }
}
