//! Someone small with big headphones, walking in time with the music.

/// The size of a frame, in cells.
pub const SIZE: [usize; 2] = [16, 24];
/// Four of walking, then two of standing still.
pub const FRAMES: usize = 6;
/// The feet are this many rows from the top.
const FEET: usize = 24;

const BODY: [&str; 16] = [
    "....aaaa....",
    "...ahhhha...",
    "..ahhhhhha..",
    "..hhhhhhhh..",
    "..haahhsss..",
    "..aaaasskss.",
    "..aaaasssss.",
    "..haahssss..",
    "...hh.sss...",
    "...ccccc....",
    "..ccccccc...",
    "..dcccccc...",
    "..dcccccc...",
    "..ddccccc...",
    "..ddccccc...",
    "...ddddd....",
];
/// The arm nearest to us: behind, down, and in front.
const ARMS: [&[&str]; 3] = [
    &["..dd", ".dd.", "dd..", "ss.."],
    &["dd", "dd", "dd", "dd", "ss"],
    &["dd...", ".dd..", "..dds"],
];
/// Far apart, passing, far apart the other way, and passing again. The far leg
/// is darker.
const LEGS: [[&str; 7]; 5] = [
    [
        "...ttuu...",
        "...ttuuu..",
        "..tt..uu..",
        "..tt...uu.",
        ".tt....uu.",
        ".tt.....w.",
        "ww......ww",
    ],
    [
        "...tuu....",
        "...ttu....",
        "...ttuu...",
        "...tt.u...",
        "...ttw....",
        "...tt.....",
        "...www....",
    ],
    [
        "...uutt...",
        "...uuttt..",
        "..uu..tt..",
        "..uu...tt.",
        ".uu....tt.",
        ".uu.....w.",
        "ww......ww",
    ],
    [
        "...utt....",
        "...uut....",
        "...uutt...",
        "...uu.t...",
        "...uuw....",
        "...uu.....",
        "...www....",
    ],
    [
        "...ttuu...",
        "...ttuu...",
        "...ttuu...",
        "...ttuu...",
        "...ttuu...",
        "...ttuu...",
        "...wwww...",
    ],
];

fn colour(letter: char) -> Option<[u8; 4]> {
    let [r, g, b] = match letter {
        'a' => [237, 158, 71],  // headphones
        'h' => [74, 58, 74],    // hair
        's' => [222, 170, 138], // skin
        'k' => [38, 30, 44],    // eye
        'c' => [235, 222, 194], // coat
        'd' => [176, 158, 146], // coat, in shade
        't' => [104, 96, 134],  // the near leg
        'u' => [72, 66, 98],    // the far leg
        'w' => [235, 222, 194], // shoes
        _ => return None,
    };
    Some([r, g, b, 255])
}

/// All the frames next to each other, 4 bytes for each cell.
pub fn picture() -> Vec<u8> {
    let [wide, tall] = SIZE;
    let mut picture = vec![0; wide * FRAMES * tall * 4];
    let mut stamp = |frame: usize, art: &[&str], left: usize, top: usize| {
        for (y, row) in art.iter().enumerate() {
            for (x, letter) in row.chars().enumerate() {
                if let Some(colour) = colour(letter) {
                    let at = (top + y) * wide * FRAMES + frame * wide + left + x;
                    picture[at * 4..at * 4 + 4].copy_from_slice(&colour);
                }
            }
        }
    };
    // Which legs, which arm, and how much lower the body is.
    let frames = [
        (0, 2, 1),
        (1, 1, 0),
        (2, 0, 1),
        (3, 1, 0),
        (4, 1, 0),
        (4, 1, 1),
    ];
    for (frame, (legs, arm, low)) in frames.into_iter().enumerate() {
        stamp(frame, &LEGS[legs], 2, FEET - 7);
        stamp(frame, &BODY, 2, 1 + low);
        let left = [3, 6, 7][arm];
        stamp(frame, ARMS[arm], left, 11 + low);
    }
    outline(&mut picture);
    picture
}

/// A dark edge, so lit windows behind don't look like part of the face.
fn outline(picture: &mut [u8]) {
    const EDGE: [u8; 4] = [10, 9, 16, 254];
    let wide = SIZE[0] * FRAMES;
    let solid = |picture: &[u8], x: usize, y: usize| picture[(y * wide + x) * 4 + 3] == 255;
    for y in 0..SIZE[1] {
        for x in 0..wide {
            let frame = x / SIZE[0] * SIZE[0];
            let columns = x.saturating_sub(1).max(frame)..=(x + 1).min(frame + SIZE[0] - 1);
            let rows = y.saturating_sub(1)..=(y + 1).min(SIZE[1] - 1);
            let mut around = columns.map(|x| (x, y)).chain(rows.map(|y| (x, y)));
            if !solid(picture, x, y) && around.any(|(x, y)| solid(picture, x, y)) {
                let at = (y * wide + x) * 4;
                picture[at..at + 4].copy_from_slice(&EDGE);
            }
        }
    }
}

/// Steps that land on the beat.
#[derive(Default)]
pub struct Stride {
    /// Steps so far. A foot lands at every whole number.
    pub steps: f64,
    /// Steps a second.
    rate: f64,
    /// Seconds since the last beat.
    since: f64,
    /// How far the feet are from the beat, in steps.
    off: f64,
    /// 0 is standing, 1 is walking.
    pub going: f64,
}

/// Steps a second, for a stroll and at the most.
const STROLL: f64 = 1.5;
const SLOWEST: f64 = 1.25;
const FASTEST: f64 = 2.5;

impl Stride {
    pub fn walk(&mut self, seconds: f64, beat: bool, silent: bool) {
        if self.rate == 0.0 {
            self.rate = STROLL;
        }
        self.since += seconds;
        if beat {
            // Quick beats get a step for every other one.
            let mut rate = 1.0 / self.since.max(0.05);
            let mut beats = 1.0;
            while rate > FASTEST {
                rate /= 2.0;
                beats *= 2.0;
            }
            while rate < SLOWEST && rate > SLOWEST / 4.0 {
                rate *= 2.0;
            }
            if rate >= SLOWEST {
                self.rate += (rate - self.rate) * 0.25;
            }
            self.since = 0.0;
            self.off = self.steps - (self.steps * beats).round() / beats;
        }
        let going = if silent { 0.0 } else { 1.0 };
        self.going += (going - self.going) * (1.0 - (-seconds / 0.35).exp());
        // Catch up or hold back a little, but never walk backwards.
        let fix = (self.off * 3.0).clamp(-0.6, 0.6);
        self.off -= fix * seconds;
        self.steps += (self.rate - fix) * self.going * seconds;
    }

    /// The frame to show.
    pub fn frame(&self, time: f32) -> usize {
        if self.going < 0.25 {
            // Breathing.
            return 4 + usize::from(time.rem_euclid(2.4) > 1.2);
        }
        ((self.steps * 2.0 + 0.5) as u64 % 4) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feet_land_on_the_beat() {
        for beats_a_minute in [84.0, 100.0, 128.0, 174.0] {
            let gap = 60.0 / beats_a_minute;
            let mut stride = Stride::default();
            let (mut next, mut late) = (0.0, 0.0f64);
            for frame in 0..60 * 30 {
                let time = frame as f64 / 60.0;
                let beat = time >= next;
                stride.walk(1.0 / 60.0, beat, false);
                if beat {
                    next += gap;
                    // Every other beat is halfway between steps at high speeds.
                    let steps = stride.steps * if beats_a_minute > 150.0 { 2.0 } else { 1.0 };
                    if time > 20.0 {
                        late = late.max((steps - steps.round()).abs());
                    }
                }
            }
            assert!(late < 0.2, "{beats_a_minute}: {late}");
        }
    }

    #[test]
    fn stands_still_when_it_is_silent_and_never_walks_backwards() {
        let mut stride = Stride::default();
        let mut before = 0.0;
        for frame in 0..1200 {
            stride.walk(1.0 / 60.0, frame % 17 == 0, frame > 600);
            assert!(stride.steps >= before);
            before = stride.steps;
        }
        assert!(stride.going < 0.01 && stride.frame(0.0) >= 4);
    }

    #[test]
    fn every_frame_has_someone_in_it_with_feet_on_the_ground() {
        let picture = picture();
        let row = SIZE[0] * FRAMES * 4;
        assert_eq!(picture.len(), row * SIZE[1]);
        let last = &picture[row * (SIZE[1] - 1)..];
        for frame in last.chunks(SIZE[0] * 4) {
            assert!(frame.iter().any(|value| *value > 0));
        }
    }
}
