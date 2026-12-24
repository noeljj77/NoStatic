//! What an online lyrics service has to provide, so it can be swapped.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::matching::Song;

/// One entry from the service.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    pub track_name: String,
    pub artist_name: String,
    pub album_name: Option<String>,
    pub duration: Option<f64>,
    pub instrumental: bool,
    pub has_word_sync: bool,
    pub plain_lyrics: Option<String>,
    pub synced_lyrics: Option<String>,
    /// The service's own format, which can hold word times.
    pub lyricsfile: Option<String>,
}

/// The service couldn't answer. This says nothing about whether it has the song.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub reason: String,
    /// How long the service asked to be left alone for.
    pub retry_after: Option<Duration>,
}

pub trait Source: Send {
    /// The entry for exactly this song.
    fn get(&mut self, song: &Song) -> Result<Option<Record>, Failure>;
    /// Entries with a similar title, by any artist if none is given.
    fn search(&mut self, title: &str, artist: Option<&str>) -> Result<Vec<Record>, Failure>;
    /// Entries with these words anywhere in their title, artist or album.
    fn any(&mut self, words: &str) -> Result<Vec<Record>, Failure> {
        self.search(words, None)
    }
}
