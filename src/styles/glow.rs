//! Glow: words burn into the page as they are sung, then cool like embers.

use super::block::{Block, Plan};
use super::{Look, Moment, UNSUNG, blend, ease_out, mix, with};
use crate::render::text::Sprite;

/// Seconds for a word to cool to a third of its heat.
const COOL_SECONDS: f64 = 1.1;

pub fn plan(look: &Look) -> Plan {
    Plan {
        face: look.face,
        capitals: false,
        largest: [0.092, 0.15],
        space: [0.8, 0.62],
        middle: 0.485,
        line_height: 1.42,
    }
}

pub fn draw(block: &Block, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { cue, look, .. } = moment;
    let tall = moment.size[1];
    let count = cue.words.len().max(1) as f32;
    let arrive = mix(0.7, 0.3, moment.energy);
    for (index, (word, placed)) in cue.words.iter().zip(&block.words).enumerate() {
        let order = index as f32 / count;
        let mut sprite = block.sprite(placed);

        // Entrance: the words settle onto the page, one just after another.
        let here = ease_out((moment.age - 0.25 * order) / arrive);
        // Exit: they crumble and rise, like ash.
        let going = (moment.leaving * 1.3 - 0.3 * order).clamp(0.0, 1.0);
        sprite.dissolve = going.max(1.0 - here);
        let drift = 0.02 * (1.0 - here) - 0.035 * going * going;
        sprite.at[1] += drift * tall;

        // Life.
        moment.sing(word, &mut sprite);
        let heat = moment.heat(word, COOL_SECONDS)
            * mix(0.75, 1.0, moment.energy.max(moment.strength()))
            * (1.0 - going);
        sprite.rest = with(blend(look.paper, look.ink, UNSUNG), 1.0);
        sprite.ink = with(look.ink, 1.0);
        sprite.hot = with(look.hot, heat);
        sprite.halo = with(look.halo, heat * (0.6 + 0.4 * moment.strength()));
        let glowing = heat * sprite.lit;
        sprite.scale = 1.0 + 0.025 * glowing + 0.012 * glowing * moment.beat;
        sprites.push(sprite);
    }
}
