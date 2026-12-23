//! Small messages over the scene.

use crate::render::text::Text;

const SECONDS: f32 = 4.0;
const FADE_SECONDS: f32 = 0.5;
const COLOUR: [f32; 3] = [0.72, 0.74, 0.77];

/// A message near the bottom of the screen that leaves by itself.
#[derive(Default)]
pub struct Notice {
    text: String,
    from: f32,
}

impl Notice {
    pub fn show(&mut self, text: impl Into<String>, time: f32) {
        self.text = text.into();
        self.from = time;
    }

    pub fn draw(&self, time: f32, size: [f32; 2]) -> Option<Text> {
        let age = time - self.from;
        let alpha = (age / FADE_SECONDS).min((SECONDS - age) / FADE_SECONDS);
        (!self.text.is_empty() && alpha > 0.0).then(|| line(&self.text, alpha.min(1.0), size))
    }
}

/// Text in the place notices appear.
pub fn line(text: &str, alpha: f32, size: [f32; 2]) -> Text {
    let [r, g, b] = COLOUR;
    Text {
        text: text.to_string(),
        centre: [size[0] / 2.0, size[1] * 0.88],
        size: (size[1] * 0.028).max(14.0),
        max_width: size[0] * 0.8,
        colour: [r, g, b, alpha],
    }
}
