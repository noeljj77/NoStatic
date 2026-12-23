//! The colours of the paper and its inks. One set for each song.

use crate::render::fonts::Face;
use crate::styles::{Look, blend};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub look: Look,
    /// Three inks for the printed shapes.
    pub prints: [[f32; 3]; 3],
}

const fn rgb(hex: u32) -> [f32; 3] {
    [
        (hex >> 16 & 255) as f32 / 255.0,
        (hex >> 8 & 255) as f32 / 255.0,
        (hex & 255) as f32 / 255.0,
    ]
}

const fn palette(
    paper: u32,
    ink: u32,
    accent: u32,
    [hot, halo]: [u32; 2],
    [a, b, c]: [u32; 3],
) -> Palette {
    Palette {
        look: Look {
            paper: rgb(paper),
            ink: rgb(ink),
            accent: rgb(accent),
            hot: rgb(hot),
            halo: rgb(halo),
            face: Face::Book,
            gravity: 1.0,
        },
        prints: [rgb(a), rgb(b), rgb(c)],
    }
}

const EMBER: [u32; 2] = [0xE2500F, 0xFFB257];

pub const PALETTES: [Palette; 6] = [
    // Cream and vermilion.
    palette(
        0xF1E9DA,
        0x211C1A,
        0xC93A22,
        EMBER,
        [0xDE4F32, 0xE8A63C, 0x2F5D62],
    ),
    // Harbour: pale blue and navy.
    palette(
        0xDFE6E6,
        0x13283D,
        0xC4472B,
        EMBER,
        [0x2F6690, 0xF0A35E, 0x9FC2CC],
    ),
    // Moss: leaf green on straw.
    palette(
        0xEBE7D3,
        0x1E2C22,
        0xA8481C,
        EMBER,
        [0x5F8054, 0xDDA63A, 0xC4663A],
    ),
    // Plum: blush and aubergine.
    palette(
        0xF2E0D9,
        0x35152C,
        0xA62A55,
        EMBER,
        [0xC2446B, 0xF0A07C, 0x5E4B8B],
    ),
    // Night: light ink on dark blue paper.
    palette(
        0x1B2333,
        0xF3EADB,
        0xF0A458,
        [0xFFB04A, 0xE8772E],
        [0x34507A, 0xB5603F, 0x5C7F92],
    ),
    // Pine: cream on deep green. Not red: big words changing on red paper are
    // exactly the kind of flashing to stay away from.
    palette(
        0x1C443D,
        0xF8EEDC,
        0xF3C050,
        [0xFFC868, 0xE8903A],
        [0x34705F, 0xC98A3A, 0x7FA58C],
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
            prints: std::array::from_fn(|i| blend(self.prints[i], to.prints[i], t)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How different two colours are, from 1 to 21, as accessibility
    /// guidelines measure it. Large text needs 3, and small text 4.5.
    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let light = |colour: [f32; 3]| {
            let [r, g, b] = colour.map(|c| c.powf(2.2));
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn words_are_always_readable() {
        for (index, palette) in PALETTES.iter().enumerate() {
            let look = palette.look;
            // The printed shapes are pale while there are words over them.
            let papers = palette
                .prints
                .map(|ink| blend(look.paper, ink, super::super::PALE));
            for paper in papers.into_iter().chain([look.paper]) {
                let unsung = blend(look.paper, look.ink, 0.5);
                assert!(contrast(look.ink, paper) >= 5.0, "ink {index}");
                assert!(contrast(look.accent, paper) >= 3.0, "accent {index}");
                assert!(contrast(unsung, paper) >= 2.0, "unsung {index}");
            }
            assert!(contrast(blend(look.paper, look.ink, 0.8), look.paper) >= 4.5);
        }
    }
}
