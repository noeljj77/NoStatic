//! Kinetic: huge type, one phrase at a time. How big it is and how hard it
//! lands follow the energy of the song.

use std::ops::Range;

use super::layout::{row, stack};
use super::{Moment, Room, ease_out, mix, strength, with};
use crate::lyrics::timing::{Cue, LEAD};
use crate::lyrics::words::{clusters, phrases, right_to_left};
use crate::render::fonts::{Face, Fonts, Shape};
use crate::render::text::Sprite;

/// The part of the screen a phrase can fill.
const SPACE: [f32; 2] = [0.88, 0.72];
/// The middle of it, from the top.
const MIDDLE: f32 = 0.46;
/// A phrase shorter than this is too quick to read, in seconds. Several huge
/// ones in the same second would also be held back as flashing.
const QUICKEST: f64 = 1.1;
/// How far the block grows while it is up.
const PUSH: f32 = 0.03;
const BEAT_KICK: f32 = 0.018;

pub struct Layout {
    phrases: Vec<Phrase>,
    rtl: bool,
}

struct Phrase {
    /// Seconds into the song.
    comes: f64,
    leaves: f64,
    words: Vec<Placed>,
    /// Radians.
    tilt: f32,
}

struct Placed {
    text: String,
    comes: f64,
    /// Where the baseline starts.
    at: [f32; 2],
    size: f32,
    /// From there to the middle of the word.
    middle: [f32; 2],
    accent: bool,
}

/// Cuts a line into phrases that are short enough to be huge, and long enough
/// to be read. It starts with phrases of `least` words at most.
pub fn cut(cue: &Cue, words: &[&str], least: usize) -> Vec<Range<usize>> {
    let most = words.len().max(least);
    let quick = |phrases: &Vec<Range<usize>>| {
        let starts = phrases.iter().map(|phrase| cue.words[phrase.start].start);
        let ends = starts.clone().skip(1).chain([cue.end]);
        starts.zip(ends).any(|(start, end)| end - start < QUICKEST)
    };
    (least..=most)
        .map(|most| phrases(words, most))
        .find(|phrases| phrases.len() < 2 || !quick(phrases))
        .unwrap_or_default()
}

pub fn lay_out(cue: &Cue, energy: f32, room: Room, fonts: &mut Fonts) -> Layout {
    let typed: Vec<&str> = cue.words.iter().map(|word| cue.word(word)).collect();
    let words: Vec<String> = typed.iter().map(|word| word.to_uppercase()).collect();
    let words: Vec<&str> = words.iter().map(|word| &**word).collect();
    let rtl = right_to_left(&cue.text).unwrap_or(false);
    let ranges = cut(cue, &typed, if energy > 0.6 { 3 } else { 4 });
    let mut laid_out = Layout {
        phrases: Vec::new(),
        rtl,
    };
    for (index, range) in ranges.iter().enumerate() {
        let timed = &cue.words[range.clone()];
        let after = ranges
            .get(index + 1)
            .map(|next| cue.words[next.start].start);
        let comes = if index == 0 {
            cue.enters()
        } else {
            timed[0].start - LEAD
        };
        let seed = cue.look.rotate_left(7 * index as u32);
        laid_out.phrases.push(Phrase {
            comes,
            // Gone just as the next one lands, so they are never on top of
            // each other.
            leaves: after.map_or(f64::INFINITY, |after| {
                after - LEAD - 0.8 * leave_seconds(energy) as f64
            }),
            words: arrange(&words[range.clone()], seed, cue, energy, room, fonts, rtl),
            // Loud lines lean a little, always the same way for the same words.
            tilt: match seed % 4 {
                0 if energy > 0.5 => -0.035,
                1 if energy > 0.5 => 0.03,
                _ => 0.0,
            },
        });
        let phrase = laid_out.phrases.last_mut().expect("just added");
        for (placed, word) in phrase.words.iter_mut().zip(timed) {
            // Guessed times are gathered towards the start of the phrase, so
            // that a word is early rather than late.
            let wait = word.start - timed[0].start;
            let wait = if cue.exact { wait } else { wait * 0.55 };
            placed.comes = comes + wait;
        }
    }
    laid_out
}

/// Puts the words of a phrase in the middle of the screen.
fn arrange(
    words: &[&str],
    seed: u64,
    cue: &Cue,
    energy: f32,
    room: Room,
    fonts: &mut Fonts,
    rtl: bool,
) -> Vec<Placed> {
    let shapes: Vec<Shape> = words
        .iter()
        .map(|word| fonts.measure(word, Face::Poster))
        .collect();
    // Quiet phrases leave the page mostly empty.
    let fill = (mix(0.6, 0.94, energy * 1.4) + 0.06 * strength(cue)) * room.fill();
    let screen = room.size;
    let space = [screen[0] * SPACE[0] * fill, screen[1] * SPACE[1] * fill];
    let stack = stack(words, &shapes, space);
    let left = (screen[0] - stack.width) / 2.0;
    let top = screen[1] * MIDDLE - stack.height / 2.0;
    let longest = (0..words.len()).max_by_key(|index| clusters(words[*index]).count());
    let mut placed = Vec::with_capacity(words.len());
    for line in &stack.rows {
        let slack = stack.width - line.width;
        let left = left
            + match seed % 3 {
                0 => slack / 2.0,
                _ if rtl => slack,
                _ => 0.0,
            };
        let across = row(&words[line.words.clone()], &shapes[line.words.clone()], rtl);
        for (index, x) in line.words.clone().zip(across) {
            placed.push(Placed {
                text: words[index].to_string(),
                comes: 0.0,
                at: [left + x * line.size, top + line.baseline],
                size: line.size,
                middle: [shapes[index].advance * line.size / 2.0, -0.3 * line.size],
                accent: words.len() > 1 && Some(index) == longest,
            });
        }
    }
    placed
}

fn leave_seconds(energy: f32) -> f32 {
    mix(0.32, 0.12, energy)
}

/// The words, so their pictures can be made before they are needed.
pub fn prepare(layout: &Layout, sprites: &mut Vec<Sprite>) {
    for word in layout.phrases.iter().flat_map(|phrase| &phrase.words) {
        let sprite = Sprite::new(&word.text, Face::Poster, word.size, [0.0; 4]);
        sprites.push(sprite);
    }
}

pub fn draw(layout: &Layout, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { look, energy, .. } = *moment;
    let arrive = mix(0.55, 0.16, energy);
    let leave = leave_seconds(energy);
    let middle = [moment.size[0] / 2.0, moment.size[1] * MIDDLE];
    for phrase in &layout.phrases {
        let since = |time: f64| (moment.position - time) as f32;
        let going = (since(phrase.leaves) / leave).clamp(0.0, 1.0);
        let going = going.max(moment.leaving);
        // Life: a slow push in, and a small kick on each beat.
        let push = PUSH * (1.0 - (-since(phrase.comes).max(0.0) / 3.0).exp());
        let block = 1.0 + push + BEAT_KICK * energy * moment.beat - 0.05 * going * going;
        let (sin, cos) = phrase.tilt.sin_cos();
        for word in &phrase.words {
            // A line that was skipped into still makes an entrance.
            let age = since(word.comes).min(moment.age);
            let colour = if word.accent { look.accent } else { look.ink };
            let mut sprite = Sprite::new(&word.text, Face::Poster, word.size, with(colour, 1.0));
            sprite.right_to_left = layout.rtl;
            let here = if age < 0.0 {
                0.0
            } else {
                ease_out(age / arrive)
            };
            // Loud words slam down onto the page. Quiet ones rise into place.
            let slam = 1.0 + 0.22 * energy * (1.0 - here);
            let rise = 0.05 * (1.0 - energy) * (1.0 - here) * moment.size[1];
            sprite.dissolve = if age < 0.0 || going >= 1.0 { 1.0 } else { 0.0 };
            sprite.fade(here.min((1.0 - going) * (1.0 - going)));
            sprite.scale = block * slam;
            sprite.angle = phrase.tilt;
            // Turn and grow around the middle of the phrase, not of each word.
            let x = (word.at[0] + word.middle[0] - middle[0]) * block;
            let y = (word.at[1] + word.middle[1] - middle[1]) * block + rise;
            sprite.at = [
                middle[0] + x * cos - y * sin - word.middle[0],
                middle[1] + x * sin + y * cos - word.middle[1],
            ];
            sprites.push(sprite);
        }
    }
}
