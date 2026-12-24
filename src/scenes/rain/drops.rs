//! Water on the window. Pure arithmetic, so it can be tested.
//!
//! Everything is measured in screen heights, from the top left. All movement
//! is worked out from seconds, so it looks the same at any frame rate.

/// Seconds for fog to come back over a track.
pub const FOG_RETURNS: f32 = 7.0;
/// No more drops than this, however hard it rains.
pub const MOST_DROPS: usize = 400;
/// No more pieces of track than this.
pub const MOST_TRACKS: usize = 4096;
/// A drop this big can't hold on any longer.
const HEAVY: f32 = 0.0165;
/// A running drop this small gets stuck.
const LIGHT: f32 = 0.0052;
/// The same for one that runs from a letter.
const LIGHT_LETTER: f32 = 0.0024;
const BIGGEST: f32 = 0.0195;
/// How far a drop runs between two points of its track.
const POINT_EVERY: f32 = 0.011;
/// The longest step worked out in one go, in seconds.
const STEP: f32 = 1.0 / 50.0;

/// Repeatable random numbers.
pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn whole(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// From 0 up to 1.
    pub fn part(&mut self) -> f32 {
        (self.whole() >> 40) as f32 / (1u32 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.part()
    }
}

/// What the music asks of the rain.
#[derive(Clone, Copy, Debug, Default)]
pub struct Weather {
    pub loudness: f32,
    pub bass: f32,
    pub beat: bool,
    /// 1 when the glass has the screen to itself, 0 when there are words.
    pub presence: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Holding on to the glass.
    Still,
    /// Shrinking away.
    Drying,
    Running(Run),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    track: usize,
    /// Seconds until it lets go.
    waits: f32,
    /// Seconds since then.
    age: f32,
    /// Speed compared with other drops of its size.
    pace: f32,
    /// How far it has gone since its last point, and until it leaves a bead.
    since_point: f32,
    until_bead: f32,
    /// How fast it gets smaller, for each height it falls.
    loses: f32,
    /// It gets stuck when it is this small.
    least: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Drop {
    pub at: [f32; 2],
    /// How big it wants to be.
    size: f32,
    /// How big it is now.
    pub radius: f32,
    /// From 0 to 1. Decides its shape and habits.
    pub seed: f32,
    /// How stretched it is by running.
    pub stretch: f32,
    /// Water from a letter shines like the letter. From 0 to 1.
    pub lit: f32,
    state: State,
}

impl Drop {
    fn still(at: [f32; 2], size: f32, seed: f32) -> Self {
        Self {
            at,
            size,
            radius: 0.0,
            seed,
            stretch: 0.0,
            lit: 0.0,
            state: State::Still,
        }
    }

    pub fn running(&self) -> bool {
        matches!(self.state, State::Running(_))
    }
}

#[derive(Clone, Copy, Debug)]
struct Point {
    at: [f32; 2],
    width: f32,
    age: f32,
}

/// Where a drop has wiped the fog away.
#[derive(Default)]
struct Track {
    points: Vec<Point>,
    lit: f32,
    /// How many times faster than usual the fog comes back over it.
    hurry: f32,
    /// A drop is still at the end of it.
    growing: bool,
}

/// A straight piece of a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub widths: [f32; 2],
    /// How clear the glass is at each end, from 0 to 1.
    pub clear: [f32; 2],
    pub lit: f32,
}

pub struct Glass {
    drops: Vec<Drop>,
    tracks: Vec<Track>,
    chance: Chance,
    wide: f32,
    /// Parts of drops that are still to land.
    landing: f32,
    /// Loudness, followed slowly. Rain doesn't start and stop with each note.
    rain: f32,
}

impl Glass {
    /// A window that it has been raining on for a while.
    pub fn new(seed: u64, wide: f32) -> Self {
        let mut glass = Self {
            drops: Vec::new(),
            tracks: Vec::new(),
            chance: Chance::new(seed),
            wide,
            landing: 0.0,
            rain: 0.3,
        };
        for _ in 0..120 {
            glass.land();
        }
        let weather = Weather {
            loudness: 0.35,
            presence: 1.0,
            ..Weather::default()
        };
        for tick in 0..240 {
            let beat = tick % 40 == 0;
            glass.pass(1.0 / 30.0, &Weather { beat, ..weather });
        }
        glass
    }

    pub fn resize(&mut self, wide: f32) {
        // Stretch what is there over the new width.
        let by = wide / self.wide;
        self.wide = wide;
        for drop in &mut self.drops {
            drop.at[0] *= by;
        }
        for point in self.tracks.iter_mut().flat_map(|track| &mut track.points) {
            point.at[0] *= by;
        }
    }

    pub fn drops(&self) -> &[Drop] {
        &self.drops
    }

    /// Lets time go by.
    pub fn pass(&mut self, seconds: f32, weather: &Weather) {
        let steps = (seconds / STEP).ceil().max(1.0);
        let step = seconds / steps;
        if weather.beat {
            self.let_go(weather);
        }
        for _ in 0..steps as usize {
            self.rain += (weather.loudness - self.rain) * (1.0 - (-step / 1.2).exp());
            self.rainfall(step, weather);
            self.age_tracks(step);
            self.run(step);
            self.settle(step);
        }
        // A track is kept until nothing uses it and nothing shows it.
        while self
            .tracks
            .last()
            .is_some_and(|track| !track.growing && track.points.is_empty())
        {
            self.tracks.pop();
        }
    }

    /// A drop gathers under a wet letter, then runs down from it.
    pub fn drip(&mut self, at: [f32; 2], size: f32) {
        if self.drops.len() >= MOST_DROPS {
            return;
        }
        let seed = self.chance.part();
        let mut drop = Drop::still(at, size, seed);
        drop.lit = 1.0;
        let run = Run {
            waits: self.chance.between(0.25, 0.7),
            pace: 0.5,
            loses: self.chance.between(0.016, 0.034),
            least: LIGHT_LETTER,
            // It is too small to leave any behind.
            until_bead: f32::INFINITY,
            ..self.fresh_run(1.0)
        };
        self.start(&mut drop, run);
        self.drops.push(drop);
    }

    fn fresh_run(&mut self, lit: f32) -> Run {
        let empty = |track: &Track| !track.growing && track.points.is_empty();
        let track = self.tracks.iter().position(empty).unwrap_or_else(|| {
            self.tracks.push(Track::default());
            self.tracks.len() - 1
        });
        self.tracks[track].lit = lit;
        // Marks under words must not outlive them.
        self.tracks[track].hurry = 1.0 + 1.8 * lit;
        self.tracks[track].growing = true;
        Run {
            track,
            waits: 0.0,
            age: 0.0,
            pace: 1.0,
            since_point: 0.0,
            until_bead: 0.02,
            loses: self.chance.between(0.0045, 0.010),
            least: LIGHT,
        }
    }

    fn start(&mut self, drop: &mut Drop, run: Run) {
        let width = drop.size * track_width(drop.at[1], drop.seed);
        self.tracks[run.track].points.push(Point {
            at: drop.at,
            // A mark from a letter starts as wide as it goes on.
            width: width * if drop.lit > 0.0 { 1.0 } else { 0.15 },
            age: 0.0,
        });
        drop.state = State::Running(run);
    }

    fn land(&mut self) {
        if self.drops.len() >= MOST_DROPS {
            return;
        }
        let chance = &mut self.chance;
        let at = [chance.between(0.0, self.wide), chance.between(-0.02, 1.0)];
        // Mostly tiny ones.
        let luck = chance.part();
        let size = 0.0018 + 0.0165 * luck * luck + 0.0012 * chance.part();
        let seed = chance.part();
        // Two drops in one place are one drop.
        let near = |drop: &Drop| {
            let [x, y] = [drop.at[0] - at[0], drop.at[1] - at[1]];
            x * x + y * y < (drop.size + size).powi(2) * 1.1
        };
        match self
            .drops
            .iter_mut()
            .find(|drop| drop.state == State::Still && near(drop))
        {
            Some(drop) => drop.size = join(drop.size, size),
            None => self.drops.push(Drop::still(at, size, seed)),
        }
    }

    fn rainfall(&mut self, step: f32, weather: &Weather) {
        let hard = 1.5 + 13.0 * self.rain;
        self.landing += step * hard * (0.3 + 0.7 * weather.presence);
        while self.landing >= 1.0 {
            self.landing -= 1.0;
            self.land();
        }
        // Too many at once is just noise.
        let room = 60.0 + (60.0 + 130.0 * self.rain) * weather.presence;
        let still = |drop: &&mut Drop| drop.state == State::Still;
        let count = self.drops.iter_mut().filter(still).count();
        let extra = count.saturating_sub(room as usize);
        // The oldest are first.
        for drop in self.drops.iter_mut().filter(still).take(extra) {
            drop.state = State::Drying;
        }
    }

    /// On a beat, a few big drops start to run.
    fn let_go(&mut self, weather: &Weather) {
        // With words up, some beats are enough.
        let skip = weather.presence < 0.5 && self.chance.part() < 0.6;
        if skip {
            return;
        }
        let count = 1 + (1.3 * weather.presence * weather.bass).round() as usize;
        for _ in 0..count {
            // Of a few places, the one with the biggest drop.
            let best = (0..14)
                .map(|_| self.chance.whole() as usize % self.drops.len().max(1))
                .filter(|index| {
                    self.drops
                        .get(*index)
                        .is_some_and(|drop| drop.state == State::Still && drop.at[1] < 0.62)
                })
                .max_by(|a, b| self.drops[*a].size.total_cmp(&self.drops[*b].size));
            if let Some(index) = best {
                let size = self.drops[index]
                    .size
                    .max(self.chance.between(0.009, 0.015));
                self.release(index, size, 1.25);
            }
        }
    }

    fn release(&mut self, index: usize, size: f32, pace: f32) {
        let run = Run {
            pace: pace * self.chance.between(0.75, 1.25),
            ..self.fresh_run(0.0)
        };
        let mut drop = self.drops[index];
        drop.size = size;
        self.start(&mut drop, run);
        self.drops[index] = drop;
    }

    fn age_tracks(&mut self, step: f32) {
        for track in &mut self.tracks {
            for point in &mut track.points {
                point.age += step * track.hurry;
            }
            track.lit *= (-step / 2.2).exp();
            track.points.retain(|point| point.age < FOG_RETURNS);
        }
    }

    fn run(&mut self, step: f32) {
        let mut beads = Vec::new();
        for index in 0..self.drops.len() {
            let mut drop = self.drops[index];
            let State::Running(mut run) = drop.state else {
                if drop.state == State::Still && drop.size > HEAVY {
                    self.release(index, drop.size, 0.8);
                }
                continue;
            };
            if run.waits > 0.0 {
                run.waits -= step;
                drop.state = State::Running(run);
                self.drops[index] = drop;
                continue;
            }
            run.age += step;
            // It sticks, slips and sticks again.
            let slip = wander(run.age * 1.15, drop.seed);
            let slip = 0.12 + 1.5 * slip * slip;
            let starting = (run.age / 0.35).min(1.0);
            let speed = (0.05 + 20.0 * drop.size) * slip * run.pace * starting;
            let fall = speed * step;
            let lean = wander(drop.at[1] * 7.0, drop.seed + 0.37) - 0.5;
            drop.at[1] += fall;
            drop.at[0] += fall * lean * 0.30;
            drop.stretch = (speed * 1.5).min(0.85);
            drop.size -= run.loses * fall;
            drop.lit *= (-step / 1.6).exp();

            run.since_point += fall;
            if run.since_point >= POINT_EVERY {
                run.since_point = 0.0;
                self.tracks[run.track].points.push(Point {
                    at: drop.at,
                    width: drop.size * track_width(drop.at[1], drop.seed),
                    age: 0.0,
                });
            }
            run.until_bead -= fall;
            if run.until_bead <= 0.0 {
                run.until_bead = self.chance.between(0.03, 0.12);
                let size = drop.size * self.chance.between(0.12, 0.32);
                let aside = drop.size * self.chance.between(-0.35, 0.35);
                let at = [drop.at[0] + aside, drop.at[1] - drop.size * 1.7];
                beads.push(Drop::still(at, size, self.chance.part()));
            }
            drop.state = State::Running(run);
            if drop.size < run.least {
                self.tracks[run.track].growing = false;
                drop.state = State::Still;
            }
            self.drops[index] = drop;
            self.swallow(index);
        }
        let room = MOST_DROPS.saturating_sub(self.drops.len());
        self.drops.extend(beads.into_iter().take(room));
    }

    /// A running drop takes in the ones it runs over.
    fn swallow(&mut self, index: usize) {
        let mut runner = self.drops[index];
        if !runner.running() {
            return;
        }
        for drop in &mut self.drops {
            let [x, y] = [drop.at[0] - runner.at[0], drop.at[1] - runner.at[1]];
            let reach = runner.radius + drop.radius * 0.6;
            let below = y > -runner.radius;
            if drop.state == State::Still && below && x * x + y * y < reach * reach {
                runner.size = join(runner.size, drop.size * 0.8).min(BIGGEST);
                drop.size = 0.0;
                drop.state = State::Drying;
                drop.radius *= 0.5;
            }
        }
        self.drops[index] = runner;
    }

    /// Drops grow and shrink smoothly, and leave when they are gone.
    fn settle(&mut self, step: f32) {
        for drop in &mut self.drops {
            let (goal, seconds) = match drop.state {
                State::Drying => (0.0, 0.7),
                State::Still => (drop.size, 0.12),
                State::Running(_) => (drop.size, 0.16),
            };
            drop.radius += (goal - drop.radius) * (1.0 - (-step / seconds).exp());
            if !drop.running() {
                drop.stretch *= (-step / 0.25).exp();
                drop.lit *= (-step / 1.6).exp();
            }
        }
        let tracks = &mut self.tracks;
        self.drops.retain(|drop| {
            let gone = drop.state == State::Drying && drop.radius < 0.0003;
            let below = drop.at[1] > 1.04;
            if let State::Running(run) = drop.state
                && below
            {
                tracks[run.track].growing = false;
            }
            !gone && !below
        });
    }

    /// Everywhere the fog has been wiped away.
    pub fn pieces(&self, pieces: &mut Vec<Piece>) {
        for (index, track) in self.tracks.iter().enumerate() {
            let mut add = |a: &Point, b: &Point| {
                pieces.push(Piece {
                    from: a.at,
                    to: b.at,
                    widths: [a.width, b.width],
                    clear: [clearness(a.age), clearness(b.age)],
                    lit: track.lit,
                });
            };
            for pair in track.points.windows(2) {
                add(&pair[0], &pair[1]);
            }
            let owner =
                |drop: &&Drop| matches!(drop.state, State::Running(run) if run.track == index);
            if let Some(last) = track.points.last()
                && let Some(drop) = self.drops.iter().find(owner)
            {
                let end = Point {
                    at: drop.at,
                    width: drop.radius * track_width(drop.at[1], drop.seed),
                    age: 0.0,
                };
                add(last, &end);
            }
        }
        pieces.truncate(MOST_TRACKS);
    }
}

/// How clear the glass is this long after a drop went by.
fn clearness(age: f32) -> f32 {
    let t = (1.0 - age / FOG_RETURNS).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How wide a track is here, for each size of drop. Water doesn't wipe evenly.
fn track_width(down: f32, seed: f32) -> f32 {
    0.30 + 0.34 * wander(down * 9.0, seed + 0.71)
}

/// The size of two drops that become one.
fn join(a: f32, b: f32) -> f32 {
    (a.powi(3) + b.powi(3)).cbrt()
}

/// A smooth, repeatable wander between 0 and 1.
fn wander(at: f32, seed: f32) -> f32 {
    let turn = std::f32::consts::TAU * seed;
    let slow = (at * 1.9 + turn * 3.0).sin();
    let quick = (at * 4.7 + turn * 7.0).sin();
    (0.5 + 0.32 * slow + 0.18 * quick).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 16.0 / 9.0;

    fn weather(loudness: f32) -> Weather {
        Weather {
            loudness,
            bass: loudness,
            beat: false,
            presence: 1.0,
        }
    }

    /// Plays some seconds with a beat every half second.
    fn play(glass: &mut Glass, fps: usize, seconds: usize, loudness: f32) {
        for frame in 0..fps * seconds {
            let beat = frame % (fps / 2) == 0;
            let weather = Weather {
                beat,
                ..weather(loudness)
            };
            glass.pass(1.0 / fps as f32, &weather);
        }
    }

    #[test]
    fn a_drop_falls_as_far_at_any_frame_rate() {
        let fall = |fps: usize| {
            let mut glass = Glass::new(5, WIDE);
            glass.drops.clear();
            glass.drops.push(Drop::still([0.8, 0.1], 0.012, 0.4));
            glass.release(0, 0.012, 1.0);
            // No rain, so nothing gets in its way.
            for _ in 0..fps * 2 {
                glass.age_tracks(1.0 / fps as f32);
                glass.run(1.0 / fps as f32);
            }
            glass.drops[0].at[1]
        };
        let (slow, fast) = (fall(30), fall(240));
        assert!(fast > 0.2, "it went to {fast}");
        assert!((slow - fast).abs() < 0.02, "{slow} and {fast}");
    }

    #[test]
    fn a_beat_makes_drops_run() {
        let mut glass = Glass::new(1, WIDE);
        let running = |glass: &Glass| glass.drops.iter().filter(|drop| drop.running()).count();
        let before = running(&glass);
        let beat = Weather {
            beat: true,
            ..weather(0.8)
        };
        glass.pass(1.0 / 60.0, &beat);
        assert!(running(&glass) > before);
    }

    #[test]
    fn louder_music_brings_more_rain() {
        let count = |loudness| {
            let mut glass = Glass::new(3, WIDE);
            play(&mut glass, 60, 12, loudness);
            glass.drops.len()
        };
        assert!(count(0.9) > count(0.05) + 30);
    }

    #[test]
    fn it_never_fills_up_or_leaves_the_glass() {
        let mut glass = Glass::new(9, WIDE);
        let mut pieces = Vec::new();
        for _ in 0..12 {
            play(&mut glass, 30, 10, 1.0);
            glass.drip([0.9, 0.5], 0.006);
            pieces.clear();
            glass.pieces(&mut pieces);
            assert!(glass.drops.len() <= MOST_DROPS);
            assert!(pieces.len() < MOST_TRACKS, "{} pieces", pieces.len());
            assert!(glass.tracks.len() < 200, "{} tracks", glass.tracks.len());
            for drop in &glass.drops {
                assert!(drop.radius.is_finite() && drop.radius <= BIGGEST + 0.001);
                assert!((-0.3..WIDE + 0.3).contains(&drop.at[0]));
                assert!((-0.1..1.1).contains(&drop.at[1]));
            }
        }
    }

    #[test]
    fn fog_comes_back_over_a_track() {
        let mut glass = Glass::new(2, WIDE);
        glass.drops.clear();
        glass.tracks.clear();
        glass.drip([0.5, 0.3], 0.008);
        for _ in 0..60 {
            glass.age_tracks(1.0 / 30.0);
            glass.run(1.0 / 30.0);
        }
        let clear = |glass: &Glass| {
            let mut pieces = Vec::new();
            glass.pieces(&mut pieces);
            pieces.iter().map(|p| p.clear[0]).fold(0.0, f32::max)
        };
        assert!(clear(&glass) > 0.8);
        glass.drops.clear();
        for _ in 0..30 * 12 {
            glass.age_tracks(1.0 / 30.0);
        }
        assert_eq!(clear(&glass), 0.0);
    }
}
