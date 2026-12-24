//! Brings together the song, its position and its lyrics.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::lyrics::finder::{Finder, Places, Status};
use crate::lyrics::matching::{Song, cut_short, same_length};
use crate::lyrics::store::song_id;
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
    nudges: Nudges,
}

impl Player {
    pub fn start(places: Places, nudges: Option<PathBuf>) -> std::io::Result<Self> {
        let started = Instant::now();
        Ok(Self {
            started,
            media: Media::start(started)?,
            finder: Finder::start(places)?,
            tracker: Tracker::default(),
            song: None,
            status: None,
            script: Script::new(),
            nudges: Nudges::load(nudges),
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

    pub fn song(&self) -> Option<&Song> {
        self.song.as_ref()
    }

    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    pub fn position(&self) -> Option<f64> {
        self.tracker.position(self.now())
    }

    pub fn moment(&self) -> Moment<'_> {
        let Some(position) = self.position() else {
            return Moment::default();
        };
        let position = position + self.nudge_ms() as f64 / 1000.0;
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

    fn nudge_ms(&self) -> i32 {
        self.song.as_ref().map_or(0, |song| self.nudges.get(song))
    }

    /// Moves this song's lyrics by one step. Returns how much sooner they are
    /// now, in milliseconds.
    pub fn nudge(&mut self, sooner: bool) -> Option<i32> {
        let song = self.song.as_ref()?;
        let step = if sooner { NUDGE_MS } else { -NUDGE_MS };
        let nudge = self.nudges.get(song) + step;
        self.nudges.set(song, nudge);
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

/// How much sooner each song's lyrics should be, in milliseconds.
struct Nudges {
    path: Option<PathBuf>,
    songs: HashMap<String, i32>,
}

impl Nudges {
    fn load(path: Option<PathBuf>) -> Self {
        let text = path.as_ref().and_then(|path| fs::read(path).ok());
        let songs = text.and_then(|text| serde_json::from_slice(&text).ok());
        Self {
            path,
            songs: songs.unwrap_or_default(),
        }
    }

    fn get(&self, song: &Song) -> i32 {
        let id = format!("{:016x}", song_id(song));
        self.songs.get(&id).copied().unwrap_or(0)
    }

    fn set(&mut self, song: &Song, nudge: i32) {
        self.songs.insert(format!("{:016x}", song_id(song)), nudge);
        self.songs.retain(|_, nudge| *nudge != 0);
        if let Some(path) = &self.path
            && let Err(error) = self.save(path)
        {
            eprintln!("Can't remember the timing for this song: {error}");
        }
    }

    fn save(&self, path: &PathBuf) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, serde_json::to_vec(&self.songs)?)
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

    #[test]
    fn remembers_nudges_between_runs() {
        let name = format!("nostatic-test-{}-nudges.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let song = |title: &str| Song {
            title: title.into(),
            ..Song::default()
        };
        let mut nudges = Nudges::load(Some(path.clone()));
        nudges.set(&song("one"), -150);
        nudges.set(&song("two"), 50);
        nudges.set(&song("two"), 0);
        let again = Nudges::load(Some(path.clone()));
        assert_eq!(again.get(&song("one")), -150);
        assert_eq!(again.songs.len(), 1);
        fs::remove_file(path).unwrap();
    }
}
