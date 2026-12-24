//! Finds lyrics in the background, so drawing never waits for the internet.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use super::Lyrics;
use super::choose::{self, Answer};
use super::matching::Song;
use super::source::Source;
use super::store::{Cache, from_folder};

/// Skipping through songs shouldn't ask about every one of them.
const SETTLE: Duration = Duration::from_millis(700);
const FIRST_RETRY: Duration = Duration::from_secs(5);
const LONGEST_RETRY: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Looking,
    Found(Lyrics),
    PlainOnly,
    Instrumental,
    NotFound,
    /// The service can't be reached. It is tried again while the song plays.
    Unreachable,
    /// Nothing on this PC, and looking online is switched off.
    OfflineOnly,
}

pub struct Places {
    pub folder: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    /// `None` never goes online.
    pub online: Option<Box<dyn Source>>,
    /// While this is true, nothing is looked for online.
    pub offline: Arc<AtomicBool>,
}

pub struct Finder {
    songs: Sender<Song>,
    found: Receiver<(Song, Status)>,
}

impl Finder {
    /// The thread ends by itself when the `Finder` is dropped.
    pub fn start(places: Places) -> std::io::Result<Self> {
        let (songs, requests) = channel();
        let (answers, found) = channel();
        let worker = Worker {
            places,
            requests,
            answers,
            wait: FIRST_RETRY,
            not_before: None,
        };
        thread::Builder::new()
            .name("lyrics".into())
            .spawn(move || worker.run())?;
        Ok(Self { songs, found })
    }

    /// Starts looking. A newer request replaces an older one.
    pub fn look_for(&self, song: Song) {
        let _ = self.songs.send(song);
    }

    /// The next waiting answer, if there is one. Never blocks.
    pub fn next(&self) -> Option<(Song, Status)> {
        self.found.try_recv().ok()
    }
}

struct Worker {
    places: Places,
    requests: Receiver<Song>,
    answers: Sender<(Song, Status)>,
    wait: Duration,
    not_before: Option<Instant>,
}

impl Worker {
    fn run(mut self) {
        let mut next = self.requests.recv().ok();
        while let Some(song) = next.take() {
            next = match self.handle(&song) {
                Ok(newer) => newer.or_else(|| self.requests.recv().ok()),
                Err(Closed) => None,
            };
        }
    }

    /// Answers for one song. Returns a newer song if one interrupted it.
    fn handle(&mut self, song: &Song) -> Result<Option<Song>, Closed> {
        let cache = self.places.cache.clone().map(Cache::new);
        // The user's own choice comes before everything else.
        let chosen = cache.as_ref().and_then(|cache| cache.chosen(song));
        if let Some(lyrics) = chosen.as_ref().and_then(choose::synced) {
            return self.send(song, Status::Found(lyrics)).map(|()| None);
        }
        let folder = self.places.folder.as_ref();
        if let Some(lyrics) = folder.and_then(|folder| from_folder(folder, song)) {
            return self.send(song, Status::Found(lyrics)).map(|()| None);
        }
        if let Some(answer) = cache.as_ref().and_then(|cache| cache.get(song)) {
            return self.send(song, status(&answer)).map(|()| None);
        }
        if self.places.online.is_none() || self.offline() {
            return self.send(song, Status::OfflineOnly).map(|()| None);
        }

        self.send(song, Status::Looking)?;
        let mut pause = SETTLE;
        loop {
            if let Some(at) = self.not_before {
                pause = pause.max(at.saturating_duration_since(Instant::now()));
            }
            match self.requests.recv_timeout(pause) {
                Ok(newer) => return Ok(Some(newer)),
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.offline() {
                return self.send(song, Status::OfflineOnly).map(|()| None);
            }
            let online = self.places.online.as_mut().ok_or(Closed)?;
            match choose::find(online.as_mut(), song) {
                Ok(answer) => {
                    self.wait = FIRST_RETRY;
                    self.not_before = None;
                    if let Some(Err(error)) = cache.map(|cache| cache.put(song, &answer)) {
                        eprintln!("Can't save lyrics for next time: {error}");
                    }
                    return self.send(song, status(&answer)).map(|()| None);
                }
                Err(failure) => {
                    eprintln!("Can't look for lyrics: {}", failure.reason);
                    let wait = failure.retry_after.unwrap_or(self.wait);
                    self.not_before = Some(Instant::now() + wait);
                    self.wait = (self.wait * 2).min(LONGEST_RETRY);
                    self.send(song, Status::Unreachable)?;
                }
            }
        }
    }

    fn offline(&self) -> bool {
        self.places.offline.load(Ordering::Relaxed)
    }

    fn send(&self, song: &Song, status: Status) -> Result<(), Closed> {
        self.answers
            .send((song.clone(), status))
            .map_err(|_| Closed)
    }
}

/// The `Finder` was dropped.
struct Closed;

fn status(answer: &Answer) -> Status {
    match answer {
        Answer::Synced(record) => choose::synced(record).map_or(Status::NotFound, Status::Found),
        Answer::PlainOnly => Status::PlainOnly,
        Answer::Instrumental => Status::Instrumental,
        Answer::NotFound => Status::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::lyrics::source::{Failure, Record};

    /// Fails a number of times, then has every song. Counts songs asked about.
    struct Flaky {
        failures: usize,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Source for Flaky {
        fn get(&mut self, song: &Song) -> Result<Option<Record>, Failure> {
            self.asked.lock().unwrap().push(song.title.clone());
            if self.failures > 0 {
                self.failures -= 1;
                return Err(Failure {
                    reason: "test".into(),
                    retry_after: Some(Duration::from_millis(20)),
                });
            }
            Ok(Some(Record {
                track_name: song.title.clone(),
                artist_name: song.artist.clone(),
                duration: song.duration,
                synced_lyrics: Some(format!("[00:01.00]{}", song.title)),
                ..Record::default()
            }))
        }

        fn search(&mut self, _: &str, _: Option<&str>) -> Result<Vec<Record>, Failure> {
            Ok(Vec::new())
        }
    }

    fn song(title: &str) -> Song {
        Song {
            title: title.into(),
            artist: "A".into(),
            album: String::new(),
            duration: Some(180.0),
        }
    }

    fn start(failures: usize) -> (Finder, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let online = Flaky {
            failures,
            asked: asked.clone(),
        };
        let finder = Finder::start(Places {
            folder: None,
            cache: None,
            online: Some(Box::new(online)),
            offline: Arc::default(),
        });
        (finder.unwrap(), asked)
    }

    fn wait(finder: &Finder) -> (String, Status) {
        let (song, status) = finder.found.recv_timeout(Duration::from_secs(10)).unwrap();
        (song.title, status)
    }

    #[test]
    fn tries_again_after_a_failure() {
        let (finder, _) = start(1);
        finder.look_for(song("one"));
        assert_eq!(wait(&finder).1, Status::Looking);
        assert_eq!(wait(&finder).1, Status::Unreachable);
        assert!(matches!(wait(&finder).1, Status::Found(_)));
    }

    #[test]
    fn asks_only_about_the_song_you_stop_on() {
        let (finder, asked) = start(0);
        for title in ["one", "two", "three"] {
            finder.look_for(song(title));
        }
        while !matches!(wait(&finder), (title, Status::Found(_)) if title == "three") {}
        assert_eq!(*asked.lock().unwrap(), ["three"]);
    }

    #[test]
    fn never_goes_online_when_told_not_to() {
        let places = Places {
            folder: None,
            cache: None,
            online: None,
            offline: Arc::default(),
        };
        let finder = Finder::start(places).unwrap();
        finder.look_for(song("one"));
        assert_eq!(wait(&finder).1, Status::OfflineOnly);
    }
}
