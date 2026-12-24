//! The colours of the dust, and of words in front of it. One set for each song.

use crate::render::fonts::Face;
use crate::styles::{Look, blend};

/// The brightest the dust may be while there are words over it, and where small
/// messages go. In linear light, from 0 to 1.
pub const CALM: f32 = 0.05;
/// The brightest it may be the rest of the time.
pub const OPEN: f32 = 0.32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub look: Look,
    /// Where there is no dust and no light.
    pub deep: [f32; 3],
    /// The dust, and its edges where they catch the light. Both quiet.
    pub veil: [f32; 3],
    pub edge: [f32; 3],
}

const fn rgb(hex: u32) -> [f32; 3] {
    [
        (hex >> 16 & 255) as f32 / 255.0,
        (hex >> 8 & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
    ]
}

const fn palette([ink, accent, hot, halo]: [u32; 4], [deep, veil, edge]: [u32; 3]) -> Palette {
    Palette {
        look: Look {
            // Only used to work out how faint unsung words are. A little
            // lighter than the dust ever is behind them, so they stand out.
            paper: rgb(0x262422),
            ink: rgb(ink),
            accent: rgb(accent),
            hot: rgb(hot),
            halo: rgb(halo),
            face: Face::Light,
            gravity: 0.0,
        },
        deep: rgb(deep),
        veil: rgb(veil),
        edge: rgb(edge),
    }
}

pub const PALETTES: [Palette; 5] = [
    // Ash and bone.
    palette(
        [0xDBD6CD, 0xE6CFAC, 0xE8DAC3, 0x5E564C],
        [0x060606, 0x6E6C6A, 0xCFC6B8],
    ),
    // Slate and linen.
    palette(
        [0xD8D9D5, 0xC5D3D5, 0xE6DDCF, 0x525A5D],
        [0x050607, 0x5D696F, 0xC9C6BE],
    ),
    // Smoke and copper.
    palette(
        [0xDCD6CF, 0xE6C5AD, 0xE9D5C4, 0x604E48],
        [0x060606, 0x656365, 0xCDA791],
    ),
    // Sage and straw.
    palette(
        [0xD9D8CE, 0xD5CFA9, 0xE6DEC2, 0x585749],
        [0x050606, 0x5F6963, 0xC9C4A6],
    ),
    // Dusk and sand.
    palette(
        [0xDCD6CA, 0xE2CA9E, 0xE8D9BA, 0x605640],
        [0x060606, 0x696763, 0xD3BD97],
    ),
];

impl Palette {
    pub fn of(song: u64) -> Self {
        // Mixed up first, so songs with similar numbers differ.
        let mixed = song.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
        PALETTES[mixed as usize % PALETTES.len()]
    }

    /// Part of the way from one to another.
    pub fn towards(&self, to: &Self, t: f32) -> Self {
        let (a, b) = (&self.look, &to.look);
        Self {
            look: Look {
                paper: blend(a.paper, b.paper, t),
                ink: blend(a.ink, b.ink, t),
                accent: blend(a.accent, b.accent, t),
                hot: blend(a.hot, b.hot, t),
                halo: blend(a.halo, b.halo, t),
                ..*b
            },
            deep: blend(self.deep, to.deep, t),
            veil: blend(self.veil, to.veil, t),
            edge: blend(self.edge, to.edge, t),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::MOTE;
    use super::*;

    fn light(colour: [f32; 3]) -> f32 {
        let [r, g, b] = colour.map(|c| c.powf(2.2));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// How different two lights are, from 1 to 21, as accessibility guidelines
    /// measure it.
    fn contrast(a: f32, b: f32) -> f32 {
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn words_are_always_readable() {
        // The shader never lets dust be brighter than this behind words. A mote
        // in front lightens both, which brings them nearer to each other.
        let dust = CALM.powf(1.0 / 2.2);
        let through = |colour: [f32; 3]| light(colour.map(|c| c + MOTE * (1.0 - c)));
        for (index, palette) in PALETTES.iter().enumerate() {
            let look = palette.look;
            let unsung = blend(look.paper, look.ink, 0.5);
            let worst = |colour| {
                let bare = contrast(light(colour), CALM);
                bare.min(contrast(through(colour), through([dust; 3])))
            };
            assert!(worst(look.ink) >= 5.0, "ink {index}: {}", worst(look.ink));
            assert!(worst(look.hot) >= 5.0, "hot {index}: {}", worst(look.hot));
            assert!(worst(look.accent) >= 5.0, "accent {index}");
            assert!(worst(unsung) >= 2.0, "unsung {index}: {}", worst(unsung));
        }
    }
}
