//! Scenes, and what every scene is given each frame.

pub mod debug;
pub mod plain;

use crate::audio::AudioFrame;

#[derive(Clone, Copy, Debug, Default)]
pub struct SceneInput<'a> {
    /// Seconds since the app started.
    pub time: f32,
    pub audio: AudioFrame,
    /// The line being sung.
    pub line: Option<&'a str>,
    /// How far through the line the song is, from 0 to 1.
    pub progress: f32,
    /// The line after that, so a scene can get it ready.
    pub next: Option<&'a str>,
}
