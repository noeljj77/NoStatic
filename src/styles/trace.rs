//! Trace: a point of light draws the outline of each word, which fills in as it
//! is sung. Afterwards the light goes back the way it came.

use super::block::{Block, Plan};
use super::{Look, Moment, ease_out, mix, with};
use crate::lyrics::timing::LEAD;
use crate::render::text::Sprite;

/// Seconds to draw a word: at least, and at most.
const DRAWING: [f64; 2] = [0.45, 1.0];
const FILLING: f64 = 0.4;
const COOL_SECONDS: f64 = 0.8;

pub fn plan(look: &Look) -> Plan {
    Plan {
        face: look.face,
        capitals: false,
        largest: [0.115, 0.185],
        space: [0.8, 0.64],
        middle: 0.48,
        line_height: 1.3,
    }
}

pub fn draw(block: &Block, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { cue, look, .. } = moment;
    let count = cue.words.len().max(1) as f64;
    // Without real times, spread out the guess less, so it is early not late.
    let sure = if cue.exact { 1.0 } else { 0.75 };
    for (index, (word, placed)) in cue.words.iter().zip(&block.words).enumerate() {
        let mut sprite = block.sprite(placed);
        let sung = cue.start + (word.start - cue.start) * sure - LEAD;
        // The whole outline is there soon, so the line can be read ahead.
        let from = cue.enters() + 0.35 * index as f64 / count;
        let long = (sung - from).clamp(DRAWING[0], DRAWING[1]);
        // A line that was skipped into is still drawn first.
        let skipped = (moment.position - cue.enters() - moment.age as f64).max(0.0);
        let drawn = ((moment.position - from - skipped) / long).clamp(0.0, 1.0);
        let fills = sung.max(from + skipped + long);
        let filled = ((moment.position - fills) / FILLING).clamp(0.0, 1.0);
        let going = moment.leaving;
        // First the ink goes, then the line runs back.
        let back = (1.0 - ease_out(going / 0.45)).min(filled as f32);
        let line = drawn as f32 * (1.0 - ((going - 0.25) / 0.75).max(0.0));
        sprite.trace = Some(if back > 0.0 { 1.0 + back } else { line });

        let heat = moment.heat(word, COOL_SECONDS) * filled as f32 * (1.0 - going);
        sprite.ink = with(look.ink, 1.0);
        sprite.hot = with(look.hot, heat);
        sprite.halo = with(look.halo, heat * mix(0.3, 0.8, moment.strength()));
        sprite.scale = 1.0 + 0.012 * moment.beat * moment.energy * filled as f32;
        if going >= 1.0 || drawn <= 0.0 {
            sprite.dissolve = 1.0;
        }
        sprites.push(sprite);
    }
}
