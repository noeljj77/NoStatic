//! Brings together the song, its position and its lyrics.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crate::lyrics::finder::{Finder, Places, Status};
use crate::lyrics::matching::{Song, same_length};
use crate::lyrics::store::song_id;
use crate::session::media::Media;
use crate::session::position::Tracker;

/// Lines come in slightly early, so they can be read as they are sung.
const LEAD: f64 = 0.15;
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
    pub line: Option<&'a str>,
    pub progress: f32,
    pub next: Option<&'a str>,
}

pub struct Player {
    started: Instant,
    media: Media,
    finder: Finder,
    tracker: Tracker,
    song: Option<Song>,
    status: Option<Status>,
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
                    // The right length can arrive a moment after the title.
                    let length = |a: Option<f64>, b: Option<f64>| match (a, b) {
                        (Some(a), Some(b)) => same_length(a, b),
                        (a, b) => a == b,
                    };
                    if !length(old.duration, new.duration) {
                        self.look_for(new);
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
                }
            }
        }
        while let Some((song, status)) = self.finder.next() {
            if self.song.as_ref() == Some(&song) && self.status.as_ref() != Some(&status) {
                events.push(Event::Lyrics(status.clone()));
                self.status = Some(status);
            }
        }
        events
    }

    fn look_for(&mut self, song: Song) {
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
        let (Some(Status::Found(lyrics)), Some(position)) = (&self.status, self.position()) else {
            return Moment::default();
        };
        let position = position + LEAD + self.nudge_ms() as f64 / 1000.0;
        let current = lyrics.at(position);
        let next = lyrics.lines.partition_point(|line| line.start <= position);
        Moment {
            line: current.map(|(index, _)| &*lyrics.lines[index].text),
            progress: current.map_or(0.0, |(_, progress)| progress),
            next: lyrics.lines.get(next).map(|line| &*line.text),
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
        let Some(Status::Found(lyrics)) = &self.status else {
            return;
        };
        if self.tracker.needs_tap() || self.tracker.tapped() {
            let first = lyrics.lines.iter().find(|line| !line.text.is_empty());
            let start = first.map_or(0.0, |line| line.start);
            self.tracker.tap(start, self.now());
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
