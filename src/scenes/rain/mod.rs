//! Rainy Window: a city at night behind wet, fogged glass. The words are
//! wiped into the fog, and light comes through them.
//!
//! Bass moves the lights outside. Beats let big drops go, and each clears a
//! track through the fog on its way down.

mod city;
mod drops;
mod fog;
mod gpu;

use self::city::{City, HORIZON, Light, Night};
use self::drops::{Glass, Piece, Weather};
use self::gpu::{CityUniforms, DropInstance, Frame, GlassUniforms, Rain, TrackInstance};
use super::{Scene, SceneInput};
use crate::render::fonts::{Face, Fonts};
use crate::render::gpu::Canvas;
use crate::render::text::{Sprite, TextRenderer};
use crate::styles::{Look, Performer, Style, mix, with};

/// Words are drawn as a mask, so these are not colours but channels: red is how
/// much has been sung, green is heat, and blue is light around the word.
const MASK: Look = Look {
    paper: [0.0; 3],
    ink: [1.0, 0.0, 0.0],
    accent: [1.0, 0.7, 0.0],
    hot: [1.0, 1.0, 0.0],
    halo: [0.0, 0.0, 1.0],
    face: Face::Hand,
    gravity: 1.0,
};
/// The light that comes through wiped glass, and the same as it is sung. Each
/// is as bright as white would be, so only `SUNG` and `UNSUNG` set how bright.
const PALE: [f32; 3] = [1.07, 0.99, 0.89];
const WARM: [f32; 3] = [1.30, 0.945, 0.55];
/// How bright letters are, in real light.
const SUNG: f32 = 0.80;
const UNSUNG: f32 = 0.20;
/// The brightest the glass can be behind words, and when it is alone.
const BEHIND: f32 = 0.055;
const ALONE: f32 = 0.55;
/// Seconds for one song's city to fade into the next one's.
const MOVE_SECONDS: f32 = 2.4;

pub struct RainScene {
    rain: Rain,
    glass: Glass,
    words: Performer,
    city: City,
    before: Night,
    song: Option<u64>,
    moved: f32,
    last: f32,
    /// How much the glass has the screen to itself, from 0 to 1.
    presence: f32,
    /// The bass, followed slowly, so the lights breathe and never blink.
    swell: f32,
    /// How far the music has moved the city along.
    turned: f32,
    /// How many words of the line have been sung.
    sung: usize,
    wide: f32,
    lights: Vec<Light>,
    pieces: Vec<Piece>,
    tracks: Vec<TrackInstance>,
    drops: Vec<DropInstance>,
}

impl RainScene {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let city = City::of(0);
        let wide = 16.0 / 9.0;
        Self {
            rain: Rain::new(device, queue, format),
            glass: Glass::new(1, wide),
            words: Performer::default(),
            before: city.night,
            city,
            song: None,
            moved: f32::NEG_INFINITY,
            last: 0.0,
            presence: 1.0,
            swell: 0.0,
            turned: 0.0,
            sung: 0,
            wide,
            lights: Vec::new(),
            pieces: Vec::new(),
            tracks: Vec::new(),
            drops: Vec::new(),
        }
    }

    /// Fades to the city of a new song. Gives the colours of the night, and how
    /// bright the lights are.
    fn travel(&mut self, input: &SceneInput) -> (Night, f32) {
        let gone = |moved: f32| ((input.time - moved) / MOVE_SECONDS).clamp(0.0, 1.0);
        if self.song != Some(input.song) {
            self.before = self.before.towards(&self.city.night, gone(self.moved));
            // The first song doesn't need to fade from anything.
            let first = self.song.is_none();
            self.moved = if first { f32::NEG_INFINITY } else { input.time };
            self.song = Some(input.song);
            self.city = City::of(input.song);
        }
        let t = gone(self.moved);
        let t = t * t * (3.0 - 2.0 * t);
        (self.before.towards(&self.city.night, t), t)
    }

    /// Moves everything on by a frame.
    fn follow(&mut self, input: &SceneInput, words: bool) {
        let step = (input.time - self.last).clamp(0.0, 0.1);
        self.last = input.time;
        let audio = &input.audio;
        let towards = |now: &mut f32, goal: f32, seconds: f32| {
            *now += (goal - *now) * (1.0 - (-step / seconds).exp());
        };
        // Fog over in time for the words, and clear slowly after them.
        let goal = if words { 0.0 } else { 1.0 };
        towards(&mut self.presence, goal, if words { 0.5 } else { 1.8 });
        let rising = audio.bass > self.swell;
        towards(&mut self.swell, audio.bass, if rising { 0.3 } else { 0.8 });
        self.turned += step * (0.35 + 0.5 * audio.energy + 0.9 * self.swell);
        let weather = Weather {
            loudness: audio.loudness,
            bass: audio.bass,
            beat: audio.onset,
            presence: self.presence,
        };
        self.glass.pass(step, &weather);
    }

    /// Lets a drop run from under a word that was just sung.
    fn drip(&mut self, input: &SceneInput, sprites: &[Sprite], tall: f32, fonts: &mut Fonts) {
        let whole =
            |sprite: &&Sprite| sprite.lit >= 0.8 && sprite.dissolve == 0.0 && sprite.ink[3] >= 1.0;
        let sung = sprites.iter().filter(whole).count();
        let newest = sprites.iter().rfind(whole);
        if let Some(sprite) = newest.filter(|_| sung > self.sung) {
            let long = fonts.measure(&sprite.text, sprite.face).advance * sprite.size;
            // The same moment always drips from the same place.
            let chance = (input.position * 7.3).fract() as f32;
            let at = underside(sprite, long, chance).map(|place| place / tall);
            // Not from every word.
            if (chance * 17.0).fract() < 0.6 {
                self.glass.drip(at, 0.0052 + 0.0026 * chance);
            }
        }
        self.sung = sung;
    }

    /// Turns the drops and their tracks into what the graphics card draws.
    fn collect(&mut self) {
        self.pieces.clear();
        self.glass.pieces(&mut self.pieces);
        self.tracks.clear();
        let track = |piece: &Piece| TrackInstance {
            ends: [piece.from[0], piece.from[1], piece.to[0], piece.to[1]],
            state: [
                piece.widths[0],
                piece.widths[1],
                piece.clear[0],
                piece.clear[1],
            ],
            lit: piece.lit,
        };
        self.tracks.extend(self.pieces.iter().map(track));
        self.drops.clear();
        self.drops.extend(self.glass.drops().iter().map(|drop| {
            // Still drops make room for the words, which can be anywhere.
            let step_back = if drop.running() { 0.0 } else { 0.4 };
            let radius = drop.radius * (1.0 - step_back * (1.0 - self.presence));
            let tall = radius * (1.06 + 0.55 * drop.stretch);
            DropInstance {
                place: [drop.at[0], drop.at[1], radius, tall],
                state: [drop.seed, drop.stretch, drop.lit, 0.0],
            }
        }));
    }
}

/// A place on the side of a word that faces down, however it is turned. `along`
/// says where on that side, from 0 to 1.
fn underside(sprite: &Sprite, long: f32, along: f32) -> [f32; 2] {
    let (sin, cos) = sprite.angle.sin_cos();
    let along = 0.3 * (2.0 * along - 1.0);
    // From the point it turns around, which is the middle of the small letters.
    let half = [long / 2.0, 0.27 * sprite.size];
    let from_middle = if cos.abs() * half[0] > sin.abs() * half[1] && cos.abs() > 0.3 {
        [along * long, half[1] * cos.signum()]
    } else {
        [half[0] * 0.96 * sin.signum(), along * half[1]]
    };
    let [x, y] = from_middle.map(|part| part * sprite.scale);
    [
        sprite.at[0] + half[0] + x * cos - y * sin,
        sprite.at[1] - 0.3 * sprite.size + x * sin + y * cos,
    ]
}

/// Whether there are words now, or will be very soon.
fn words_soon(input: &SceneInput) -> bool {
    let soon =
        |line: &std::sync::Arc<crate::lyrics::timing::Cue>| line.enters() - input.position < 1.2;
    !input.lyrics_hidden && (input.line.is_some() || input.next.is_some_and(soon))
}

impl Scene for RainScene {
    fn name(&self) -> &'static str {
        "Rainy Window"
    }

    fn style(&self) -> Style {
        Style::Ink
    }

    fn lively(&self) -> f32 {
        0.12
    }

    fn draw(&mut self, input: &SceneInput, canvas: &Canvas, text: &mut TextRenderer) {
        let [width, tall] = canvas.size;
        if (width / tall - self.wide).abs() > 0.001 {
            self.wide = width / tall;
            self.glass.resize(self.wide);
        }
        let (night, arrived) = self.travel(input);
        self.follow(input, words_soon(input));

        let mut words = std::mem::take(&mut self.words);
        let sprites = words.perform(input, &MASK, canvas.size, &mut text.fonts);
        self.drip(input, sprites, tall, &mut text.fonts);
        self.collect();
        let mut lights = std::mem::take(&mut self.lights);
        // The lights step back for the words.
        let bright = arrived * mix(0.55, 1.0, self.presence);
        self.city
            .lights(self.turned, input.time, self.swell, bright, &mut lights);

        // Words may still be leaving after the glass has the screen back.
        let written = sprites
            .iter()
            .any(|sprite| sprite.dissolve < 1.0 && sprite.rest[3].max(sprite.ink[3]) > 0.0);
        let calm = 1.0 - self.presence;
        let frame = Frame {
            city: CityUniforms {
                sky: [night.sky[0], night.sky[1], night.sky[2], self.wide],
                haze: [night.haze[0], night.haze[1], night.haze[2], self.city.seed],
                street: with(night.street, 1.0),
                horizon: [HORIZON, 0.0, 0.0, 0.0],
            },
            glass: GlassUniforms {
                size: canvas.size,
                time: input.time,
                words: if written { 1.0 } else { 0.0 },
                fog: [
                    0.42 * night.haze[0],
                    0.42 * night.haze[1],
                    0.42 * night.haze[2],
                    mix(0.66, 0.88, calm),
                ],
                pale: [PALE[0], PALE[1], PALE[2], SUNG],
                warm: [WARM[0], WARM[1], WARM[2], UNSUNG],
                limit: [BEHIND, ALONE, (calm * 1.12).min(1.0), 0.0],
            },
            lights: &lights,
            tracks: &self.tracks,
            drops: &self.drops,
        };
        let mask = self.rain.prepare(canvas, &frame);
        text.draw(
            &Canvas {
                view: &mask,
                ..*canvas
            },
            sprites,
        );
        self.rain.finish(canvas, self.drops.len());
        self.lights = lights;
        self.words = words;
    }

    fn ink(&self, _: f32) -> [f32; 3] {
        [0.86, 0.83, 0.79]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bright([r, g, b]: [f32; 3]) -> f32 {
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// As accessibility guidelines measure it, from 1 to 21.
    fn contrast(a: f32, b: f32) -> f32 {
        (a + 0.05) / (b + 0.05)
    }

    #[test]
    fn drops_hang_from_the_lowest_side_of_a_turned_word() {
        let mut sprite = Sprite::new("rain", Face::Hand, 100.0, [1.0; 4]);
        sprite.at = [500.0, 500.0];
        let middle = [600.0, 470.0];
        for degrees in [-90.0f32, -60.0, -20.0, 0.0, 35.0, 90.0, 180.0] {
            sprite.angle = degrees.to_radians();
            for along in [0.0, 0.5, 1.0] {
                let [x, y] = underside(&sprite, 200.0, along);
                let far = (x - middle[0]).hypot(y - middle[1]);
                assert!(far < 105.0, "{degrees}: {x} {y}");
                if along == 0.5 {
                    assert!(y > middle[1] + 5.0, "{degrees}: {y}");
                }
            }
        }
    }

    #[test]
    fn words_are_always_readable() {
        // The shader never lets the glass behind words get brighter than this.
        for colour in [PALE, WARM] {
            let own = bright(colour);
            assert!((own - 1.0).abs() < 0.03, "{own}");
            // Water and beads can make a letter this much darker.
            assert!(contrast(SUNG * own * 0.9, BEHIND) >= 5.0);
            assert!(contrast(UNSUNG * own * 0.86, BEHIND) >= 2.0);
        }
    }
}
