//! Shatter: solid letters that break into pieces on a strong beat, once the
//! line has been sung.

use super::block::{Block, Plan};
use super::{Look, Moment, UNSUNG, blend, ease_out, mix, with};
use crate::render::fonts::Face;
use crate::render::text::{Break, Sprite};

const COOL_SECONDS: f64 = 0.45;
/// The letters wait this long for the pieces of the last line to get away.
const WAIT: f32 = 0.12;

pub fn plan(_: &Look) -> Plan {
    Plan {
        face: Face::Poster,
        capitals: true,
        largest: [0.095, 0.24],
        space: [0.86, 0.7],
        middle: 0.48,
        line_height: 1.08,
    }
}

pub fn draw(block: &Block, moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Moment { cue, look, .. } = moment;
    let count = cue.words.len().max(1) as f32;
    let arrive = mix(0.5, 0.2, moment.energy);
    // The same words always break from the same place.
    let across = (cue.look % 97) as f32 / 97.0 - 0.5;
    let hit = [
        block.middle[0] + 0.5 * across * moment.size[0],
        block.middle[1] + 0.06 * moment.size[1],
    ];
    for (index, (word, placed)) in cue.words.iter().zip(&block.words).enumerate() {
        let order = index as f32 / count;
        let mut sprite = block.sprite(placed);
        let here = ease_out((moment.age - WAIT - 0.2 * order) / arrive);
        moment.sing(word, &mut sprite);
        // Broken pieces lose their colour at once. Bits of bright red flying about
        // would flicker.
        let heat = moment.heat(word, COOL_SECONDS) * (1.0 - moment.leaving * 8.0).max(0.0);
        sprite.rest = with(blend(look.paper, look.ink, UNSUNG), 1.0);
        sprite.ink = with(look.ink, 1.0);
        sprite.hot = with(look.accent, heat);
        // It lands from slightly nearer, like something with weight.
        sprite.scale = 1.0 + 0.06 * (1.0 - here) + 0.02 * heat * sprite.lit * moment.energy;
        sprite.fade(here);
        if moment.leaving > 0.0 {
            sprite.broken = Some(Break {
                gone: moment.leaving,
                from: hit,
                force: match moment.calm {
                    true => 0.25,
                    false => mix(0.65, 1.4, moment.energy.max(moment.strength())),
                },
                gravity: look.gravity,
            });
        }
        sprites.push(sprite);
    }
}
