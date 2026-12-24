//! Angles: one phrase at a time, packed into a solid block. Some words lie
//! flat and some stand on their side, and each pops in as it is sung.

use std::f32::consts::FRAC_PI_2;
use std::ops::Range;

use super::keyword::{self, Act, Move};
use super::kinetic::cut;
use super::layout::{row, width};
use super::{Moment, Room, ease_out, mix, strength, with};
use crate::lyrics::timing::{Cue, LEAD};
use crate::lyrics::words::{clusters, cut_cost, right_to_left};
use crate::render::fonts::{Face, Fonts, Shape};
use crate::render::text::Sprite;

/// The part of the screen a phrase can fill.
const SPACE: [f32; 2] = [0.8, 0.74];
/// The middle of it, from the top.
const MIDDLE: f32 = 0.47;
/// The gap between parts of the block, compared with its size.
const GAP: f32 = 0.055;
/// The most words that share a part.
const MOST_TOGETHER: usize = 3;
/// How far a word turns as it pops in, in radians.
const TWIST: f32 = 0.22;
/// How bright a word stays once the next ones have come.
const PAST: f32 = 0.72;

pub struct Layout {
    phrases: Vec<Phrase>,
}

struct Phrase {
    /// Seconds into the song.
    comes: f64,
    leaves: f64,
    words: Vec<Placed>,
}

struct Placed {
    text: String,
    comes: f64,
    /// The middle of the word, in pixels.
    middle: [f32; 2],
    /// From the start of its baseline to there, before it is turned.
    half: [f32; 2],
    size: f32,
    /// Radians.
    angle: f32,
    right_to_left: bool,
    /// What it does if it is the key word, and how long it is sung.
    act: Option<(Act, f32)>,
}

/// Where a part of the phrase goes: under what is there already, or standing
/// on its side next to it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Under,
    Beside,
}

/// Some words in a row, with their box at the size they were given.
#[derive(Clone, Debug)]
struct Part {
    words: Range<usize>,
    side: Side,
    size: f32,
    /// Left, top, width and height.
    place: [f32; 4],
}

/// How a row of words would look at font size 1: its width, top and bottom.
fn extent(shapes: &[Shape]) -> [f32; 3] {
    let top = shapes.iter().map(|shape| shape.top).fold(0.0, f32::min);
    let bottom = shapes.iter().map(|shape| shape.bottom).fold(0.0, f32::max);
    [width(shapes).max(0.1), top.min(-0.1), bottom]
}

/// Adds a part so that the whole is still a rectangle.
fn add(
    parts: &mut Vec<Part>,
    whole: &mut [f32; 2],
    words: Range<usize>,
    side: Side,
    shapes: &[Shape],
) {
    let [long, top, bottom] = extent(&shapes[words.clone()]);
    let tall = bottom - top;
    if parts.is_empty() {
        *whole = [long, tall];
        parts.push(Part {
            words,
            side: Side::Under,
            size: 1.0,
            place: [0.0, 0.0, long, tall],
        });
        return;
    }
    let gap = GAP * (whole[0] * whole[1]).sqrt();
    let (size, place) = match side {
        Side::Under => {
            let size = whole[0] / long;
            (size, [0.0, whole[1] + gap, whole[0], tall * size])
        }
        Side::Beside => {
            let size = whole[1] / long;
            (size, [whole[0] + gap, 0.0, tall * size, whole[1]])
        }
    };
    *whole = match side {
        Side::Under => [whole[0], place[1] + place[3]],
        Side::Beside => [place[0] + place[2], whole[1]],
    };
    parts.push(Part {
        words,
        side,
        size,
        place,
    });
}

/// Tries every way of packing the words in reading order and keeps the best.
fn pack(words: &[&str], shapes: &[Shape], space: [f32; 2]) -> (Vec<Part>, [f32; 2]) {
    let mut best = (f32::NEG_INFINITY, Vec::new(), [1.0; 2]);
    let mut open: Vec<(Vec<Part>, [f32; 2])> = vec![(Vec::new(), [0.0; 2])];
    while let Some((parts, whole)) = open.pop() {
        let next = parts.last().map_or(0, |part| part.words.end);
        if next == words.len() {
            let score = judge(words, &parts, whole, space);
            if score > best.0 {
                best = (score, parts, whole);
            }
            continue;
        }
        // Long phrases are packed in bigger parts, or there would be too many
        // ways to try.
        let least = if words.len() > 8 {
            words.len().div_ceil(7)
        } else {
            1
        };
        for count in least..=MOST_TOGETHER.max(words.len().div_ceil(6) + 1) {
            let end = (next + count).min(words.len());
            for side in [Side::Under, Side::Beside] {
                if parts.is_empty() && side == Side::Beside {
                    continue;
                }
                let (mut parts, mut whole) = (parts.clone(), whole);
                add(&mut parts, &mut whole, next..end, side, shapes);
                open.push((parts, whole));
            }
            if end == words.len() {
                break;
            }
        }
    }
    (best.1, best.2)
}

/// Higher is better. Words should be big, none tiny next to the others, and
/// some should stand on their side.
fn judge(words: &[&str], parts: &[Part], whole: [f32; 2], space: [f32; 2]) -> f32 {
    let fit = (space[0] / whole[0]).min(space[1] / whole[1]);
    let sizes = parts.iter().map(|part| part.size * fit / space[1]);
    let smallest = sizes.clone().fold(f32::INFINITY, f32::min);
    let largest = sizes.fold(0.0, f32::max);
    // The size of a letter, on average. This gives the room to long words and
    // not to the little ones between them.
    let letters = |part: &Part| -> f32 {
        let count = |word: &&str| clusters(word).count();
        words[part.words.clone()].iter().map(count).sum::<usize>() as f32
    };
    let all: f32 = parts.iter().map(letters).sum();
    let typical: f32 = parts.iter().map(|part| part.size * letters(part)).sum();
    let typical = typical * fit / space[1] / all.max(1.0);
    let filled = whole[0] * whole[1] * fit * fit / (space[0] * space[1]);
    let cuts: f32 = parts
        .iter()
        .map(|part| cut_cost(words, part.words.end))
        .sum();
    let standing: usize = parts
        .iter()
        .filter(|part| part.side == Side::Beside)
        .map(|part| part.words.len())
        .sum();
    // Reading sideways is harder, so most words lie flat.
    let sideways = standing as f32 / words.len() as f32;
    let turned = match standing {
        0 if words.len() > 1 => 0.45,
        _ => 1.2 * (sideways - 0.4).max(0.0),
    };
    let tiny = (0.13 - smallest).max(0.0) * 9.0;
    let contrast = (largest / smallest - 4.0).max(0.0) * 0.15;
    0.8 * filled + 3.0 * typical - tiny - contrast - turned - 0.05 * cuts
}

pub fn lay_out(cue: &Cue, energy: f32, room: Room, fonts: &mut Fonts) -> Layout {
    let typed: Vec<&str> = cue.words.iter().map(|word| cue.word(word)).collect();
    let words: Vec<String> = typed.iter().map(|word| word.to_lowercase()).collect();
    let words: Vec<&str> = words.iter().map(|word| &**word).collect();
    let rtl = right_to_left(&cue.text).unwrap_or(false);
    let ranges = cut(cue, &typed, if energy > 0.6 { 6 } else { 7 });
    let starts: Vec<f64> = ranges.iter().map(|r| cue.words[r.start].start).collect();
    let mut phrases = Vec::with_capacity(ranges.len());
    for (index, range) in ranges.into_iter().enumerate() {
        let comes = match index {
            0 => cue.enters(),
            _ => starts[index] - LEAD,
        };
        let leaves = starts.get(index + 1).map_or(f64::INFINITY, |after| {
            after - LEAD - 0.8 * leave_seconds(energy) as f64
        });
        let seed = cue.look.rotate_left(7 * index as u32);
        let mut placed = arrange(&words[range.clone()], seed, cue, energy, room, fonts, rtl);
        for (placed, word) in placed.iter_mut().zip(&cue.words[range]) {
            // Guessed times are gathered towards the start of the phrase, so
            // that a word is early rather than late.
            let wait = word.start - starts[index];
            placed.comes = comes + if cue.exact { wait } else { wait * 0.6 };
        }
        phrases.push(Phrase {
            comes,
            leaves,
            words: placed,
        });
    }
    let mut all: Vec<&mut Placed> = phrases.iter_mut().flat_map(|p| &mut p.words).collect();
    let rooms: Vec<f32> = all.iter().map(|word| word.size * word.half[0]).collect();
    if let Some((index, act)) = keyword::choose(cue, &rooms, energy) {
        let word = &cue.words[index];
        all[index].act = Some((act, (word.end - word.start) as f32));
    }
    Layout { phrases }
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
    // Quiet phrases leave the screen mostly empty.
    let fill = (mix(0.62, 0.94, energy * 1.3) + 0.06 * strength(cue)) * room.fill();
    let screen = room.size;
    let space = [screen[0] * SPACE[0] * fill, screen[1] * SPACE[1] * fill];
    let (parts, whole) = pack(words, &shapes, space);
    let fit = (space[0] / whole[0]).min(space[1] / whole[1]);
    let corner = [
        (screen[0] - whole[0] * fit) / 2.0,
        screen[1] * MIDDLE - whole[1] * fit / 2.0,
    ];
    // The same words always stand the same way.
    let up = seed.is_multiple_of(3);
    let mut placed = Vec::with_capacity(words.len());
    for part in parts {
        let shapes = &shapes[part.words.clone()];
        let [long, top, bottom] = extent(shapes);
        let [mut left, down, wide, tall] = part.place;
        if rtl {
            // Read from the right, so the block grows to the left.
            left = whole[0] - left - wide;
        }
        let middle = [
            corner[0] + (left + wide / 2.0) * fit,
            corner[1] + (down + tall / 2.0) * fit,
        ];
        let angle = match part.side {
            Side::Under => 0.0,
            Side::Beside if up => -FRAC_PI_2,
            Side::Beside => FRAC_PI_2,
        };
        let size = part.size * fit;
        let across = row(&words[part.words.clone()], shapes, rtl);
        for ((index, shape), x) in part.words.clone().zip(shapes).zip(across) {
            let half = [shape.advance / 2.0, -0.3];
            // From the middle of the part to the middle of the word.
            let flat = [
                (x + half[0] - long / 2.0) * size,
                (half[1] - (top + bottom) / 2.0) * size,
            ];
            let turned = turn(flat, angle);
            placed.push(Placed {
                text: words[index].to_string(),
                comes: 0.0,
                middle: [middle[0] + turned[0], middle[1] + turned[1]],
                half: half.map(|side| side * size),
                size,
                angle,
                right_to_left: right_to_left(words[index]).unwrap_or(rtl),
                act: None,
            });
        }
    }
    placed
}

fn turn([x, y]: [f32; 2], angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

fn leave_seconds(energy: f32) -> f32 {
    mix(0.32, 0.14, energy)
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
    let arrive = mix(0.42, 0.22, energy);
    let leave = leave_seconds(energy);
    let twist = if moment.calm { 0.0 } else { TWIST };
    let centre = [moment.size[0] / 2.0, moment.size[1] * MIDDLE];
    let mut behind = Vec::new();
    let first = sprites.len();
    for phrase in &layout.phrases {
        let since = |time: f64| (moment.position - time) as f32;
        let going = (since(phrase.leaves) / leave).clamp(0.0, 1.0);
        let going = going.max(moment.leaving);
        // Life: a very slow push in, and a small kick on each beat.
        let push = 0.025 * (1.0 - (-since(phrase.comes).max(0.0) / 3.0).exp());
        let block = 1.0 + push + 0.01 * energy * moment.beat - 0.04 * going * going;
        for (index, word) in phrase.words.iter().enumerate() {
            // A line that was skipped into still makes an entrance.
            let age = since(word.comes).min(moment.age);
            let mut sprite = Sprite::new(&word.text, Face::Poster, word.size, with(look.ink, 1.0));
            sprite.right_to_left = word.right_to_left;
            // It snaps into place without swinging past it. Edges that go back and
            // forth would flicker.
            let here = ease_out(age / arrive);
            sprite.dissolve = if age < 0.0 || going >= 1.0 { 1.0 } else { 0.0 };
            // The newest word is the brightest.
            let past = phrase
                .words
                .get(index + 1)
                .map_or(0.0, |next| ease_out(since(next.comes) / 0.5));
            // The key word stays bright.
            let bright = if word.act.is_some() {
                1.0
            } else {
                mix(1.0, PAST, past)
            };
            let shown = here * here * bright * (1.0 - going) * (1.0 - going);
            sprite.fade(shown);
            sprite.scale = block * if moment.calm { 1.0 } else { 0.7 + 0.3 * here };
            let way = if index % 2 == 0 { 1.0 } else { -1.0 };
            sprite.angle = word.angle + way * twist * (1.0 - here);
            // Grow around the middle of the block, not of each word.
            sprite.at = [0, 1].map(|axis| {
                centre[axis] + (word.middle[axis] - centre[axis]) * block - word.half[axis]
            });
            if let Some((act, sung)) = word.act.filter(|(act, _)| !moment.calm || act.gentle()) {
                let moved = Move {
                    look,
                    screen: moment.size,
                    middle: [0, 1].map(|axis| sprite.at[axis] + word.half[axis]),
                    age,
                    sung,
                    exact: moment.cue.exact,
                    energy,
                    shown,
                };
                keyword::play(act, &mut sprite, &moved, &mut behind);
            }
            sprites.push(sprite);
        }
    }
    // Copies go behind all the words.
    sprites.splice(first..first, behind);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes(words: &[&str]) -> Vec<Shape> {
        let shape = |word: &&str| Shape {
            advance: 0.6 * word.chars().count() as f32,
            top: -0.75,
            bottom: 0.2,
        };
        words.iter().map(shape).collect()
    }

    #[test]
    fn parts_never_overlap_and_keep_every_word() {
        let lines: [&[&str]; 6] = [
            &["rise"],
            &["paper", "boats"],
            &["let", "the", "river", "carry", "me", "home"],
            &["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"],
            &["extraordinarily", "me"],
            &["la"; 40],
        ];
        for words in lines {
            let (parts, whole) = pack(words, &shapes(words), [1500.0, 800.0]);
            let packed: Vec<usize> = parts.iter().flat_map(|part| part.words.clone()).collect();
            assert_eq!(packed, (0..words.len()).collect::<Vec<_>>());
            for (index, part) in parts.iter().enumerate() {
                let [x, y, w, h] = part.place;
                assert!(x >= 0.0 && y >= 0.0, "{words:?}");
                assert!(x + w <= whole[0] + 0.01 && y + h <= whole[1] + 0.01);
                for [a, b, c, d] in parts[..index].iter().map(|part| part.place) {
                    let apart = x >= a + c || a >= x + w || y >= b + d || b >= y + h;
                    assert!(apart, "{words:?}");
                }
            }
        }
    }

    #[test]
    fn a_phrase_has_words_both_ways() {
        let words = ["let", "the", "river", "carry", "me", "home"];
        let (parts, _) = pack(&words, &shapes(&words), [1500.0, 800.0]);
        assert!(parts.iter().any(|part| part.side == Side::Beside));
        assert!(parts.iter().any(|part| part.side == Side::Under));
    }
}
