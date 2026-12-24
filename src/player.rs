//! Brings together the song, its position and its lyrics.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::kept::Kept;
use crate::lyrics::finder::{Finder, Places, Status};
use crate::lyrics::matching::{Song, cut_short, same_length};
use crate::lyrics::source::Record;
use crate::lyrics::store::{Cache, song_id};
use crate::lyrics::timing::{self, Cue, Script};
use crate::session::media::Media;
use crate::session::position::Tracker;

const NUDGE_MS: i32 = 50;

/// Something the user may want to know.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    SongStarted(Song),
    Lyrics(Status),
}

/// The lyrics at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Moment<'a> {
    /// Where the song is, moved by this song's nudge.
    pub position: f64,
    pub line: Option<&'a Arc<Cue>>,
    pub next: Option<&'a Arc<Cue>>,
}

pub struct Player {
    started: Instant,
    media: Media,
    finder: Finder,
    tracker: Tracker,
    song: Option<Song>,
    status: Option<Status>,
    script: Script,
    /// How much sooner each song's lyrics should be, in milliseconds.
    nudges: Kept<i32>,
    /// Where the lyrics the user chose are kept.
    choices: Option<Cache>,
}

impl Player {
    pub fn start(places: Places, nudges: Option<PathBuf>) -> std::io::Result<Self> {
        let started = Instant::now();
        let choices = places.cache.clone().map(Cache::new);
        Ok(Self {
            choices,
            started,
            media: Media::start(started)?,
            finder: Finder::start(places)?,
            tracker: Tracker::default(),
            song: None,
            status: None,
            script: Script::new(),
            nudges: Kept::load(nudges),
        })
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Takes in whatever has changed. Never blocks.
    pub fn update(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(change) = self.media.next() {
            let now = self.now();
            self.tracker.update(change.playing, change.report, now);
            let same =
                |song: &Song, new: &Song| song.title == new.title && song.artist == new.artist;
            match (&self.song, change.song) {
                (Some(old), Some(new)) if same(old, &new) => {
                    if better_length(old.duration, new.duration) {
                        self.look_again(new);
                    }
                }
                (_, Some(new)) => {
                    self.tracker.song_changed(now);
                    events.push(Event::SongStarted(new.clone()));
                    self.look_for(new);
                }
                (_, None) => {
                    self.song = None;
                    self.status = None;
                    self.script.clear();
                }
            }
        }
        while let Some((song, status)) = self.finder.next() {
            if self.song.as_ref() == Some(&song) && self.status.as_ref() != Some(&status) {
                events.push(Event::Lyrics(status.clone()));
                match &status {
                    Status::Found(lyrics) => self.script = timing::script(lyrics),
                    // Lyrics that are there stay until there is a better answer.
                    Status::Looking => {}
                    _ => self.script.clear(),
                }
                self.status = Some(status);
            }
        }
        events
    }

    fn look_for(&mut self, song: Song) {
        self.script.clear();
        self.look_again(song);
    }

    /// Looks for the same song again, now that more is known about it.
    fn look_again(&mut self, song: Song) {
        self.finder.look_for(song.clone());
        self.song = Some(song);
        self.status = None;
    }

    /// Looks for the lyrics again, now that it may look in other places.
    pub fn try_again(&mut self) {
        if !matches!(self.status, Some(Status::Found(_)))
            && let Some(song) = self.song.clone()
        {
            self.look_again(song);
        }
    }

    /// Whether the user chose this song's lyrics.
    pub fn chosen(&self) -> bool {
        let both = self.choices.as_ref().zip(self.song.as_ref());
        both.is_some_and(|(choices, song)| choices.chosen(song).is_some())
    }

    /// Uses these lyrics for this song from now on, or finds them by itself
    /// again. False if that couldn't be saved.
    pub fn choose(&mut self, record: Option<Record>) -> bool {
        let Some((choices, song)) = self.choices.as_ref().zip(self.song.clone()) else {
            return false;
        };
        if let Err(error) = choices.choose(&song, record) {
            eprintln!("Can't save the choice of lyrics: {error}");
            return false;
        }
        self.look_for(song);
        true
    }

    pub fn song(&self) -> Option<&Song> {
        self.song.as_ref()
    }

    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    pub fn position(&self) -> Option<f64> {
        self.tracker.position(self.now())
    }

    /// `late` is how many seconds later the sound is heard than it is played.
    pub fn moment(&self, late: f64) -> Moment<'_> {
        let Some(position) = self.position() else {
            return Moment::default();
        };
        let position = position + self.nudge_ms() as f64 / 1000.0 - late;
        let (line, next) = timing::at(&self.script, position);
        Moment {
            position,
            line,
            next,
        }
    }

    /// True when lyrics are ready but only a tap can say where the song is.
    pub fn needs_tap(&self) -> bool {
        matches!(self.status, Some(Status::Found(_)))
            && self.tracker.playing()
            && self.tracker.needs_tap()
    }

    /// The first line is starting now.
    pub fn tap(&mut self) {
        let Some(first) = self.script.first() else {
            return;
        };
        if self.tracker.needs_tap() || self.tracker.tapped() {
            self.tracker.tap(first.start, self.now());
        }
    }

    pub fn nudge_ms(&self) -> i32 {
        self.song
            .as_ref()
            .and_then(|song| self.nudges.get(song_id(song)))
            .unwrap_or(0)
    }

    /// Moves this song's lyrics by one step. Returns how much sooner they are
    /// now, in milliseconds.
    pub fn nudge(&mut self, sooner: bool) -> Option<i32> {
        let song = self.song.as_ref()?;
        let step = if sooner { NUDGE_MS } else { -NUDGE_MS };
        let nudge = self.nudges.get(song_id(song)).unwrap_or(0) + step;
        self.nudges
            .set(song_id(song), (nudge != 0).then_some(nudge));
        Some(nudge)
    }
}

/// Whether a new length for the same song says more than the old one. The right
/// one can arrive a moment after the title, and players that blend songs together
/// may later leave the end out.
fn better_length(old: Option<f64>, new: Option<f64>) -> bool {
    match (old, new) {
        (Some(old), Some(new)) => !same_length(old, new) && !cut_short(new, old),
        (old, new) => old.is_none() && new.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_whole_length_of_a_song() {
        assert!(better_length(None, Some(210.0)));
        assert!(better_length(Some(204.0), Some(210.0)));
        assert!(better_length(Some(180.0), Some(150.0)));
        assert!(!better_length(Some(210.0), Some(204.0)));
        assert!(!better_length(Some(210.0), Some(211.0)));
        assert!(!better_length(Some(210.0), None));
    }
}
