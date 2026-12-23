//! Ways for words to appear, live and leave. Any scene can use any of them.

pub mod glow;
pub mod kinetic;
pub mod layout;

use std::sync::Arc;

use crate::lyrics::timing::Cue;
use crate::render::fonts::{Face, Fonts};
use crate::render::text::{Anchor, Sprite};
use crate::scenes::SceneInput;

/// How long a line takes to leave, in seconds. A quiet one takes longer.
const LEAVE_SECONDS: (f32, f32) = (0.45, 0.26);
/// Lines that keep coming back stop getting stronger after this many times.
const MOST_RETURNS: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Glow,
    Kinetic,
}

impl Style {
    pub fn next(self) -> Self {
        match self {
            Self::Glow => Self::Kinetic,
            Self::Kinetic => Self::Glow,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Glow => "Glow",
            Self::Kinetic => "Kinetic",
        }
    }
}

/// The colours a scene lends to its words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// What the words are on.
    pub paper: [f32; 3],
    pub ink: [f32; 3],
    /// For the words that matter most.
    pub accent: [f32; 3],
    /// A word as it burns, and the light it gives off.
    pub hot: [f32; 3],
    pub halo: [f32; 3],
}

/// A line on its way through the scene.
struct Performance {
    cue: Arc<Cue>,
    style: Style,
    layout: Layout,
    /// The size of screen it was laid out for.
    size: [f32; 2],
    /// How energetic the song was when it came in, from 0 to 1.
    energy: f32,
    came: f32,
    left: Option<f32>,
}

enum Layout {
    Glow(glow::Layout),
    Kinetic(kinetic::Layout),
}

/// What a style needs to know to draw a line.
pub struct Moment<'a> {
    pub cue: &'a Cue,
    pub look: &'a Look,
    /// Pixels.
    pub size: [f32; 2],
    /// Seconds into the song.
    pub position: f64,
    pub energy: f32,
    pub beat: f32,
    /// Seconds since the line came in.
    pub age: f32,
    /// 0 while the line is here, up to 1 when it is gone.
    pub leaving: f32,
}

impl Moment<'_> {
    /// 0 the first time a line is sung, rising to 1 as it keeps coming back.
    pub fn strength(&self) -> f32 {
        strength(self.cue)
    }
}

fn strength(cue: &Cue) -> f32 {
    cue.returns.min(MOST_RETURNS) as f32 / MOST_RETURNS as f32
}

impl Layout {
    fn new(cue: &Cue, style: Style, energy: f32, size: [f32; 2], fonts: &mut Fonts) -> Self {
        match style {
            Style::Glow => Self::Glow(glow::lay_out(cue, energy, size, fonts)),
            Style::Kinetic => Self::Kinetic(kinetic::lay_out(cue, energy, size, fonts)),
        }
    }
}

/// The next line's words, so their pictures can be made before they are needed.
struct Ready {
    cue: Arc<Cue>,
    style: Style,
    energy: f32,
    size: [f32; 2],
    sprites: Vec<Sprite>,
}

/// Puts the right lines on screen in the chosen style.
#[derive(Default)]
pub struct Performer {
    lines: Vec<Performance>,
    ready: Option<Ready>,
    sprites: Vec<Sprite>,
}

impl Performer {
    pub fn perform(
        &mut self,
        input: &SceneInput,
        look: &Look,
        size: [f32; 2],
        fonts: &mut Fonts,
    ) -> &[Sprite] {
        // In a few steps, so that a line made ready is usually still right.
        let energy = (input.audio.energy * 4.0).round() / 4.0;
        let style = input.style;
        let wanted = input
            .line
            .filter(|cue| !input.lyrics_hidden && input.position < leaves(cue, energy));
        for line in &mut self.lines {
            let same = wanted.is_some_and(|cue| Arc::ptr_eq(cue, &line.cue));
            if line.left.is_none() && !(same && line.style == style) {
                line.left = Some(input.time);
            }
        }
        self.lines.retain(|line| leaving(line, input.time) < 1.0);

        match self.lines.iter_mut().find(|line| line.left.is_none()) {
            Some(line) if line.size != size => {
                line.layout = Layout::new(&line.cue, line.style, line.energy, size, fonts);
                line.size = size;
            }
            Some(_) => {}
            None => self.lines.extend(wanted.map(|cue| Performance {
                cue: cue.clone(),
                style,
                layout: Layout::new(cue, style, energy, size, fonts),
                size,
                energy,
                came: input.time,
                left: None,
            })),
        }

        self.sprites.clear();
        for line in &self.lines {
            let moment = Moment {
                cue: &line.cue,
                look,
                size,
                position: input.position,
                energy: line.energy,
                beat: input.audio.beat,
                age: input.time - line.came,
                leaving: leaving(line, input.time),
            };
            match &line.layout {
                Layout::Glow(layout) => glow::draw(layout, &moment, &mut self.sprites),
                Layout::Kinetic(layout) => kinetic::draw(layout, &moment, &mut self.sprites),
            }
            translation(&moment, &mut self.sprites);
        }
        if let Some(cue) = input.next.filter(|_| !input.lyrics_hidden) {
            self.get_ready(cue, style, energy, size, fonts);
        }
        &self.sprites
    }

    /// How energetic the next line will be is only a guess until it comes.
    fn get_ready(
        &mut self,
        cue: &Arc<Cue>,
        style: Style,
        energy: f32,
        size: [f32; 2],
        fonts: &mut Fonts,
    ) {
        let still_right = |ready: &&Ready| {
            Arc::ptr_eq(&ready.cue, cue)
                && (ready.style, ready.energy, ready.size) == (style, energy, size)
        };
        if self.ready.as_ref().filter(still_right).is_none() {
            let mut sprites = Vec::new();
            match Layout::new(cue, style, energy, size, fonts) {
                Layout::Glow(layout) => glow::prepare(&layout, cue, &mut sprites),
                Layout::Kinetic(layout) => kinetic::prepare(&layout, &mut sprites),
            }
            for sprite in &mut sprites {
                sprite.dissolve = 1.0;
            }
            self.ready = Some(Ready {
                cue: cue.clone(),
                style,
                energy,
                size,
                sprites,
            });
        }
        if let Some(ready) = &self.ready {
            self.sprites.extend_from_slice(&ready.sprites);
        }
    }
}

fn leave_seconds(energy: f32) -> f32 {
    mix(LEAVE_SECONDS.0, LEAVE_SECONDS.1, energy)
}

/// The song position where a line starts to leave. It makes room for the next
/// one, but never before it has been sung.
fn leaves(cue: &Cue, energy: f32) -> f64 {
    let sung = cue.words.last().map_or(cue.start, |word| word.end);
    let early = cue.leaves() - 0.6 * leave_seconds(energy) as f64;
    // A guess isn't worth crowding the next line for.
    let sung = if cue.exact { sung - 0.1 } else { sung - 0.4 };
    early.max(sung).min(cue.leaves())
}

fn leaving(line: &Performance, time: f32) -> f32 {
    let seconds = leave_seconds(line.energy);
    line.left
        .map_or(0.0, |left| ((time - left) / seconds).min(1.0))
}

/// A translation is small and still, and never competes with the words.
fn translation(moment: &Moment, sprites: &mut Vec<Sprite>) {
    let Some(under) = &moment.cue.under else {
        return;
    };
    let [width, height] = moment.size;
    let shown = ease_out(moment.age / 0.6) * (1.0 - moment.leaving);
    let size = (height * 0.034).max(14.0);
    let colour = with(moment.look.ink, 0.8 * shown);
    let mut sprite = Sprite::new(under, Face::Book, size, colour);
    sprite.anchor = Anchor::Centre;
    sprite.wrap = Some(width * 0.7);
    sprite.at = [width / 2.0, height * 0.885];
    sprites.push(sprite);
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

pub fn blend(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}

pub fn with([r, g, b]: [f32; 3], alpha: f32) -> [f32; 4] {
    [r, g, b, alpha.clamp(0.0, 1.0)]
}

/// Fast, then gently to a stop.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AudioFrame;
    use crate::lyrics::{lrc, timing};

    const LYRICS: &str = include_str!("../../tests/demo.lrc");
    const LOOK: Look = Look {
        paper: [1.0; 3],
        ink: [0.0; 3],
        accent: [0.5; 3],
        hot: [1.0, 0.5, 0.0],
        halo: [1.0, 0.7, 0.3],
    };

    /// Plays the demo lyrics and calls `check` with every frame.
    fn play(style: Style, size: [f32; 2], energy: f32, mut check: impl FnMut(f64, &[Sprite])) {
        let script = timing::script(&lrc::parse(LYRICS).unwrap());
        let mut fonts = Fonts::default();
        let mut performer = Performer::default();
        for frame in 0..60 * 15 {
            let position = frame as f64 / 15.0;
            let (line, next) = timing::at(&script, position);
            let input = SceneInput {
                time: position as f32,
                audio: AudioFrame {
                    energy,
                    beat: 1.0,
                    ..AudioFrame::default()
                },
                style,
                position,
                line,
                next,
                ..SceneInput::default()
            };
            let sprites = performer.perform(&input, &LOOK, size, &mut fonts);
            check(position, sprites);
        }
    }

    #[test]
    fn words_never_run_off_the_screen() {
        for style in [Style::Glow, Style::Kinetic] {
            for size in [[1920.0, 1080.0], [1000.0, 1400.0], [640.0, 200.0]] {
                for energy in [0.0, 1.0] {
                    let mut fonts = Fonts::default();
                    play(style, size, energy, |position, sprites| {
                        for sprite in sprites.iter().filter(|sprite| {
                            // Words that are arriving or leaving may overlap the edge.
                            sprite.dissolve == 0.0
                                && sprite.ink[3] >= 1.0
                                && sprite.anchor == Anchor::Baseline
                        }) {
                            let shape = fonts.measure(&sprite.text, sprite.face);
                            let half = shape.advance * sprite.size / 2.0;
                            let centre = sprite.at[0] + half;
                            let far = (centre - size[0] / 2.0).abs() + half * sprite.scale;
                            let name =
                                format!("{} at {position:.2} {style:?} {size:?}", sprite.text);
                            assert!(far <= size[0] / 2.0, "{name}: {far}");
                            assert!(sprite.at[1] + shape.top * sprite.size >= 0.0, "{name}");
                            assert!(
                                sprite.at[1] + shape.bottom * sprite.size <= size[1],
                                "{name}"
                            );
                        }
                    });
                }
            }
        }
    }

    #[test]
    fn words_leave_completely_in_a_gap() {
        for style in [Style::Glow, Style::Kinetic] {
            let mut seen = 0;
            play(style, [1920.0, 1080.0], 0.5, |position, sprites| {
                let showing = sprites
                    .iter()
                    .filter(|sprite| sprite.dissolve < 1.0)
                    .count();
                if (23.0..24.8).contains(&position) || position > 55.0 {
                    assert_eq!(showing, 0, "{style:?} at {position:.2}");
                }
                seen = seen.max(showing);
            });
            assert!(seen > 1);
        }
    }

    #[test]
    fn a_whole_line_can_be_read_before_it_leaves() {
        // Glow keeps every word of the line up from its start to its end.
        let script = timing::script(&lrc::parse(LYRICS).unwrap());
        play(Style::Glow, [1920.0, 1080.0], 0.5, |position, sprites| {
            let Some(cue) = timing::at(&script, position).0 else {
                return;
            };
            if position < cue.enters() + 1.0 || position >= leaves(cue, 0.5) {
                return;
            }
            for word in &cue.words {
                let word = cue.word(word);
                let whole = |sprite: &&Sprite| sprite.text == word && sprite.dissolve == 0.0;
                assert!(sprites.iter().any(|s| whole(&s)), "{word} at {position:.2}");
            }
        });
    }
}
