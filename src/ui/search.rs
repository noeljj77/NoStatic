//! The search for lyrics: a line to type in, and what was found.

use super::PLAIN_LEAST;
use super::menu::INK;
use crate::lyrics::source::Record;
use crate::render::fonts::{Face, Fonts};
use crate::render::quads::Quad;
use crate::render::text::{Anchor, Sprite};

/// More than any title and artist need.
const LONGEST: usize = 120;

pub enum State {
    Typing,
    Looking,
    Found(Vec<Record>),
    Unreachable,
    /// Looking online is switched off.
    Offline,
}

pub struct Search {
    pub text: String,
    pub state: State,
    pub row: usize,
    /// The user chose this song's lyrics before.
    pub chosen: bool,
}

/// What the user wants.
#[derive(Debug, PartialEq)]
pub enum Pick {
    Look,
    Use(Box<Record>),
    /// Let the app find them by itself again.
    Forget,
}

impl Search {
    pub fn new(text: String, chosen: bool) -> Self {
        Self {
            text: text.chars().take(LONGEST).collect(),
            state: State::Typing,
            row: 0,
            chosen,
        }
    }

    pub fn write(&mut self, typed: &str) {
        for letter in typed.chars().filter(|letter| !letter.is_control()) {
            if self.text.chars().count() < LONGEST {
                self.text.push(letter);
                self.edited();
            }
        }
    }

    /// Takes away the last letter, or the last word.
    pub fn erase(&mut self, word: bool) {
        if word {
            let kept = self.text.trim_end().rfind(' ').map_or(0, |at| at + 1);
            self.text.truncate(kept);
        } else {
            self.text.pop();
        }
        self.edited();
    }

    fn edited(&mut self) {
        self.state = State::Typing;
        self.row = 0;
    }

    fn records(&self) -> &[Record] {
        match &self.state {
            State::Found(records) => records,
            _ => &[],
        }
    }

    /// How many lines can be chosen.
    pub fn rows(&self) -> usize {
        let found = matches!(self.state, State::Found(_));
        self.records().len() + usize::from(self.chosen && found)
    }

    pub fn move_by(&mut self, down: bool) {
        let rows = self.rows();
        if rows > 0 {
            self.row = (self.row + if down { 1 } else { rows - 1 }) % rows;
        }
    }

    /// Enter was pressed.
    pub fn enter(&self) -> Option<Pick> {
        match &self.state {
            State::Looking => None,
            State::Found(records) if self.rows() > 0 => Some(match records.get(self.row) {
                Some(record) => Pick::Use(Box::new(record.clone())),
                None => Pick::Forget,
            }),
            _ => (!self.text.trim().is_empty()).then_some(Pick::Look),
        }
    }

    pub fn draw(
        &self,
        length: Option<f64>,
        size: [f32; 2],
        fonts: &mut Fonts,
    ) -> (Vec<Quad>, Vec<Sprite>) {
        let [wide, tall] = size;
        let half = (tall * 0.62).min(wide * 0.45);
        let (left, right) = (wide / 2.0 - half, wide / 2.0 + half);
        let line = tall * 0.062;
        let letters = (tall * 0.027).max(PLAIN_LEAST).min(half * 0.075);
        let [r, g, b] = INK;
        let write = |text: &str, x: f32, y: f32, alpha: f32| {
            let mut sprite = Sprite::new(text, Face::Plain, letters, [r, g, b, alpha]);
            sprite.at = [x, y];
            sprite
        };
        let mut wide_as = |text: &str| fonts.measure(text, Face::Plain).advance * letters;

        let mut quads = vec![Quad {
            place: [0.0, 0.0, wide, tall],
            colour: [0.02, 0.02, 0.025, 0.86],
        }];
        let top = tall * 0.2;
        // The end of a long line matters most, since that is where one types.
        let mut typed = self.text.as_str();
        while wide_as(typed) > half * 2.0 - letters {
            let mut letters = typed.chars();
            letters.next();
            typed = letters.as_str();
        }
        let end = left + wide_as(typed);
        let mut sprites = vec![write(typed, left, top, 1.0)];
        quads.push(Quad {
            place: [
                end + letters * 0.12,
                top - letters * 0.85,
                2.0,
                letters * 1.1,
            ],
            colour: [r, g, b, 0.9],
        });
        quads.push(Quad {
            place: [left, top + letters * 0.6, half * 2.0, 1.0],
            colour: [r, g, b, 0.3],
        });

        let first = top + line * 1.3;
        let mut rows: Vec<(String, String)> = Vec::new();
        for record in self.records() {
            let name = format!("{}  ·  {}", record.track_name, record.artist_name);
            rows.push((name, record.duration.map(clock).unwrap_or_default()));
        }
        if self.rows() > rows.len() {
            rows.push(("Find them automatically again".into(), String::new()));
        }
        for (index, (name, clock)) in rows.iter().enumerate() {
            let y = first + line * index as f32;
            let current = index == self.row && matches!(self.state, State::Found(_));
            let alpha = if current { 1.0 } else { 0.5 };
            let clock_left = right - wide_as(clock);
            let room = clock_left - left - letters * 1.5;
            let mut name = name.clone();
            if wide_as(&name) > room {
                while wide_as(&format!("{name}…")) > room && name.pop().is_some() {}
                name = format!("{}…", name.trim_end());
            }
            sprites.push(write(&name, left, y, alpha));
            if !clock.is_empty() {
                sprites.push(write(clock, clock_left, y, alpha));
            }
            if current {
                quads.push(Quad {
                    place: [
                        left - letters,
                        y - letters * 0.35 - line * 0.3,
                        2.0,
                        line * 0.6,
                    ],
                    colour: [r, g, b, 0.9],
                });
            }
        }

        let says = match &self.state {
            State::Typing => "Enter to search, Esc to close".to_string(),
            State::Looking => "Looking".into(),
            State::Unreachable => "Can't reach the lyrics service. Enter to try again".into(),
            State::Offline => "Looking online is switched off in the settings".into(),
            State::Found(records) if records.is_empty() => {
                "Nothing with timing was found. Try fewer words".into()
            }
            State::Found(_) => match length {
                Some(length) => format!(
                    "↑ ↓ to move, Enter to choose. This song is {} long",
                    clock(length)
                ),
                None => "↑ ↓ to move, Enter to choose".into(),
            },
        };
        let small = (letters * 0.72).max(11.0);
        let note = format!("What you type here is sent to LRCLIB, and nothing else.\n{says}");
        let mut note = Sprite::new(&note, Face::Plain, small, [r, g, b, 0.6]);
        note.anchor = Anchor::Centre;
        note.wrap = Some(wide * 0.8);
        note.at = [wide / 2.0, tall * 0.88];
        sprites.push(note);
        (quads, sprites)
    }
}

/// Minutes and seconds.
fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(title: &str) -> Record {
        Record {
            track_name: title.into(),
            ..Record::default()
        }
    }

    #[test]
    fn enter_searches_first_and_then_chooses() {
        let mut search = Search::new("paper".into(), false);
        search.write(" boats\r\u{8}");
        assert_eq!(search.text, "paper boats");
        assert_eq!(search.enter(), Some(Pick::Look));
        search.state = State::Looking;
        assert_eq!(search.enter(), None);
        search.state = State::Found(vec![record("one"), record("two")]);
        search.move_by(true);
        assert_eq!(search.enter(), Some(Pick::Use(Box::new(record("two")))));
        // Other words need a new search.
        search.erase(true);
        assert_eq!(search.text, "paper ");
        assert_eq!(search.enter(), Some(Pick::Look));
        search.text.clear();
        assert_eq!(search.enter(), None);
    }

    #[test]
    fn a_choice_can_be_undone() {
        let mut search = Search::new("rain".into(), true);
        search.state = State::Found(vec![record("one")]);
        search.move_by(false);
        assert_eq!(search.enter(), Some(Pick::Forget));
        // Even when nothing is found.
        search.row = 0;
        search.state = State::Found(Vec::new());
        assert_eq!(search.enter(), Some(Pick::Forget));
    }

    #[test]
    fn nothing_leaves_the_screen() {
        let mut fonts = Fonts::default();
        let mut search = Search::new("മഴ rain ".repeat(20), true);
        search.state = State::Found(vec![record(&"a very long title ".repeat(9)); 8]);
        for size in [[1920.0, 1080.0], [1080.0, 1920.0], [640.0, 360.0]] {
            let (_, sprites) = search.draw(Some(200.0), size, &mut fonts);
            for sprite in sprites.iter().filter(|sprite| sprite.wrap.is_none()) {
                let long = fonts.measure(&sprite.text, sprite.face).advance * sprite.size;
                assert!(sprite.at[0] >= 0.0 && sprite.at[0] + long <= size[0]);
                assert!(sprite.at[1] < size[1] * 0.86, "{size:?}: {:?}", sprite.at);
            }
        }
    }
}
