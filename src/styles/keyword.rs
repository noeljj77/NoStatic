//! One word that matters, in some lines, comes in with a move of its own.

use super::{Look, ease_out, mix, with};
use crate::lyrics::timing::Cue;
use crate::lyrics::words::is_small;
use crate::render::text::Sprite;

/// How many copies follow a word on each side.
const ECHOES: usize = 3;
/// Seconds.
const ECHO: f32 = 1.5;
/// Below this energy, only the gentle moves are used.
const LIVELY: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Faint copies slide out from behind it.
    Echo,
    /// It turns in from a right angle.
    Swing,
    /// It gathers out of a cloud of ink.
    Gather,
    /// Light runs through it.
    Sweep,
}

impl Act {
    /// Whether it fits calm mode.
    pub fn gentle(self) -> bool {
        self != Self::Swing
    }
}

/// The key word of a line and what it does, or `None` if the line has no such
/// word or stays plain. The same words always do the same. `rooms` is how much
/// of the screen each word has: the one with the most is the one people see.
pub fn choose(cue: &Cue, rooms: &[f32], energy: f32) -> Option<(usize, Act)> {
    let seed = cue.look >> 17;
    // Every line that comes back has one, and half of the others.
    if cue.returns == 0 && seed.is_multiple_of(2) {
        return None;
    }
    let matters = |index: &usize| {
        let word = cue.word(&cue.words[*index]);
        !is_small(word) && word.chars().any(char::is_alphabetic)
    };
    let index = (0..cue.words.len().min(rooms.len()))
        .filter(matters)
        .max_by(|a, b| rooms[*a].total_cmp(&rooms[*b]))?;
    let acts = match energy > LIVELY {
        true => [Act::Echo, Act::Swing, Act::Sweep],
        false => [Act::Gather, Act::Sweep, Act::Echo],
    };
    Some((index, acts[(seed / 2 % 3) as usize]))
}

/// What a key word needs to know to move.
pub struct Move<'a> {
    pub look: &'a Look,
    pub screen: [f32; 2],
    /// Where the middle of the word is.
    pub middle: [f32; 2],
    /// Seconds since it came in.
    pub age: f32,
    /// How long it is sung, in seconds.
    pub sung: f32,
    /// Whether that is known, or only a guess.
    pub exact: bool,
    pub energy: f32,
    /// How solid the word is, from 0 to 1.
    pub shown: f32,
}

/// Changes a word that is already in its place. Copies go into `behind`.
pub fn play(act: Act, sprite: &mut Sprite, moved: &Move, behind: &mut Vec<Sprite>) {
    let Move {
        look, age, shown, ..
    } = *moved;
    if age < 0.0 {
        return;
    }
    match act {
        Act::Echo => echo(sprite, moved, behind),
        Act::Swing => {
            let here = ease_out(age / mix(0.7, 0.45, moved.energy));
            let way = if sprite.angle > 0.0 { 1.0 } else { -1.0 };
            sprite.angle -= way * std::f32::consts::FRAC_PI_2 * (1.0 - here);
            sprite.scale *= 0.6 + 0.4 * here;
            sprite.fade(here);
        }
        Act::Gather => {
            let here = ease_out(age / mix(1.3, 0.8, moved.energy));
            sprite.bleed = (1.0 - here) * 0.9;
        }
        Act::Sweep => {
            let long = moved.sung.max(0.45);
            sprite.lit = (age / long).clamp(0.0, 1.0);
            sprite.soft = if moved.exact { 0.25 } else { 0.7 };
            sprite.rest = with(look.ink, 0.3 * shown);
            // It cools down slowly afterwards.
            let heat = (-(age - long).max(0.0) / 0.9).exp();
            sprite.hot = with(look.hot, heat);
            sprite.halo = with(look.halo, 0.9 * heat * shown);
        }
    }
}

fn echo(sprite: &Sprite, moved: &Move, behind: &mut Vec<Sprite>) {
    let left = 1.0 - moved.age / ECHO;
    if left <= 0.0 {
        return;
    }
    let out = ease_out(moved.age / 0.7);
    // Up and down, as the word sees it.
    let (sin, cos) = sprite.angle.sin_cos();
    let way = [-sin, cos];
    let axis = usize::from(cos.abs() > sin.abs());
    let edge = moved.middle[axis].min(moved.screen[axis] - moved.middle[axis]);
    // The furthest copy stays on the screen.
    let room = (edge - 0.55 * sprite.size).max(0.0) / ECHOES as f32;
    let step = (0.3 * sprite.size).min(room) * out;
    for number in (1..=ECHOES).rev() {
        for side in [-1.0, 1.0] {
            let mut copy = sprite.clone();
            let far = side * number as f32 * step;
            copy.at = [0, 1].map(|axis| sprite.at[axis] + way[axis] * far);
            copy.fade(0.3 / number as f32 * left * left);
            behind.push(copy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{lrc, timing};

    #[test]
    fn a_key_word_is_never_a_small_one() {
        let lyrics = lrc::parse(
            "[00:01.00]the of and\n[00:03.00]the light and\n[00:05.00]the light and\n[00:07.00]the light and",
        );
        let script = timing::script(&lyrics.unwrap());
        assert_eq!(choose(&script[0], &[1.0; 3], 0.8), None);
        let again = choose(&script[2], &[9.0, 1.0, 9.0], 0.8).unwrap();
        assert_eq!(again.0, 1);
        assert_eq!(choose(&script[3], &[1.0; 3], 0.8), Some(again));
    }

    #[test]
    fn some_lines_stay_plain_and_every_move_is_used() {
        let text: String = (0..60)
            .map(|line| format!("[00:{line:02}.00]paper boat{line}\n"))
            .collect();
        let script = timing::script(&lrc::parse(&text).unwrap());
        for energy in [0.1, 0.8] {
            let acts: Vec<_> = script
                .iter()
                .map(|cue| choose(cue, &[1.0, 2.0], energy))
                .collect();
            let plain = acts.iter().filter(|act| act.is_none()).count();
            assert!((15..=45).contains(&plain), "{plain}");
            let uses = |act| acts.iter().flatten().any(|(_, used)| *used == act);
            assert!(uses(Act::Echo) && uses(Act::Sweep));
            assert!(uses(if energy > LIVELY {
                Act::Swing
            } else {
                Act::Gather
            }));
        }
    }
}
