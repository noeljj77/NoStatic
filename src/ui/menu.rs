//! The settings screen: a short list over a darkened scene.

use super::PLAIN_LEAST;
use crate::render::fonts::Face;
use crate::render::quads::Quad;
use crate::render::text::{Anchor, Sprite};

pub(super) const INK: [f32; 3] = [0.937, 0.925, 0.894];

/// At the bottom of the settings.
pub const NOTES: &str = "Only a song's title, artist, album and length, and what you search for, \
    ever leave this PC, to look for lyrics on LRCLIB.\n↑ ↓ to move, ← → to change, S to close";

/// One line: what it is, and what it is set to.
pub struct Row {
    pub name: &'static str,
    pub value: String,
}

#[derive(Default)]
pub struct Menu {
    pub open: bool,
    pub row: usize,
}

/// Where things are, in pixels.
struct Places {
    left: f32,
    values: f32,
    top: f32,
    line: f32,
    size: f32,
}

fn places([wide, tall]: [f32; 2], rows: usize) -> Places {
    let line = tall * 0.062;
    // A narrow window needs all of its width.
    let half = (tall * 0.62).min(wide * 0.45);
    Places {
        left: wide / 2.0 - half,
        values: wide / 2.0 - half * 0.1,
        top: tall * 0.46 - line * rows as f32 / 2.0,
        line,
        size: (tall * 0.027).max(PLAIN_LEAST).min(half * 0.075),
    }
}

impl Menu {
    pub fn move_by(&mut self, down: bool, rows: usize) {
        let step = if down { 1 } else { rows - 1 };
        self.row = (self.row + step) % rows;
    }

    /// The row under the pointer.
    pub fn row_at(y: f32, size: [f32; 2], rows: usize) -> Option<usize> {
        let places = places(size, rows);
        let row = (y - places.top) / places.line;
        (row >= 0.0 && row < rows as f32).then_some(row as usize)
    }

    pub fn draw(&self, rows: &[Row], notes: &str, size: [f32; 2]) -> (Vec<Quad>, Vec<Sprite>) {
        let Places {
            left,
            values,
            top,
            line,
            size: letters,
        } = places(size, rows.len());
        let mut quads = vec![Quad {
            place: [0.0, 0.0, size[0], size[1]],
            colour: [0.02, 0.02, 0.025, 0.86],
        }];
        let text = |text: &str, x: f32, y: f32, alpha: f32| {
            let [r, g, b] = INK;
            let mut sprite = Sprite::new(text, Face::Plain, letters, [r, g, b, alpha]);
            sprite.at = [x, y];
            sprite
        };
        let mut sprites = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let baseline = top + line * (index as f32 + 0.5) + letters * 0.35;
            let chosen = index == self.row;
            let alpha = if chosen { 1.0 } else { 0.5 };
            sprites.push(text(row.name, left, baseline, alpha));
            sprites.push(text(&row.value, values, baseline, alpha));
            if chosen {
                // A thin line at its side, like the ones in Midnight.
                let [r, g, b] = INK;
                quads.push(Quad {
                    place: [
                        left - letters,
                        top + line * index as f32 + line * 0.2,
                        2.0,
                        line * 0.6,
                    ],
                    colour: [r, g, b, 0.9],
                });
            }
        }
        let [r, g, b] = INK;
        let small = (letters * 0.72).max(11.0);
        let mut note = Sprite::new(notes, Face::Plain, small, [r, g, b, 0.5]);
        note.anchor = Anchor::Centre;
        note.wrap = Some(size[0] * 0.8);
        note.at = [size[0] / 2.0, size[1] * 0.88];
        sprites.push(note);
        (quads, sprites)
    }
}

/// The note about flashing lights, over a darkened screen.
pub fn warning(size: [f32; 2]) -> (Vec<Quad>, Vec<Sprite>) {
    let quads = vec![Quad {
        place: [0.0, 0.0, size[0], size[1]],
        colour: [0.02, 0.02, 0.025, 0.9],
    }];
    let [r, g, b] = INK;
    let text = "This moves with the music, and some of it moves fast.\n\
        Flashes are held back, but the risk for people with\n\
        photosensitive epilepsy can't be removed completely.\n \n\
        Press C for calm mode, or any other key to begin.";
    let letters = (size[1] * 0.03).max(PLAIN_LEAST).min(size[0] * 0.028);
    let mut note = Sprite::new(text, Face::Plain, letters, [r, g, b, 0.95]);
    note.anchor = Anchor::Centre;
    note.wrap = Some(size[0] * 0.9);
    note.at = [size[0] / 2.0, size[1] * 0.48];
    (quads, vec![note])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_round_and_finds_the_row_under_the_pointer() {
        let mut menu = Menu::default();
        menu.move_by(false, 9);
        assert_eq!(menu.row, 8);
        menu.move_by(true, 9);
        assert_eq!(menu.row, 0);
        let size = [1920.0, 1080.0];
        assert_eq!(Menu::row_at(0.0, size, 9), None);
        assert_eq!(Menu::row_at(0.46 * 1080.0, size, 9), Some(4));
        assert_eq!(Menu::row_at(1079.0, size, 9), None);
    }
}
