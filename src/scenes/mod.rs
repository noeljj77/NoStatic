//! Scenes, and what every scene is given each frame.

pub mod debug;

use crate::audio::AudioFrame;

#[derive(Clone, Copy, Debug, Default)]
pub struct SceneInput {
    /// Seconds since the app started.
    pub time: f32,
    pub audio: AudioFrame,
}
