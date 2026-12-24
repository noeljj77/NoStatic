//! Ways for words to appear, live and leave. Any scene can use any of them.

pub mod angles;
pub mod block;
pub mod drift;
pub mod glow;
pub mod ink;
pub mod keyword;
pub mod kinetic;
pub mod layout;
pub mod shatter;
pub mod trace;

use std::sync::Arc;

use self::block::Block;
use crate::lyrics::timing::{Cue, TimedWord};
use crate::render::fonts::{Face, Fonts};
use crate::render::text::{Anchor, Sprite};
use crate::scenes::SceneInput;

/// How visible words are before they are sung.
const UNSUNG: f32 = 0.5;
/// The shortest time to light a word, so a quick one doesn't blink.
const QUICKEST: f64 = 0.18;
/// Lines that keep coming back stop getting stronger after this many times.
const MOST_RETURNS: u32 = 4;
/// A scene that wasn't drawn for this many seconds has been away, and its old
/// lines with it.
const AWAY: f32 = 0.5;
/// Going back less than this many seconds isn't going back to hear a line
/// again. Players often correct themselves by this much, mostly when paused.
const NUDGE: f64 = 0.5;
/// How strong a beat must be to break letters that have just been sung, and how
/// many seconds they wait before any beat will do.
const STRONG_BEAT: f32 = 0.7;
const PATIENCE: f64 = 0.6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Angles,
    Glow,
    Kinetic,
    Drift,
    Ink,
    Shatter,
    Trace,
}

impl Style {
    pub const ALL: [Self; 7] = [
        Self::Angles,
        Self::Glow,
        Self::Kinetic,
        Self::Drift,
        Self::Ink,
        Self::Shatter,
        Self::Trace,
    ];

    pub fn next(self) -> Self {
        let place = Self::ALL.iter().position(|style| *style == self);
        Self::ALL[(place.unwrap_or(0) + 1) % Self::ALL.len()]
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }

    pub fn previous(self) -> Self {
        let place = Self::ALL.iter().position(|style| *style == self);
        Self::ALL[(place.unwrap_or(0) + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Angles => "Angles",
            Self::Glow => "Glow",
            Self::Kinetic => "Kinetic",
            Self::Drift => "Drift",
            Self::Ink => "Ink",
            Self::Shatter => "Shatter",
            Self::Trace => "Trace",
        }
    }

    /// How long a line takes to leave, in seconds. A quiet one takes longer.
    fn leave_seconds(self, energy: f32) -> f32 {
        let (quiet, loud) = match self {
            // The next words often go in the same place, so make room quickly.
            Self::Angles => (0.28, 0.16),
            Self::Glow | Self::Kinetic => (0.45, 0.26),
            Self::Drift => (0.75, 0.45),
            Self::Ink => (0.8, 0.45),
            Self::Shatter => (0.65, 0.52),
            Self::Trace => (0.7, 0.45),
        };
        mix(quiet, loud, energy)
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
    /// The lettering for calm styles.
    pub face: Face,
    /// How hard pieces of broken letters fall. 0 is floating.
    pub gravity: f32,
}

/// The room words have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// The screen, in pixels.
    pub size: [f32; 2],
    /// How big words are, compared with normal.
    pub text: f32,
}

impl Room {
    /// How much more of the screen a block that fills it can have. There isn't
    /// much left to give.
    fn fill(&self) -> f32 {
        self.text.min(1.06)
    }
}

/// A line on its way through the scene.
struct Performance {
    cue: Arc<Cue>,
    style: Style,
    layout: Layout,
    /// What it was laid out for.
    room: Room,
    /// How energetic the song was when it came in, from 0 to 1.
    energy: f32,
    came: f32,
    left: Option<f32>,
    /// Seconds into the song. Once the line is leaving it carries on from where
    /// it was, even if the song has jumped somewhere else.
    position: f64,
}

impl Performance {
    fn is_here(&self, cue: &Arc<Cue>) -> bool {
        self.left.is_none() && Arc::ptr_eq(&self.cue, cue)
    }
}

enum Layout {
    Block(Block),
    Kinetic(kinetic::Layout),
    Angles(angles::Layout),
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
    /// Words only fade, without growing or turning.
    pub calm: bool,
}

impl Moment<'_> {
    /// 0 the first time a line is sung, rising to 1 as it keeps coming back.
    pub fn strength(&self) -> f32 {
        strength(self.cue)
    }

    /// Lights up as much of a word as has been sung.
    fn sing(&self, word: &TimedWord, sprite: &mut Sprite) {
        let sung = (self.position - word.start) / (word.end - word.start).max(QUICKEST);
        sprite.lit = sung.clamp(0.0, 1.0) as f32;
        // A guess gets a wide, soft edge, so being a little off doesn't show.
        sprite.soft = if self.cue.exact { 0.2 } else { 0.7 };
    }

    /// 1 while a word is sung. After `seconds` it has cooled to a third.
    fn heat(&self, word: &TimedWord, seconds: f64) -> f32 {
        let since = self.position - word.start - (word.end - word.start).max(QUICKEST);
        (-since.max(0.0) / seconds).exp() as f32
    }
}

fn strength(cue: &Cue) -> f32 {
    cue.returns.min(MOST_RETURNS) as f32 / MOST_RETURNS as f32
}

impl Layout {
    fn new(
        cue: &Cue,
        style: Style,
        look: &Look,
        energy: f32,
        room: Room,
        fonts: &mut Fonts,
    ) -> Self {
        let plan = match style {
            Style::Kinetic => return Self::Kinetic(kinetic::lay_out(cue, energy, room, fonts)),
            Style::Angles => return Self::Angles(angles::lay_out(cue, energy, room, fonts)),
            Style::Glow => glow::plan(look),
            Style::Drift => drift::plan(look),
            Style::Ink => ink::plan(look),
            Style::Shatter => shatter::plan(look),
            Style::Trace => trace::plan(look),
        };
        let mut block = Block::new(&plan, cue, energy, room, fonts);
        block.traced = style == Style::Trace;
        Self::Block(block)
    }

    fn prepare(&self, sprites: &mut Vec<Sprite>) {
        match self {
            Self::Block(block) => block.prepare(sprites),
            Self::Kinetic(layout) => kinetic::prepare(layout, sprites),
            Self::Angles(layout) => angles::prepare(layout, sprites),
        }
    }

    fn draw(&self, style: Style, moment: &Moment, sprites: &mut Vec<Sprite>) {
        match self {
            Self::Kinetic(layout) => kinetic::draw(layout, moment, sprites),
            Self::Angles(layout) => angles::draw(layout, moment, sprites),
            Self::Block(block) => match style {
                Style::Drift => drift::draw(block, moment, sprites),
                Style::Ink => ink::draw(block, moment, sprites),
                Style::Shatter => shatter::draw(block, moment, sprites),
                Style::Trace => trace::draw(block, moment, sprites),
                Style::Glow | Style::Kinetic | Style::Angles => glow::draw(block, moment, sprites),
            },
        }
    }
}

/// The next line's words, so their pictures can be made before they are needed.
struct Ready {
    cue: Arc<Cue>,
    style: Style,
    energy: f32,
    room: Room,
    sprites: Vec<Sprite>,
}

/// Puts the right lines on screen in the chosen style.
#[derive(Default)]
pub struct Performer {
    lines: Vec<Performance>,
    /// The last line that had its turn, and the song position where it left.
    done: Option<(Arc<Cue>, f64)>,
    /// When this was last asked for words, in seconds.
    last: f32,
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
        // Calm mode keeps to the slow entrances of quiet songs.
        let energy = if input.calm { energy.min(0.25) } else { energy };
        let room = Room {
            size,
            text: 1.0 + input.bigger,
        };
        let style = input.style;
        let step = input.time - self.last;
        self.last = input.time;
        if step > AWAY {
            self.lines.clear();
        }
        let wanted = self.wanted(input, energy);
        for line in &mut self.lines {
            let same = wanted.as_ref().is_some_and(|cue| line.is_here(cue));
            if line.left.is_none() && !(same && line.style == style) {
                line.left = Some(input.time);
            }
            line.position = match line.left {
                Some(_) => line.position + step as f64,
                None => input.position,
            };
        }
        self.lines.retain(|line| leaving(line, input.time) < 1.0);

        match self.lines.iter_mut().find(|line| line.left.is_none()) {
            Some(line) if line.room != room => {
                line.layout = Layout::new(&line.cue, line.style, look, line.energy, room, fonts);
                line.room = room;
            }
            Some(_) => {}
            None => self.lines.extend(wanted.map(|cue| Performance {
                layout: Layout::new(&cue, style, look, energy, room, fonts),
                cue,
                style,
                room,
                energy,
                came: input.time,
                left: None,
                position: input.position,
            })),
        }

        self.sprites.clear();
        for line in &self.lines {
            let moment = Moment {
                cue: &line.cue,
                look,
                size,
                position: line.position,
                energy: line.energy,
                beat: input.audio.beat,
                age: input.time - line.came,
                leaving: leaving(line, input.time),
                calm: input.calm,
            };
            line.layout.draw(line.style, &moment, &mut self.sprites);
            translation(&moment, &mut self.sprites);
        }
        if let Some(cue) = input.next.filter(|_| !input.lyrics_hidden) {
            self.get_ready(cue, style, look, energy, room, fonts);
        }
        &self.sprites
    }

    /// The line that should be here, if it hasn't had its turn already.
    fn wanted(&mut self, input: &SceneInput, energy: f32) -> Option<Arc<Cue>> {
        let SceneInput {
            position, style, ..
        } = *input;
        if matches!(self.done, Some((_, at)) if position < at - NUDGE) {
            self.done = None;
        }
        let here = self.lines.iter().find(|line| line.left.is_none());
        // Every line leaves when it was going to when it came in, however the
        // song changes.
        let leaves = |cue: &Arc<Cue>| {
            let here = here.filter(|line| line.is_here(cue));
            leaves(cue, style, here.map_or(energy, |line| line.energy))
        };
        // Letters may still have to be sung to the end before they can break,
        // although the next line would like to come in.
        let here = here.map(|line| &line.cue);
        let held = here.filter(|cue| (cue.leaves()..leaves(cue)).contains(&position));
        let line = held.or(input.line);

        // Letters that are ready to break wait for a beat to do it.
        let breaks = |cue: &Cue| {
            let waited = position - sung(cue);
            let enough = STRONG_BEAT * (1.0 - waited / PATIENCE) as f32;
            style == Style::Shatter
                && waited > 0.0
                && input.audio.onset
                && input.audio.beat >= enough
        };
        let over = |cue: &&Arc<Cue>| position >= leaves(cue) || breaks(cue);
        let done = |cue: &Arc<Cue>| matches!(&self.done, Some((done, _)) if Arc::ptr_eq(done, cue));
        let over = line.filter(over).or(here.filter(over)).cloned();
        if let Some(cue) = over.filter(|cue| !done(cue)) {
            self.done = Some((cue, position));
        }
        let done =
            |cue: &&Arc<Cue>| matches!(&self.done, Some((done, _)) if Arc::ptr_eq(done, cue));
        line.filter(|cue| !input.lyrics_hidden && !done(cue))
            .cloned()
    }

    /// How energetic the next line will be is only a guess until it comes.
    fn get_ready(
        &mut self,
        cue: &Arc<Cue>,
        style: Style,
        look: &Look,
        energy: f32,
        room: Room,
        fonts: &mut Fonts,
    ) {
        let still_right = |ready: &&Ready| {
            Arc::ptr_eq(&ready.cue, cue)
                && (ready.style, ready.energy, ready.room) == (style, energy, room)
        };
        if self.ready.as_ref().filter(still_right).is_none() {
            let mut sprites = Vec::new();
            Layout::new(cue, style, look, energy, room, fonts).prepare(&mut sprites);
            for sprite in &mut sprites {
                sprite.dissolve = 1.0;
            }
            self.ready = Some(Ready {
                cue: cue.clone(),
                style,
                energy,
                room,
                sprites,
            });
        }
        if let Some(ready) = &self.ready {
            self.sprites.extend_from_slice(&ready.sprites);
        }
    }
}

/// The song position where a line has been sung.
fn sung(cue: &Cue) -> f64 {
    cue.words.last().map_or(cue.start, |word| word.end)
}

/// The song position where a line starts to leave. It makes room for the next
/// one, but never before it has been sung.
fn leaves(cue: &Cue, style: Style, energy: f32) -> f64 {
    if style == Style::Shatter {
        // Letters wait as long as they can for a beat to break them. A last word
        // that runs into the next line is still sung to its end.
        return sung(cue).min(cue.end).max(cue.leaves());
    }
    // Big blocks would cover each other. Smaller words can cross over a little.
    let share = if style == Style::Angles { 1.0 } else { 0.6 };
    let early = cue.leaves() - share * style.leave_seconds(energy) as f64;
    // A guess isn't worth crowding the next line for.
    let sung = sung(cue) - if cue.exact { 0.1 } else { 0.4 };
    early.max(sung).min(cue.leaves())
}

fn leaving(line: &Performance, time: f32) -> f32 {
    let seconds = line.style.leave_seconds(line.energy);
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
    use crate::lyrics::timing::Script;
    use crate::lyrics::{lrc, timing};

    const LYRICS: &str = include_str!("../../tests/demo.lrc");
    const SCREEN: [f32; 2] = [1920.0, 1080.0];
    const STEP: f64 = 1.0 / 30.0;
    const LOOK: Look = Look {
        paper: [1.0; 3],
        ink: [0.0; 3],
        accent: [0.5; 3],
        hot: [1.0, 0.5, 0.0],
        halo: [1.0, 0.7, 0.3],
        face: Face::Book,
        gravity: 1.0,
    };

    /// A performer with a song to perform. Finding the fonts takes longer than
    /// everything else, so make one and use it for a whole test.
    struct Show {
        script: Script,
        performer: Performer,
        fonts: Fonts,
        style: Style,
        size: [f32; 2],
        audio: AudioFrame,
        time: f32,
        bigger: f32,
    }

    impl Show {
        fn new(style: Style, lyrics: &str) -> Self {
            Self {
                script: timing::script(&lrc::parse(lyrics).unwrap()),
                bigger: 0.0,
                performer: Performer::default(),
                fonts: Fonts::default(),
                style,
                size: SCREEN,
                audio: AudioFrame {
                    energy: 0.5,
                    beat: 1.0,
                    ..AudioFrame::default()
                },
                time: 0.0,
            }
        }

        /// The next frame, wherever the song is by then.
        fn show(&mut self, position: f64) {
            self.time += STEP as f32;
            let (line, next) = timing::at(&self.script, position);
            let input = SceneInput {
                time: self.time,
                audio: self.audio,
                style: self.style,
                bigger: self.bigger,
                position,
                line,
                next,
                ..SceneInput::default()
            };
            let Self {
                performer, fonts, ..
            } = self;
            performer.perform(&input, &LOOK, self.size, fonts);
        }

        /// Plays part of the song, and calls `check` after every frame.
        fn play(&mut self, from: f64, to: f64, mut check: impl FnMut(&mut Self, f64)) {
            for frame in 0..((to - from) / STEP) as usize {
                let position = from + frame as f64 * STEP;
                self.show(position);
                check(self, position);
            }
        }

        /// The number of the line that is here, if there is one.
        fn here(&self) -> Option<usize> {
            let here = self.performer.lines.iter().find(|line| line.left.is_none());
            here.map(|line| line.cue.number)
        }

        fn leaving(&self) -> impl Iterator<Item = &Performance> {
            self.performer.lines.iter().filter(|l| l.left.is_some())
        }

        fn beat(&mut self, strength: f32) {
            (self.audio.onset, self.audio.beat) = (strength > 0.0, strength);
        }
    }

    fn stays_on_screen(style: Style) {
        let mut show = Show::new(style, LYRICS);
        // Words that were sung a moment ago are a little fainter in Angles.
        let shown = if style == Style::Angles { 0.7 } else { 1.0 };
        for size in [SCREEN, [1000.0, 1400.0], [640.0, 200.0]] {
            for (energy, bigger) in [(0.0, 0.25), (1.0, 0.0), (1.0, 0.25)] {
                show.performer = Performer::default();
                show.bigger = bigger;
                (show.size, show.audio.energy) = (size, energy);
                let mut seen = 0;
                show.play(0.0, 45.0, |show, position| {
                    let sprites = &show.performer.sprites;
                    for sprite in sprites.iter().filter(|sprite| {
                        // Words that are arriving or leaving may overlap the edge.
                        sprite.dissolve == 0.0
                            && sprite.ink[3] >= shown
                            && sprite.broken.is_none()
                            && sprite.anchor == Anchor::Baseline
                    }) {
                        seen += 1;
                        let shape = show.fonts.measure(&sprite.text, sprite.face);
                        let half = shape.advance * sprite.size / 2.0;
                        // A word on its side is as tall as it was long.
                        if sprite.angle.abs() > 1.0 {
                            let middle = [sprite.at[0] + half, sprite.at[1] - 0.3 * sprite.size];
                            let long = half * sprite.scale;
                            let thick = (-shape.top - 0.3).max(shape.bottom + 0.3) * sprite.size;
                            let inside = |middle: f32, half: f32, side: f32| {
                                middle - half >= 0.0 && middle + half <= side
                            };
                            assert!(
                                inside(middle[1], long, size[1])
                                    && inside(middle[0], thick, size[0]),
                                "{} at {position:.2} {size:?}",
                                sprite.text
                            );
                            continue;
                        }
                        let centre = sprite.at[0] + half;
                        let far = (centre - size[0] / 2.0).abs() + half * sprite.scale;
                        let top = sprite.at[1] + shape.top * sprite.size;
                        let bottom = sprite.at[1] + shape.bottom * sprite.size;
                        assert!(
                            far <= size[0] / 2.0 && top >= 0.0 && bottom <= size[1],
                            "{} at {position:.2} {style:?} {size:?}: {far} {top} {bottom}",
                            sprite.text
                        );
                    }
                });
                assert!(seen > 1_000);
            }
        }
    }

    // One test for each style, so they can run at the same time.
    #[test]
    fn angles_never_runs_off_the_screen() {
        stays_on_screen(Style::Angles);
    }

    #[test]
    fn glow_never_runs_off_the_screen() {
        stays_on_screen(Style::Glow);
    }

    #[test]
    fn kinetic_never_runs_off_the_screen() {
        stays_on_screen(Style::Kinetic);
    }

    #[test]
    fn drift_never_runs_off_the_screen() {
        stays_on_screen(Style::Drift);
    }

    #[test]
    fn ink_never_runs_off_the_screen() {
        stays_on_screen(Style::Ink);
    }

    #[test]
    fn shatter_never_runs_off_the_screen() {
        stays_on_screen(Style::Shatter);
    }

    #[test]
    fn trace_never_runs_off_the_screen() {
        stays_on_screen(Style::Trace);
    }

    #[test]
    fn words_leave_completely_in_a_gap() {
        let mut show = Show::new(Style::Glow, LYRICS);
        for style in Style::ALL {
            show.performer = Performer::default();
            show.style = style;
            let mut seen = 0;
            show.play(0.0, 60.0, |show, position| {
                let visible = |sprite: &&Sprite| sprite.dissolve < 1.0 && sprite.ink[3] > 0.0;
                let showing = show.performer.sprites.iter().filter(visible).count();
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
        let mut show = Show::new(Style::Glow, LYRICS);
        // Kinetic shows a phrase at a time. The others keep every word of the
        // line up from its start to its end.
        let whole_lines = [
            Style::Glow,
            Style::Drift,
            Style::Ink,
            Style::Shatter,
            Style::Trace,
        ];
        for style in whole_lines {
            show.performer = Performer::default();
            show.style = style;
            show.play(0.0, 45.0, |show, position| {
                let Some(cue) = timing::at(&show.script, position).0 else {
                    return;
                };
                if position < cue.enters() + 1.4 || position >= leaves(cue, style, 0.5) {
                    return;
                }
                for word in &cue.words {
                    let word = match style {
                        Style::Shatter => cue.word(word).to_uppercase(),
                        _ => cue.word(word).to_string(),
                    };
                    let whole = |sprite: &Sprite| {
                        sprite.text == word
                            && (sprite.dissolve, sprite.bleed) == (0.0, 0.0)
                            && sprite.blur < 0.01
                            && sprite.ink[3] > 0.99
                            && sprite.broken.is_none()
                            && sprite.trace.is_none_or(|trace| trace >= 1.0)
                    };
                    let found = show.performer.sprites.iter().any(whole);
                    assert!(found, "{word} at {position:.2} {style:?}");
                }
            });
        }
    }

    /// The last word of the first line is sung until the second one starts.
    const CROWDED: &str = "[00:01.00]<00:01.00>slow <00:01.50>river <00:03.00>\n\
                           [00:03.00]we wait\n[00:09.00]";

    #[test]
    fn letters_break_on_a_beat_but_never_before_they_are_sung() {
        let mut show = Show::new(Style::Shatter, LYRICS);
        for lyrics in [LYRICS, CROWDED] {
            show.script = timing::script(&lrc::parse(lyrics).unwrap());
            for beats in [false, true] {
                show.performer = Performer::default();
                show.beat(if beats { 1.0 } else { 0.0 });
                let mut broken = 0;
                show.play(0.0, 45.0, |show, position| {
                    let step = show.time;
                    for line in show.leaving().filter(|line| line.left == Some(step)) {
                        let cue = &line.cue;
                        broken += 1;
                        // With a beat all the time it is right after the last
                        // word. Without any, when the line has to go.
                        let goes = if beats { sung(cue) } else { cue.leaves() };
                        let goes = goes.max(sung(cue));
                        assert!(position >= goes, "{} {position}", cue.text);
                        assert!(position < goes + 2.1 * STEP, "{} {position}", cue.text);
                    }
                });
                assert_eq!(broken, show.script.len());
            }
        }
    }

    #[test]
    fn letters_wait_longer_for_a_weak_beat() {
        // Sung by 4.0, and stays until 6.85.
        let lyrics = "[00:01.00]<00:01.00>slow <00:02.00>river <00:04.00>\n[00:09.00]";
        let mut show = Show::new(Style::Shatter, lyrics);
        for (strength, breaks) in [(1.0, 4.1), (0.4, 4.3)] {
            show.performer = Performer::default();
            show.beat(0.0);
            show.play(0.0, 4.05, |_, _| ());
            show.beat(strength);
            show.play(4.05, breaks - 0.08, |show, position| {
                assert!(strength > 0.5 || show.here() == Some(0), "{position}");
            });
            show.play(breaks - 0.08, 5.0, |show, position| {
                assert!(position < breaks || show.here().is_none(), "{position}");
            });
        }
    }

    #[test]
    fn a_line_that_had_its_turn_only_returns_for_a_real_step_back() {
        for beats in [0.0, 1.0] {
            let mut show = Show::new(Style::Glow, LYRICS);
            for style in Style::ALL {
                show.performer = Performer::default();
                (show.style, show.audio.energy) = (style, 0.5);
                show.beat(beats);
                let mut position = 25.0;
                while position < 26.0 || show.here().is_some() {
                    show.show(position);
                    position += STEP;
                }
                // The player corrects itself, stays there, and gets louder.
                show.beat(0.0);
                for energy in [0.0, 0.5, 1.0] {
                    show.audio.energy = energy;
                    for back in [0.05, 0.2, 0.4] {
                        show.show(position - back);
                        assert_eq!(show.here(), None, "{style:?} {back}");
                    }
                }
                show.show(25.2);
                assert_eq!(show.here(), Some(7), "{style:?}");
                // And it isn't cut short the second time.
                show.play(25.2, 27.4, |show, position| {
                    assert_eq!(show.here(), Some(7), "{style:?} {position}");
                });
            }
        }
    }

    #[test]
    fn a_line_leaves_once_however_the_energy_changes() {
        let mut show = Show::new(Style::Glow, LYRICS);
        for style in Style::ALL {
            show.performer = Performer::default();
            show.style = style;
            let mut came = Vec::new();
            show.play(0.0, 45.0, |show, position| {
                show.audio.energy = (position * 7.0).sin().abs() as f32;
                for line in &show.performer.lines {
                    let this = (line.cue.number, line.came.to_bits());
                    if !came.contains(&this) {
                        came.push(this);
                    }
                }
            });
            assert_eq!(came.len(), show.script.len(), "{style:?}");
        }
    }

    #[test]
    fn old_lines_are_gone_when_a_scene_comes_back() {
        let mut show = Show::new(Style::Drift, LYRICS);
        show.play(4.0, 5.0, |_, _| ());
        show.time += 5.0;
        show.show(10.5);
        assert_eq!(show.here(), Some(3));
        assert_eq!(show.leaving().count(), 0);
    }

    #[test]
    fn a_leaving_line_stays_sung_when_the_song_jumps() {
        let mut show = Show::new(Style::Glow, LYRICS);
        for style in Style::ALL {
            show.performer = Performer::default();
            show.style = style;
            show.play(26.0, 27.4, |_, _| ());
            // A long way back, to another line.
            show.show(4.5);
            assert_eq!(show.here(), Some(1));
            let left = show.leaving().next().expect("it should still be leaving");
            assert!((27.3..27.5).contains(&left.position), "{style:?}");
            let sprites = show.performer.sprites.iter();
            let mut first = sprites.filter(|sprite| sprite.text.eq_ignore_ascii_case("river,"));
            assert!(
                first.next().is_some_and(|word| word.lit == 1.0),
                "{style:?}"
            );
        }
    }

    #[test]
    fn a_chorus_comes_back_the_same_and_a_little_stronger() {
        let script = timing::script(&lrc::parse(LYRICS).unwrap());
        let chorus: Vec<_> = script
            .iter()
            .filter(|cue| cue.look == script[7].look)
            .collect();
        assert_eq!(chorus.len(), 3);
        let mut fonts = Fonts::default();
        for style in [Style::Glow, Style::Drift, Style::Ink, Style::Shatter] {
            let mut last: Option<Block> = None;
            for cue in &chorus {
                let layout = Layout::new(
                    cue,
                    style,
                    &LOOK,
                    0.0,
                    Room {
                        size: SCREEN,
                        text: 1.0,
                    },
                    &mut fonts,
                );
                let Layout::Block(block) = layout else {
                    panic!("{style:?} has blocks");
                };
                if let Some(last) = last {
                    assert!(block.size > last.size, "{style:?}");
                    for (word, before) in block.words.iter().zip(&last.words) {
                        for axis in [0, 1] {
                            let now = (word.at[axis] - block.middle[axis]) / block.size;
                            let then = (before.at[axis] - last.middle[axis]) / last.size;
                            assert!((now - then).abs() < 0.01, "{style:?} {}", word.text);
                        }
                    }
                }
                last = Some(block);
            }
        }
    }

    #[test]
    fn every_style_gets_its_turn() {
        let mut style = Style::default();
        for expected in Style::ALL {
            assert_eq!(style, expected);
            style = style.next();
        }
        assert_eq!(style, Style::default());
    }
}
