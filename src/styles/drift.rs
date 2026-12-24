//! Drift: lines float in from far away, hang in front of the viewer, and pass
//! by on their way out.

use super::block::{Block, Plan};
use super::{Look, Moment, UNSUNG, blend, ease_out, mix, with};
use crate::render::text::Sprite;

/// How many times further away a line starts.
const FAR: f32 = 1.6;
/// How near it is when it is gone. Zero would be in the viewer's eye.
const NEAR: f32 = 0.42;
/// How much nearer it comes while it is being sung.
const CREEP: f32 = 0.06;
const COOL_SECONDS: f64 = 1.6;

pub fn plan(look: &Look) -> Plan {
    Plan {
        face: look.face,
        capitals: false,
        largest: [0.085, 0.165],
        space: [0.76, 0.56],
        middle: 0.48,
        line_height: 1.5,
    }
}

pub fn draw(block: &Block, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { cue, look, .. } = moment;
    let count = cue.words.len().max(1) as f32;
    let arrive = mix(0.95, 0.6, moment.energy);
    let creep = CREEP * (1.0 - (-moment.age / 4.0).exp());
    // The viewer sways a little, so near words move more than far ones.
    let sway = [
        (moment.position * 0.43).sin() as f32 * 0.016 * moment.size[1],
        (moment.position * 0.31).cos() as f32 * 0.012 * moment.size[1],
    ];
    for (index, (word, placed)) in cue.words.iter().zip(&block.words).enumerate() {
        let order = index as f32 / count;
        let mut sprite = block.sprite(placed);
        let here = ease_out((moment.age - 0.3 * arrive * order) / arrive);
        // Every word hangs at its own depth, from 0 to 1. The nearest pass first.
        let own = ((cue.look >> (index % 16 * 4)) & 15) as f32 / 15.0;
        let passing = (moment.leaving * 1.3 - 0.3 * own).clamp(0.0, 1.0);
        // Slow at first, then rushing past.
        let going = passing.powf(1.7);
        let away = (mix(FAR, 1.0, here) - creep) * mix(1.0, NEAR, going);
        let near = 1.0 / away;
        // They spread apart less than they grow, so letters don't sweep across
        // the screen.
        let apart = near.powf(mix(0.45, 0.85, passing));
        let place = |axis: usize| {
            let from_middle = placed.at[axis] + placed.half[axis] - block.middle[axis];
            block.middle[axis] + (from_middle + sway[axis] * (0.6 * own + going)) * apart
                - placed.half[axis]
        };
        sprite.at = [place(0), place(1)];
        sprite.scale = near;

        moment.sing(word, &mut sprite);
        // Only a word that has all but arrived lights up. Bright letters on the
        // move would flicker.
        sprite.lit = sprite.lit.min(((here - 0.75) / 0.2).clamp(0.0, 1.0));
        let heat = moment.heat(word, COOL_SECONDS) * (1.0 - passing * 4.0).max(0.0);
        sprite.rest = with(blend(look.paper, look.ink, UNSUNG), 1.0);
        sprite.ink = with(look.ink, 1.0);
        sprite.hot = with(look.hot, 0.55 * heat);
        sprite.halo = with(look.halo, heat * (0.3 + 0.3 * moment.strength()));
        // Only words at the right distance are sharp. The others are soft and
        // faint, as sharp letters rushing across the screen would flicker.
        sprite.blur = (1.0 - here * here).max(passing * 3.2);
        sprite.fade(((here - 0.5) / 0.5).max(0.0) * (1.0 - passing).powi(3));
        sprites.push(sprite);
    }
}
