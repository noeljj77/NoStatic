//! Lowers the detail behind the words when frames start to come late.

const STEPS: [f32; 3] = [1.0, 0.75, 0.5];
/// Seconds of frames that are judged together.
const WATCH: f32 = 2.0;
/// Fewer frames than this say nothing.
const LEAST: u32 = 10;
/// How long everything has to go well before trying more detail.
const PATIENCE: f32 = 30.0;
const MOST_PATIENCE: f32 = 960.0;
/// A longer gap is not from drawing: the window was busy or away.
const PAUSE: f32 = 0.25;

pub struct Quality {
    step: usize,
    seconds: f32,
    frames: u32,
    late: u32,
    /// Seconds without trouble.
    steady: f32,
    patience: f32,
    /// More detail is being tried out.
    trying: bool,
}

impl Default for Quality {
    fn default() -> Self {
        Self {
            step: 0,
            seconds: 0.0,
            frames: 0,
            late: 0,
            steady: 0.0,
            patience: PATIENCE,
            trying: false,
        }
    }
}

impl Quality {
    /// How large to draw what is behind the words, up to 1.
    pub fn detail(&self) -> f32 {
        STEPS[self.step]
    }

    /// `seconds` is the time since the last frame, and `refresh` the time the
    /// monitor shows each one for.
    pub fn frame(&mut self, seconds: f32, refresh: f32) {
        if seconds > PAUSE {
            return;
        }
        self.seconds += seconds;
        self.frames += 1;
        self.late += u32::from(seconds > refresh * 1.5);
        if self.seconds < WATCH {
            return;
        }
        let share = self.late as f32 / self.frames as f32;
        if self.frames >= LEAST {
            self.judge(share);
        }
        (self.seconds, self.frames, self.late) = (0.0, 0, 0);
    }

    fn judge(&mut self, late: f32) {
        // Now and then every frame is late for reasons of its own.
        if late > 0.15 {
            if self.trying {
                // That was too much, so don't try again so soon.
                self.patience = (self.patience * 2.0).min(MOST_PATIENCE);
                self.trying = false;
            }
            self.step = (self.step + 1).min(STEPS.len() - 1);
            self.steady = 0.0;
            return;
        }
        if late > 0.03 {
            self.steady = 0.0;
            return;
        }
        self.steady += self.seconds;
        if self.steady >= self.patience {
            self.trying = self.step > 0;
            self.step = self.step.saturating_sub(1);
            self.steady = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFRESH: f32 = 1.0 / 60.0;

    /// Plays on a card that needs `whole` seconds at full detail. Returns the
    /// detail after each second.
    fn play(quality: &mut Quality, whole: f32, seconds: usize) -> Vec<f32> {
        let mut details = Vec::new();
        for _ in 0..seconds {
            let mut time = 0.0;
            while time < 1.0 {
                // The monitor only takes a picture every so often.
                let needs = whole * quality.detail() * quality.detail();
                let frame = (needs / REFRESH).ceil() * REFRESH;
                quality.frame(frame, REFRESH);
                time += frame;
            }
            details.push(quality.detail());
        }
        details
    }

    #[test]
    fn a_fast_card_always_has_full_detail() {
        let mut quality = Quality::default();
        assert!(play(&mut quality, 0.01, 300).iter().all(|d| *d == 1.0));
        // One slow frame, or coming back from somewhere else, changes nothing.
        quality.frame(0.2, REFRESH);
        quality.frame(5.0, REFRESH);
        assert!(play(&mut quality, 0.01, 10).iter().all(|d| *d == 1.0));
    }

    #[test]
    fn a_slow_card_gets_less_detail_quickly_and_does_not_keep_changing() {
        let mut quality = Quality::default();
        let details = play(&mut quality, 0.025, 1800);
        assert_eq!(details[5], 0.75);
        let changes = details.windows(2).filter(|two| two[0] != two[1]).count();
        assert!(changes <= 14, "{changes} changes in half an hour");
        let full = details.iter().filter(|d| **d == 1.0).count();
        assert!(full < 40, "{full} slow seconds");
    }

    #[test]
    fn detail_comes_back_when_there_is_time_again() {
        let mut quality = Quality::default();
        assert_eq!(play(&mut quality, 0.05, 10).last(), Some(&0.5));
        assert_eq!(play(&mut quality, 0.01, 70).last(), Some(&1.0));
    }
}
