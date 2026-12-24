//! A whole line at once, in a few balanced rows. Most styles start from this.

use super::layout::{balanced, row, width};
use super::{mix, strength};
use crate::lyrics::timing::Cue;
use crate::lyrics::words::right_to_left;
use crate::render::fonts::{Face, Fonts, Shape};
use crate::render::text::Sprite;

const MOST_ROWS: usize = 4;

/// How a style likes its lines.
pub struct Plan {
    pub face: Face,
    /// Capital letters, in languages that have them.
    pub capitals: bool,
    /// The largest size for a quiet line and a loud one, in screen heights.
    pub largest: [f32; 2],
    /// The part of the screen it can fill, across and down.
    pub space: [f32; 2],
    /// The middle of the lines, from the top of the screen.
    pub middle: f32,
    /// Between baselines, in font sizes.
    pub line_height: f32,
}

pub struct Block {
    pub face: Face,
    pub size: f32,
    pub words: Vec<Placed>,
    /// Whether the words are drawn as outlines.
    pub traced: bool,
    /// The middle of the lines, in pixels.
    pub middle: [f32; 2],
}

pub struct Placed {
    pub text: String,
    /// Where the baseline starts.
    pub at: [f32; 2],
    /// From there to the middle of the word.
    pub half: [f32; 2],
    pub right_to_left: bool,
}

impl Block {
    pub fn new(
        plan: &Plan,
        cue: &Cue,
        energy: f32,
        [wide, tall]: [f32; 2],
        fonts: &mut Fonts,
    ) -> Self {
        let typed = cue.words.iter().map(|word| cue.word(word));
        let texts: Vec<String> = typed
            .map(|word| match plan.capitals {
                true => word.to_uppercase(),
                false => word.to_string(),
            })
            .collect();
        let words: Vec<&str> = texts.iter().map(|word| &**word).collect();
        let shapes: Vec<Shape> = words
            .iter()
            .map(|word| fonts.measure(word, plan.face))
            .collect();
        let space = [wide * plan.space[0], tall * plan.space[1]];
        // Quiet lines are small in a lot of space. Loud ones, and ones that
        // keep coming back, are bigger.
        let [quiet, loud] = plan.largest;
        let largest = tall * (mix(quiet, loud, energy) + 0.025 * strength(cue));

        let fit = |rows: usize| {
            let breaks = balanced(&words, &shapes, rows);
            let widest = breaks
                .iter()
                .map(|row| width(&shapes[row.clone()]))
                .fold(0.01, f32::max);
            let size = largest
                .min(space[0] / widest)
                .min(space[1] / (breaks.len() as f32 * plan.line_height));
            (size, breaks)
        };
        // Another row has to be worth it.
        let worth = |(size, breaks): &(f32, Vec<_>)| size * 0.9f32.powi(breaks.len() as i32);
        let (size, breaks) = (1..=MOST_ROWS.min(words.len().max(1)))
            .map(fit)
            .max_by(|a, b| worth(a).total_cmp(&worth(b)))
            .expect("there is always one row");

        let rtl = right_to_left(&cue.text).unwrap_or(false);
        let block = breaks
            .iter()
            .map(|row| width(&shapes[row.clone()]) * size)
            .fold(0.0, f32::max);
        // The same words always sit the same way.
        let ragged = !cue.look.is_multiple_of(3);
        let line = size * plan.line_height;
        let top = tall * plan.middle - line * breaks.len() as f32 / 2.0;
        let mut places = vec![[0.0; 2]; words.len()];
        for (index, range) in breaks.iter().enumerate() {
            let shapes = &shapes[range.clone()];
            let long = width(shapes) * size;
            let left = match (ragged, rtl) {
                (true, false) => (wide - block) / 2.0,
                (true, true) => (wide + block) / 2.0 - long,
                (false, _) => (wide - long) / 2.0,
            };
            let baseline = top + line * (index as f32 + 0.5) + size * 0.31;
            let across = row(&words[range.clone()], shapes, rtl);
            for (place, x) in places[range.clone()].iter_mut().zip(across) {
                *place = [left + x * size, baseline];
            }
        }
        let placed = |((text, at), shape): ((String, [f32; 2]), &Shape)| Placed {
            right_to_left: right_to_left(&text).unwrap_or(false),
            text,
            at,
            half: [shape.advance * size / 2.0, -0.3 * size],
        };
        Self {
            face: plan.face,
            size,
            middle: [wide / 2.0, tall * plan.middle],
            traced: false,
            words: texts
                .into_iter()
                .zip(places)
                .zip(&shapes)
                .map(placed)
                .collect(),
        }
    }

    /// The words, so their pictures can be made before they are needed.
    pub fn prepare(&self, sprites: &mut Vec<Sprite>) {
        sprites.extend(self.words.iter().map(|word| self.sprite(word)));
    }

    /// A word where it belongs, without any colour yet.
    pub fn sprite(&self, word: &Placed) -> Sprite {
        let mut sprite = Sprite::new(&word.text, self.face, self.size, [0.0; 4]);
        sprite.at = word.at;
        sprite.right_to_left = word.right_to_left;
        sprite.trace = self.traced.then_some(0.0);
        sprite
    }
}
