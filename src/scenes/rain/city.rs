//! The city outside: a few lights far out of focus in the dark, in a place of
//! their own for each song. Places are in screen heights, from the middle across
//! and the top down.

use bytemuck::{Pod, Zeroable};

use super::drops::Chance;
use crate::styles::{blend, mix};

/// Where the street meets the sky.
pub const HORIZON: f32 = 0.64;
/// No more lights than this, with their reflections.
pub const MOST_LIGHTS: usize = 64;
/// Lamps down the street.
const LAMPS: usize = 5;
const CARS: usize = 2;

/// The colours of a night. All in real light, not in the screen's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Night {
    pub sky: [f32; 3],
    pub haze: [f32; 3],
    pub street: [f32; 3],
    /// Nearly every light, and the one that is different.
    warm: [f32; 3],
    cool: [f32; 3],
}

/// Turns a screen colour into light.
fn light(hex: u32) -> [f32; 3] {
    [hex >> 16, hex >> 8, hex].map(|part| ((part & 255) as f32 / 255.0).powf(2.2))
}

/// Almost black, with only a hint of colour.
pub fn nights() -> [Night; 5] {
    [
        // Blue black and tungsten.
        [0x05070B, 0x171D28, 0x06080C, 0xDDB186, 0x8FA8BC],
        // Violet black and rose.
        [0x08060B, 0x201B27, 0x08070B, 0xDCA892, 0x9C9DBE],
        // Sea black and straw.
        [0x040909, 0x152223, 0x060A0A, 0xD9BA8C, 0x8DB0A9],
        // Ink and pale gold.
        [0x05060C, 0x151824, 0x07080E, 0xE0C09A, 0x91A2C6],
        // Coal and candle.
        [0x090806, 0x221E19, 0x0A0907, 0xDCAA78, 0x9BA8A6],
    ]
    .map(|colours| {
        let [sky, haze, street, warm, cool] = colours.map(light);
        Night {
            sky,
            haze,
            street,
            warm,
            cool,
        }
    })
}

impl Night {
    pub fn towards(&self, to: &Self, t: f32) -> Self {
        Self {
            sky: blend(self.sky, to.sky, t),
            haze: blend(self.haze, to.haze, t),
            street: blend(self.street, to.street, t),
            ..*to
        }
    }
}

/// A light as the graphics card draws it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Light {
    /// Middle, then half the width and height.
    pub place: [f32; 4],
    /// The colour, then 1 for a crisp disc and 0 for a soft glow.
    pub colour: [f32; 4],
}

struct Lamp {
    at: [f32; 2],
    radius: f32,
    colour: [f32; 3],
    /// 0 is far away, 1 is just outside.
    near: f32,
    /// When it breathes compared with the others, in turns.
    phase: f32,
    /// It is low enough for the street to show it again.
    reflects: bool,
}

struct Car {
    side: f32,
    /// Where it starts, as a share of its trip.
    start: f32,
    seconds: f32,
    colour: [f32; 3],
}

pub struct City {
    pub night: Night,
    pub seed: f32,
    lamps: Vec<Lamp>,
    cars: Vec<Car>,
    /// Where the street goes to.
    vanish: f32,
}

impl City {
    pub fn of(song: u64) -> Self {
        let mut chance = Chance::new(song);
        let nights = nights();
        let night = nights[chance.whole() as usize % nights.len()];
        let side = if chance.part() < 0.5 { -1.0 } else { 1.0 };
        let vanish = -side * chance.between(0.10, 0.24);
        let mut city = Self {
            night,
            seed: chance.between(0.0, 100.0),
            lamps: Vec::new(),
            cars: Vec::new(),
            vanish,
        };
        city.street_lamps(side, &mut chance);
        city.others(side, &mut chance);
        city.traffic(&mut chance);
        city
    }

    /// One row of lamps, getting smaller down the street. The other side of the
    /// picture stays empty.
    fn street_lamps(&mut self, side: f32, chance: &mut Chance) {
        for index in 0..LAMPS {
            let near = 1.0 / (1.0 + index as f32 * 0.85);
            let strength = mix(0.30, 0.74, near) * chance.between(0.85, 1.1);
            self.lamps.push(Lamp {
                at: [
                    self.vanish + side * (0.02 + 0.80 * near) + chance.between(-0.02, 0.02),
                    HORIZON - 0.02 - 0.42 * near + chance.between(-0.02, 0.02),
                ],
                radius: 0.010 + 0.085 * near,
                colour: self.night.warm.map(|part| part * strength),
                near,
                phase: chance.part(),
                reflects: true,
            });
        }
    }

    fn others(&mut self, side: f32, chance: &mut Chance) {
        let mut add = |across: f32, down: f32, radius: f32, colour: [f32; 3], near: f32| {
            self.lamps.push(Lamp {
                at: [across, down],
                radius,
                colour,
                near,
                phase: chance.part(),
                reflects: near < 1.0,
            });
        };
        let warm = |strength: f32| self.night.warm.map(|part| part * strength);
        let cool = self.night.cool.map(|part| part * 0.34);
        // The one cool light, low on the empty side.
        add(self.vanish - side * 0.55, HORIZON - 0.07, 0.036, cool, 0.45);
        // A window that someone left on.
        add(
            self.vanish - side * 0.22,
            HORIZON - 0.17,
            0.013,
            warm(0.2),
            0.2,
        );
        // Something very close, and very faint.
        add(-side * 0.72, 0.20, 0.17, warm(0.018), 1.3);
    }

    fn traffic(&mut self, chance: &mut Chance) {
        for index in 0..CARS {
            self.cars.push(Car {
                side: if index % 2 == 0 { -1.0 } else { 1.0 },
                start: index as f32 / CARS as f32 + chance.between(0.0, 0.2),
                seconds: chance.between(30.0, 42.0),
                colour: self.night.warm.map(|part| part * 0.30),
            });
        }
    }

    /// Every light as it is now. `swell` is the bass, followed smoothly, and
    /// `turned` is how far the music has moved the city along.
    pub fn lights(&self, turned: f32, time: f32, swell: f32, strength: f32, out: &mut Vec<Light>) {
        out.clear();
        for lamp in &self.lamps {
            let own = (turned * 0.9 + lamp.phase * std::f32::consts::TAU).sin();
            // Near lights move more than far ones, as if the room swayed.
            let sway = [
                0.020 * (turned * 0.37).sin() * lamp.near + 0.004 * own,
                0.008 * (turned * 0.29).cos() * lamp.near - 0.014 * swell * lamp.near,
            ];
            let at = [lamp.at[0] + sway[0], lamp.at[1] + sway[1]];
            let radius = lamp.radius * (1.0 + 0.16 * swell + 0.03 * own);
            let bright = strength * (0.78 + 0.45 * swell + 0.10 * own);
            let colour = lamp.colour.map(|part| part * bright);
            shine(at, radius, colour, lamp.reflects, out);
        }
        for car in &self.cars {
            let trip = (car.start + time / car.seconds).rem_euclid(1.0);
            let trip = if car.side < 0.0 { trip } else { 1.0 - trip };
            // Far away for most of the trip, then quickly past.
            let near = 1.0 / (1.0 + 11.0 * (1.0 - trip));
            let seen = smooth(trip / 0.15) * smooth((1.0 - trip) / 0.12);
            let bright = strength * seen * mix(0.35, 0.75, near * 2.0) * (0.9 + 0.2 * swell);
            let colour = car.colour.map(|part| part * bright);
            let middle = self.vanish + car.side * (0.012 + 0.62 * near);
            for wheel in [-1.0, 1.0] {
                let at = [middle + wheel * 0.085 * near, HORIZON + 0.012 + 0.20 * near];
                shine(at, 0.008 + 0.034 * near, colour, true, out);
            }
        }
        out.truncate(MOST_LIGHTS);
    }
}

/// A light, and its long reflection in the wet street.
fn shine(at: [f32; 2], radius: f32, colour: [f32; 3], reflects: bool, out: &mut Vec<Light>) {
    let [r, g, b] = colour;
    out.push(Light {
        place: [at[0], at[1], radius, radius],
        colour: [r, g, b, 1.0],
    });
    if reflects {
        // Long and broken up, from the edge of the street towards the viewer.
        let long = 0.05 + 0.34 * (HORIZON - at[1]).abs() + 1.6 * radius;
        let below = HORIZON.max(at[1]) + 0.015 + long;
        let [r, g, b] = colour.map(|part| part * 0.25);
        out.push(Light {
            place: [at[0], below, radius * 0.85 + 0.006, long],
            colour: [r, g, b, 0.0],
        });
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_always_has_the_same_city_and_songs_differ() {
        let lights = |song| {
            let mut lights = Vec::new();
            City::of(song).lights(3.0, 3.0, 0.4, 1.0, &mut lights);
            lights.iter().map(|light| light.place).collect::<Vec<_>>()
        };
        assert_eq!(lights(7), lights(7));
        assert_ne!(lights(7), lights(8));
        for song in 0..40 {
            assert!(lights(song).len() < MOST_LIGHTS, "song {song}");
        }
    }

    #[test]
    fn lights_never_jump() {
        let city = City::of(11);
        let bright = |time: f32| {
            let mut lights = Vec::new();
            city.lights(time, time, 0.5, 1.0, &mut lights);
            lights
        };
        for frame in 0..60 * 40 {
            let time = frame as f32 / 60.0;
            for (a, b) in bright(time).iter().zip(&bright(time + 1.0 / 60.0)) {
                assert!((a.colour[1] - b.colour[1]).abs() < 0.03, "at {time}");
            }
        }
    }
}
