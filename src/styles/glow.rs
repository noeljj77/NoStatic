//! Glow: words burn into the page as they are sung, then cool like embers.

use super::layout::{balanced, row, width};
use super::{Moment, blend, ease_out, mix, strength, with};
use crate::lyrics::timing::Cue;
use crate::lyrics::words::right_to_left;
use crate::render::fonts::{Face, Fonts, Shape};
use crate::render::text::Sprite;

const MOST_ROWS: usize = 4;
/// Between baselines, in font sizes.
const LINE_HEIGHT: f32 = 1.42;
/// Seconds for a word to cool to a third of its heat.
const COOL_SECONDS: f64 = 1.1;
/// The shortest time to light a word, so a quick one doesn't blink.
const QUICKEST: f64 = 0.18;
/// How visible words are before they are sung.
const UNSUNG: f32 = 0.5;

pub struct Layout {
    size: f32,
    /// Where each word's baseline starts.
    places: Vec<[f32; 2]>,
}

pub fn lay_out(cue: &Cue, energy: f32, screen: [f32; 2], fonts: &mut Fonts) -> Layout {
    let words: Vec<&str> = cue.words.iter().map(|word| cue.word(word)).collect();
    let shapes: Vec<Shape> = words
        .iter()
        .map(|word| fonts.measure(word, Face::Book))
        .collect();
    let [wide, tall] = screen;
    let space = [wide * 0.8, tall * 0.62];
    // Quiet lines are small in a lot of space. Loud ones, and ones that keep
    // coming back, are bigger.
    let largest = tall * (mix(0.092, 0.15, energy) + 0.025 * strength(cue));

    let fit = |rows: usize| {
        let breaks = balanced(&words, &shapes, rows);
        let widest = breaks
            .iter()
            .map(|row| width(&shapes[row.clone()]))
            .fold(0.01, f32::max);
        let size = largest
            .min(space[0] / widest)
            .min(space[1] / (breaks.len() as f32 * LINE_HEIGHT));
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
    let line = size * LINE_HEIGHT;
    let top = tall * 0.47 - line * breaks.len() as f32 / 2.0;
    let mut places = vec![[0.0; 2]; words.len()];
    for (index, range) in breaks.iter().enumerate() {
        let shapes = &shapes[range.clone()];
        let long = width(shapes) * size;
        let left = match (ragged, rtl) {
            (true, false) => (wide - block) / 2.0,
            (true, true) => (wide + block) / 2.0 - long,
            (false, _) => (wide - long) / 2.0,
        };
        let baseline = top + line * (index as f32 + 0.72);
        let across = row(&words[range.clone()], shapes, rtl);
        for (place, x) in places[range.clone()].iter_mut().zip(across) {
            *place = [left + x * size, baseline];
        }
    }
    Layout { size, places }
}

/// The words, so their pictures can be made before they are needed.
pub fn prepare(layout: &Layout, cue: &Cue, sprites: &mut Vec<Sprite>) {
    for word in &cue.words {
        sprites.push(Sprite::new(
            cue.word(word),
            Face::Book,
            layout.size,
            [0.0; 4],
        ));
    }
}

pub fn draw(layout: &Layout, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { cue, look, .. } = moment;
    let tall = moment.size[1];
    let count = cue.words.len().max(1) as f32;
    let arrive = mix(0.7, 0.3, moment.energy);
    for (index, (word, place)) in cue.words.iter().zip(&layout.places).enumerate() {
        let order = index as f32 / count;
        let text = cue.word(word);
        let mut sprite = Sprite::new(text, Face::Book, layout.size, [0.0; 4]);
        sprite.right_to_left = right_to_left(text).unwrap_or(false);

        // Entrance: the words settle onto the page, one just after another.
        let here = ease_out((moment.age - 0.25 * order) / arrive);
        // Exit: they crumble and rise, like ash.
        let going = (moment.leaving * 1.3 - 0.3 * order).clamp(0.0, 1.0);
        sprite.dissolve = going.max(1.0 - here);
        let drift = 0.02 * (1.0 - here) - 0.035 * going * going;
        sprite.at = [place[0], place[1] + drift * tall];

        // Life.
        let long = (word.end - word.start).max(QUICKEST);
        let sung = ((moment.position - word.start) / long) as f32;
        sprite.lit = sung.clamp(0.0, 1.0);
        // A guess gets a wide, soft edge, so being a little off doesn't show.
        sprite.soft = if cue.exact { 0.2 } else { 0.7 };
        let cooling = (moment.position - word.start - long).max(0.0) / COOL_SECONDS;
        let heat = (-cooling).exp() as f32 * mix(0.75, 1.0, moment.energy.max(moment.strength()));
        let heat = heat * (1.0 - going);
        sprite.rest = with(blend(look.paper, look.ink, UNSUNG), 1.0);
        sprite.ink = with(look.ink, 1.0);
        sprite.hot = with(look.hot, heat);
        sprite.halo = with(look.halo, heat * (0.6 + 0.4 * moment.strength()));
        let glowing = heat * sprite.lit;
        sprite.scale = 1.0 + 0.025 * glowing + 0.012 * glowing * moment.beat;
        sprites.push(sprite);
    }
}
