//! Just the words, for checking that lyrics land on time.

use super::SceneInput;
use crate::render::text::Text;

pub const BACKGROUND: [f32; 3] = [0.07, 0.08, 0.10];

const FADE_IN_SECONDS: f32 = 0.12;
const FADE_OUT_SECONDS: f32 = 0.35;
const COLOUR: [f32; 3] = [0.93, 0.92, 0.89];

#[derive(Default)]
pub struct PlainScene {
    line: Option<String>,
    leaving: Option<String>,
    changed_at: f32,
    texts: Vec<Text>,
}

impl PlainScene {
    pub fn draw(&mut self, input: &SceneInput, size: [f32; 2]) -> &[Text] {
        let line = input.line.map(|line| &*line.text);
        if self.line.as_deref() != line {
            let line = line.map(str::to_string);
            self.leaving = std::mem::replace(&mut self.line, line);
            self.changed_at = input.time;
        }
        let since = input.time - self.changed_at;
        // A new line replaces the old one at once. Into a gap, it fades away.
        let leaving = self.leaving.as_ref().filter(|_| self.line.is_none());
        let shown = [
            (self.line.as_deref(), since / FADE_IN_SECONDS),
            (leaving.map(|l| &**l), 1.0 - since / FADE_OUT_SECONDS),
            (input.next.map(|line| &*line.text), 0.0),
        ];
        self.texts.clear();
        for (text, alpha) in shown {
            let Some(text) = text else { continue };
            let [r, g, b] = COLOUR;
            self.texts.push(Text {
                text: text.to_string(),
                centre: [size[0] / 2.0, size[1] / 2.0],
                size: (size[1] * 0.085).min(size[0] * 0.06),
                max_width: size[0] * 0.8,
                colour: [r, g, b, alpha.clamp(0.0, 1.0)],
            });
        }
        &self.texts
    }
}
