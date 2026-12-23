//! Working out the exact position from a player's occasional reports.
//!
//! Times are seconds on any steady clock, as long as every call uses the same one.

/// A bigger error than this is a real seek. Smaller ones are corrected smoothly.
const JUMP: f64 = 1.0;
const SMOOTHING: f64 = 1.5;
/// A song that is reported this close to its start really did just start.
const JUST_STARTED: f64 = 3.0;
/// A player stuck at zero for this long isn't really reporting a position.
const STUCK_AFTER: f64 = 2.0;

/// What a player last said about its position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub position: f64,
    /// When the position was right, not when it was read.
    pub at: f64,
}

#[derive(Debug, Default)]
pub struct Tracker {
    playing: bool,
    /// The best known position. `None` until the player or a tap gives one.
    anchor: Option<Report>,
    /// How far the shown position was from the best known one at `eased_from`.
    error: f64,
    eased_from: f64,
    last: Option<Report>,
    first_at_zero: Option<f64>,
    stuck: bool,
    tapped: bool,
}

impl Tracker {
    /// Where the song is now, or `None` if the player doesn't say.
    pub fn position(&self, now: f64) -> Option<f64> {
        let easing = (-(now - self.eased_from).max(0.0) / SMOOTHING).exp();
        Some((self.exact(now)? + self.error * easing).max(0.0))
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    fn exact(&self, now: f64) -> Option<f64> {
        let anchor = self.anchor?;
        let passed = if self.playing { now - anchor.at } else { 0.0 };
        Some(anchor.position + passed)
    }

    /// Takes the player's latest state. Repeating an old report is harmless.
    pub fn update(&mut self, playing: bool, report: Option<Report>, now: f64) {
        let shown = self.position(now);
        if playing != self.playing {
            // Hold the shown position, in case no fresh report comes with this.
            self.anchor = shown.map(|position| Report { position, at: now });
            self.error = 0.0;
            self.playing = playing;
        }
        let Some(report) = report.filter(|report| self.last != Some(*report)) else {
            return;
        };
        self.last = Some(report);
        self.notice_stuck(report);
        if self.tapped || self.stuck {
            return;
        }
        self.anchor = Some(report);
        let error = shown
            .zip(self.exact(now))
            .map(|(shown, exact)| shown - exact);
        self.error = error.filter(|e| playing && e.abs() < JUMP).unwrap_or(0.0);
        self.eased_from = now;
    }

    fn notice_stuck(&mut self, report: Report) {
        if report.position > 0.0 || !self.playing {
            self.first_at_zero = None;
            self.stuck = false;
            return;
        }
        let since = *self.first_at_zero.get_or_insert(report.at);
        if report.at - since >= STUCK_AFTER && !self.stuck {
            self.stuck = true;
            if !self.tapped {
                self.anchor = None;
            }
        }
    }

    /// Call when a different song starts. The new title often arrives before the
    /// new position, so an old position must not be used for the new song.
    pub fn song_changed(&mut self, now: f64) {
        let just_started = self
            .exact(now)
            .is_some_and(|position| !self.tapped && position < JUST_STARTED);
        self.tapped = false;
        self.error = 0.0;
        self.first_at_zero = None;
        if !just_started {
            let reports = self.last.is_some() && !self.stuck;
            self.anchor = reports.then_some(Report {
                position: 0.0,
                at: now,
            });
        }
    }

    /// Sets the position by hand, for players that don't report one.
    pub fn tap(&mut self, position: f64, now: f64) {
        self.anchor = Some(Report { position, at: now });
        self.error = 0.0;
        self.tapped = true;
    }

    /// True when the position came from a tap.
    pub fn tapped(&self) -> bool {
        self.tapped
    }

    /// True when only a tap can give the position.
    pub fn needs_tap(&self) -> bool {
        self.anchor.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(position: f64, at: f64) -> Option<Report> {
        Some(Report { position, at })
    }

    fn playing_from(position: f64) -> Tracker {
        let mut tracker = Tracker::default();
        tracker.update(true, at(position, 100.0), 100.0);
        tracker
    }

    fn close(tracker: &Tracker, now: f64, expected: f64) {
        let position = tracker.position(now).expect("a position");
        assert!((position - expected).abs() < 0.01, "{position}");
    }

    #[test]
    fn moves_on_between_reports() {
        let mut tracker = playing_from(30.0);
        close(&tracker, 107.5, 37.5);
        // The same old report again must not pull it back.
        tracker.update(true, at(30.0, 100.0), 110.0);
        close(&tracker, 110.0, 40.0);
    }

    #[test]
    fn uses_the_time_a_late_report_was_right() {
        let mut tracker = Tracker::default();
        tracker.update(true, at(30.0, 100.0), 134.0);
        close(&tracker, 134.0, 64.0);
    }

    #[test]
    fn freezes_when_paused_and_carries_on() {
        let mut tracker = playing_from(30.0);
        // This player gives no new position with its pause.
        tracker.update(false, at(30.0, 100.0), 105.0);
        close(&tracker, 105.0, 35.0);
        close(&tracker, 190.0, 35.0);
        tracker.update(true, at(30.0, 100.0), 200.0);
        close(&tracker, 202.0, 37.0);
        // This one does.
        tracker.update(false, at(37.2, 202.2), 202.3);
        close(&tracker, 300.0, 37.2);
    }

    #[test]
    fn stays_put_when_opened_on_a_paused_song() {
        let mut tracker = Tracker::default();
        tracker.update(false, at(30.0, 100.0), 500.0);
        close(&tracker, 600.0, 30.0);
    }

    #[test]
    fn jumps_on_a_seek() {
        let mut tracker = playing_from(30.0);
        tracker.update(true, at(120.0, 105.0), 105.1);
        close(&tracker, 105.1, 120.1);
        tracker.update(true, at(10.0, 106.0), 106.0);
        close(&tracker, 106.0, 10.0);
    }

    #[test]
    fn corrects_small_errors_smoothly_and_never_goes_back() {
        for error in [0.6, -0.6] {
            let mut tracker = playing_from(30.0);
            tracker.update(true, at(35.0 + error, 105.0), 105.0);
            close(&tracker, 105.0, 35.0);
            let mut before = 35.0;
            for step in 1..=100 {
                let now = 105.0 + step as f64 * 0.1;
                let position = tracker.position(now).unwrap();
                assert!(position > before, "went back at {now}");
                before = position;
            }
            close(&tracker, 115.0, 45.0 + error);
        }
    }

    #[test]
    fn ignores_the_old_position_when_the_song_changes() {
        let mut tracker = playing_from(200.0);
        tracker.song_changed(110.0);
        tracker.update(true, at(200.0, 100.0), 110.0);
        close(&tracker, 111.0, 1.0);
        tracker.update(true, at(0.0, 110.2), 111.0);
        close(&tracker, 120.0, 9.8);
    }

    #[test]
    fn keeps_a_new_position_that_came_before_the_title() {
        let mut tracker = playing_from(200.0);
        tracker.update(true, at(0.0, 110.0), 110.1);
        tracker.song_changed(110.5);
        close(&tracker, 112.0, 2.0);
    }

    #[test]
    fn needs_a_tap_when_there_is_no_position() {
        let mut tracker = Tracker::default();
        tracker.update(true, None, 100.0);
        assert_eq!(tracker.position(105.0), None);
        assert!(tracker.needs_tap());
        tracker.tap(12.0, 110.0);
        close(&tracker, 115.0, 17.0);
        tracker.update(false, None, 116.0);
        close(&tracker, 150.0, 18.0);
        tracker.song_changed(160.0);
        assert!(tracker.needs_tap());
    }

    #[test]
    fn notices_a_player_stuck_at_zero() {
        let mut tracker = playing_from(0.0);
        for step in 1..5 {
            let now = 100.0 + step as f64;
            tracker.update(true, at(0.0, now), now);
        }
        assert!(tracker.needs_tap());
        tracker.tap(12.0, 106.0);
        tracker.update(true, at(0.0, 107.0), 107.0);
        close(&tracker, 108.0, 14.0);
    }
}
