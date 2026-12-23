//! Ink: words bleed in like ink dropped into water, then thin out and are gone.

use super::block::{Block, Plan};
use super::{Look, Moment, UNSUNG, blend, ease_out, mix, with};
use crate::render::text::Sprite;

const COOL_SECONDS: f64 = 1.4;

pub fn plan(look: &Look) -> Plan {
    Plan {
        face: look.face,
        capitals: false,
        largest: [0.095, 0.155],
        space: [0.8, 0.6],
        middle: 0.47,
        line_height: 1.5,
    }
}

pub fn draw(block: &Block, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { cue, look, .. } = moment;
    let tall = moment.size[1];
    let count = cue.words.len().max(1) as f32;
    let arrive = mix(1.1, 0.5, moment.energy);
    for (index, (word, placed)) in cue.words.iter().zip(&block.words).enumerate() {
        let order = index as f32 / count;
        let mut sprite = block.sprite(placed);
        // Entrance: a cloud that gathers into letters.
        let here = ((moment.age - 0.35 * arrive * order) / arrive).clamp(0.0, 1.0);
        // Exit: the letters let go of their edges and rise.
        let going = ease_out(moment.leaving * 1.25 - 0.25 * order);
        // Life: each word takes on its full colour as it is sung.
        moment.sing(word, &mut sprite);
        let heat = moment.heat(word, COOL_SECONDS);
        sprite.bleed = (1.0 - ease_out(here)).max(going);
        sprite.at[1] -= 0.03 * going * tall;
        sprite.scale = 1.0 + 0.05 * going;
        sprite.rest = with(blend(look.paper, look.ink, UNSUNG), 1.0);
        sprite.ink = with(look.ink, 1.0);
        sprite.hot = with(look.accent, 0.8 * heat);
        sprite.halo = with(look.accent, heat * (0.22 + 0.2 * moment.strength()));
        sprite.fade((here * 2.0).min(1.0) * (1.0 - going));
        if going >= 1.0 {
            sprite.dissolve = 1.0;
        }
        sprites.push(sprite);
    }
}
