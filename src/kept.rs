//! Small things that are remembered for each song, in a file.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Serialize, de::DeserializeOwned};

/// More songs than anyone has, so a broken player can't fill the disk.
const MOST: usize = 50_000;

pub struct Kept<T> {
    path: Option<PathBuf>,
    songs: HashMap<String, T>,
}

impl<T: Copy + Serialize + DeserializeOwned> Kept<T> {
    /// A missing or broken file is the same as an empty one.
    pub fn load(path: Option<PathBuf>) -> Self {
        let text = path.as_ref().and_then(|path| fs::read(path).ok());
        let songs = text.and_then(|text| serde_json::from_slice(&text).ok());
        Self {
            path,
            songs: songs.unwrap_or_default(),
        }
    }

    pub fn get(&self, song: u64) -> Option<T> {
        self.songs.get(&format!("{song:016x}")).copied()
    }

    /// Remembers something about a song, or forgets it.
    pub fn set(&mut self, song: u64, value: Option<T>) {
        let song = format!("{song:016x}");
        match value {
            Some(value) if self.songs.len() < MOST => self.songs.insert(song, value),
            Some(_) => return,
            None => self.songs.remove(&song),
        };
        if let Err(error) = self.save() {
            eprintln!("Can't remember this song: {error}");
        }
    }

    fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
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
    fn remembers_between_runs() {
        let name = format!("nostatic-test-{}-kept.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut kept = Kept::load(Some(path.clone()));
        kept.set(1, Some(-150));
        kept.set(2, Some(50));
        kept.set(2, None);
        let again = Kept::<i32>::load(Some(path.clone()));
        assert_eq!((again.get(1), again.get(2)), (Some(-150), None));
        assert_eq!(again.songs.len(), 1);
        fs::remove_file(path).unwrap();
    }
}
