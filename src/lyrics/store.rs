//! Lyrics kept on this PC: the user's own `.lrc` files, and past answers.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::choose::Answer;
use super::matching::{Song, same_artist, same_title};
use super::source::Record;
use super::{Lyrics, lrc};

/// Anything but timed lyrics is asked for again after this long.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// Goes up when finding lyrics gets better, so that songs without any are asked
/// for again.
const RULES: u32 = 1;
const LARGEST_FILE: u64 = 1_000_000;

/// Looks for a song in a folder of `.lrc` files. The artist and title can be in
/// the file's tags, or in its name as "Artist - Title".
pub fn from_folder(folder: &Path, song: &Song) -> Option<Lyrics> {
    let files = fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path());
    files
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
        })
        .find_map(|path| {
            if fs::metadata(&path).ok()?.len() > LARGEST_FILE {
                return None;
            }
            let text = String::from_utf8_lossy(&fs::read(&path).ok()?).into_owned();
            let name = path.file_stem()?.to_str()?;
            let named = name.split_once(" - ").is_some_and(|(artist, title)| {
                same_artist(artist, &song.artist) && same_title(title, &song.title)
            });
            let tagged = tag(&text, "ti").is_some_and(|title| same_title(title, &song.title))
                && tag(&text, "ar").is_some_and(|artist| same_artist(artist, &song.artist));
            if named || tagged {
                lrc::parse(&text)
            } else {
                None
            }
        })
}

fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let inside = line.trim().strip_prefix('[')?.strip_suffix(']')?;
        let (key, value) = inside.split_once(':')?;
        key.eq_ignore_ascii_case(name).then_some(value.trim())
    })
}

/// Past answers from the lyrics service, one small file each.
pub struct Cache {
    folder: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    /// Unix seconds.
    asked_at: u64,
    #[serde(default)]
    rules: u32,
    title: String,
    artist: String,
    answer: Answer,
}

impl Cache {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn get(&self, song: &Song) -> Option<Answer> {
        self.get_at(song, unix_now())
    }

    fn get_at(&self, song: &Song, now: u64) -> Option<Answer> {
        let entry: Entry = serde_json::from_slice(&fs::read(self.path(song)).ok()?).ok()?;
        let same = entry.title == song.title && entry.artist == song.artist;
        let fresh = matches!(entry.answer, Answer::Synced(_))
            || (entry.rules == RULES
                && now.saturating_sub(entry.asked_at) < ASK_AGAIN_AFTER.as_secs());
        (same && fresh).then_some(entry.answer)
    }

    pub fn put(&self, song: &Song, answer: &Answer) -> std::io::Result<()> {
        self.write(&self.path(song), song, answer)
    }

    fn write(&self, path: &Path, song: &Song, answer: &Answer) -> std::io::Result<()> {
        let entry = Entry {
            asked_at: unix_now(),
            rules: RULES,
            title: song.title.clone(),
            artist: song.artist.clone(),
            answer: answer.clone(),
        };
        fs::create_dir_all(&self.folder)?;
        // Written in full, then renamed, so a crash can't leave half a file.
        let partial = path.with_extension("partial");
        fs::write(&partial, serde_json::to_vec(&entry)?)?;
        fs::rename(partial, path)
    }

    /// The lyrics the user chose for a song.
    pub fn chosen(&self, song: &Song) -> Option<Record> {
        let entry: Entry = serde_json::from_slice(&fs::read(self.chosen_path(song)).ok()?).ok()?;
        match entry.answer {
            Answer::Synced(record) if entry.title == song.title && entry.artist == song.artist => {
                Some(*record)
            }
            _ => None,
        }
    }

    /// Keeps the user's choice, or forgets it.
    pub fn choose(&self, song: &Song, record: Option<Record>) -> std::io::Result<()> {
        let path = self.chosen_path(song);
        match record {
            Some(record) => self.write(&path, song, &Answer::Synced(Box::new(record))),
            None => fs::remove_file(path),
        }
    }

    /// Players don't always give the same length, so a choice is kept without it.
    fn chosen_path(&self, song: &Song) -> PathBuf {
        let duration = None;
        let song = Song {
            duration,
            ..song.clone()
        };
        let name = format!("chosen-{:016x}.json", song_id(&song));
        self.folder.join(name)
    }

    fn path(&self, song: &Song) -> PathBuf {
        self.folder.join(format!("{:016x}.json", song_id(song)))
    }
}

/// A number that stays the same for a song between runs (FNV-1a).
pub fn song_id(song: &Song) -> u64 {
    let length = song.duration.map_or(-1, |seconds| seconds.round() as i64);
    let text = format!("{}\n{}\n{length}", song.title, song.artist);
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

fn unix_now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let id = std::process::id();
            let path = std::env::temp_dir().join(format!("nostatic-test-{id}-{name}"));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn song() -> Song {
        Song {
            title: "Paper Boats".into(),
            artist: "First, Second".into(),
            album: String::new(),
            duration: Some(180.0),
        }
    }

    #[test]
    fn finds_files_by_name_or_tags() {
        let folder = Folder::new("files");
        let write = |name: &str, text: &str| fs::write(folder.0.join(name), text).unwrap();
        write("notes.txt", "[00:01.00]no");
        write("Paper Boats.lrc", "[00:01.00]no artist");
        write("Tribute Band - Paper Boats.lrc", "[00:01.00]cover");
        assert_eq!(from_folder(&folder.0, &song()), None);

        write(
            "track 7.LRC",
            "[ti:Paper Boats]\n[ar: First]\n[00:01.00]tags",
        );
        assert_eq!(
            from_folder(&folder.0, &song()).unwrap().lines[0].text,
            "tags"
        );
        fs::remove_file(folder.0.join("track 7.LRC")).unwrap();
        write("First - Paper Boats.lrc", "[00:01.00]name");
        assert_eq!(
            from_folder(&folder.0, &song()).unwrap().lines[0].text,
            "name"
        );
        assert_eq!(from_folder(&folder.0.join("missing"), &song()), None);
    }

    #[test]
    fn a_choice_is_kept_whatever_length_the_player_gives() {
        let folder = Folder::new("chosen");
        let cache = Cache::new(folder.0.clone());
        assert_eq!(cache.chosen(&song()), None);
        let record = Record {
            synced_lyrics: Some("[00:01.00]rain".into()),
            ..Record::default()
        };
        cache.choose(&song(), Some(record.clone())).unwrap();
        let shorter = Song {
            duration: Some(174.0),
            ..song()
        };
        assert_eq!(cache.chosen(&shorter), Some(record));
        // It isn't an answer from the service.
        assert_eq!(cache.get(&song()), None);
        cache.choose(&song(), None).unwrap();
        assert_eq!(cache.chosen(&song()), None);
    }

    #[test]
    fn keeps_timed_lyrics_but_asks_again_about_the_rest() {
        let folder = Folder::new("cache");
        let cache = Cache::new(folder.0.clone());
        let later = unix_now() + ASK_AGAIN_AFTER.as_secs() + 1;
        assert_eq!(cache.get(&song()), None);

        cache.put(&song(), &Answer::NotFound).unwrap();
        assert_eq!(cache.get(&song()), Some(Answer::NotFound));
        assert_eq!(cache.get_at(&song(), later), None);
        // An answer from before the rules had a number.
        let saved = fs::read_to_string(cache.path(&song())).unwrap();
        let old = saved.replace("\"rules\":1,", "");
        assert_ne!(saved, old);
        fs::write(cache.path(&song()), old).unwrap();
        assert_eq!(cache.get(&song()), None);

        let synced = Answer::Synced(Box::default());
        cache.put(&song(), &synced).unwrap();
        assert_eq!(cache.get_at(&song(), later), Some(synced));

        let longer = Song {
            duration: Some(200.0),
            ..song()
        };
        assert_eq!(cache.get(&longer), None);
        fs::write(cache.path(&song()), "{broken").unwrap();
        assert_eq!(cache.get(&song()), None);
    }
}
