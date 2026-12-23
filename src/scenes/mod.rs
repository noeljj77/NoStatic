//! Scenes, and what every scene is given each frame.

pub mod debug;
pub mod plain;

use std::sync::Arc;

use crate::audio::AudioFrame;
use crate::lyrics::timing::Cue;

#[derive(Clone, Copy, Debug, Default)]
pub struct SceneInput<'a> {
    /// Seconds since the app started.
    pub time: f32,
    pub audio: AudioFrame,
    /// Seconds into the song.
    pub position: f64,
    /// The line being sung.
    pub line: Option<&'a Arc<Cue>>,
    /// The line after that, so a scene can get it ready.
    pub next: Option<&'a Arc<Cue>>,
}
