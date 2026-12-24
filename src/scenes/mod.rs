//! Scenes, and what every scene is given each frame.

pub mod auto;
pub mod cassette;
pub mod debug;
pub mod midnight;
pub mod paper;
pub mod rain;
pub mod space;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::audio::AudioFrame;
use crate::lyrics::timing::Cue;
use crate::render::gpu::Canvas;
use crate::render::text::TextRenderer;
use crate::styles::Style;

#[derive(Clone, Copy, Debug, Default)]
pub struct SceneInput<'a> {
    /// Seconds since the app started.
    pub time: f32,
    pub audio: AudioFrame,
    /// Different for each song, so a song always looks the same.
    pub song: u64,
    pub style: Style,
    pub lyrics_hidden: bool,
    /// How much bigger words are than normal, as a share.
    pub bigger: f32,
    /// No flashes, shaking or fast zooms.
    pub calm: bool,
    /// Seconds into the song.
    pub position: f64,
    /// The line being sung.
    pub line: Option<&'a Arc<Cue>>,
    /// The line after that, so a scene can get it ready.
    pub next: Option<&'a Arc<Cue>>,
}

/// Somewhere for the words to be.
pub trait Scene {
    fn name(&self) -> &'static str;

    /// The lyric style that suits it best.
    fn style(&self) -> Style;

    /// How lively the songs are that it suits best, from 0 to 1.
    fn lively(&self) -> f32;

    /// Draws everything, words included.
    fn draw(&mut self, input: &SceneInput, canvas: &Canvas, text: &mut TextRenderer);

    /// A colour for small messages at the bottom.
    fn ink(&self, time: f32) -> [f32; 3];
}

/// Makes a scene, given the graphics card and the colour format to draw in.
type Make = fn(&wgpu::Device, &wgpu::Queue, wgpu::TextureFormat) -> Box<dyn Scene>;

/// Every scene, in the order the arrow keys go through them.
pub const SCENES: [Make; 5] = [
    |device, _, format| Box::new(midnight::MidnightScene::new(device, format)),
    |device, queue, format| Box::new(rain::RainScene::new(device, queue, format)),
    |device, queue, format| Box::new(space::SpaceScene::new(device, queue, format)),
    |device, queue, format| Box::new(cassette::CassetteScene::new(device, queue, format)),
    |device, queue, format| Box::new(paper::PaperScene::new(device, queue, format)),
];

/// All the scenes, and which one is showing.
pub struct Stage {
    /// Each remembers the lyric style that was last used in it.
    scenes: Vec<(Box<dyn Scene>, Style)>,
    showing: usize,
}

impl Stage {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let made = SCENES.iter().map(|make| make(device, queue, format));
        Self {
            scenes: made
                .map(|scene| {
                    let style = scene.style();
                    (scene, style)
                })
                .collect(),
            showing: 0,
        }
    }

    pub fn scene(&mut self) -> &mut dyn Scene {
        &mut *self.scenes[self.showing].0
    }

    pub fn style(&self) -> Style {
        self.scenes[self.showing].1
    }

    /// Goes back to the scene and styles that were used last time.
    pub fn restore(&mut self, showing: Option<&str>, styles: &BTreeMap<String, String>) {
        for (index, (scene, style)) in self.scenes.iter_mut().enumerate() {
            if showing == Some(scene.name()) {
                self.showing = index;
            }
            if let Some(last) = styles.get(scene.name()).and_then(|name| Style::named(name)) {
                *style = last;
            }
        }
    }

    /// The names of the scenes, with the names of their styles.
    pub fn styles(&self) -> BTreeMap<String, String> {
        let names = |(scene, style): &(Box<dyn Scene>, Style)| {
            (scene.name().to_string(), style.name().to_string())
        };
        self.scenes.iter().map(names).collect()
    }

    /// Whether the first or the last scene is showing.
    pub fn at_end(&self, last: bool) -> bool {
        self.showing == if last { self.scenes.len() - 1 } else { 0 }
    }

    pub fn go_to_end(&mut self, last: bool) {
        self.showing = if last { self.scenes.len() - 1 } else { 0 };
    }

    pub fn previous_style(&mut self) {
        let style = &mut self.scenes[self.showing].1;
        *style = style.previous();
    }

    pub fn next_style(&mut self) {
        let style = &mut self.scenes[self.showing].1;
        *style = style.next();
    }

    /// The number of the scene that is showing.
    pub fn showing(&self) -> usize {
        self.showing
    }

    /// Shows a scene that suits a song.
    pub fn suit(&mut self, lively: f32, song: u64) {
        let scenes: Vec<f32> = self
            .scenes
            .iter()
            .map(|(scene, _)| scene.lively())
            .collect();
        self.showing = auto::pick(&scenes, lively, song);
    }

    pub fn next(&mut self) {
        self.showing = (self.showing + 1) % self.scenes.len();
    }

    pub fn previous(&mut self) {
        self.showing = (self.showing + self.scenes.len() - 1) % self.scenes.len();
    }
}
