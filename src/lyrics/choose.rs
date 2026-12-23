//! Finding the right entry for a song, and refusing the wrong ones.

use serde::{Deserialize, Serialize};

use super::matching::{Song, readings, same_artist, same_length, same_title};
use super::source::{Failure, Record, Source};
use super::{Lyrics, lrc, lyricsfile};

/// Timed lyrics can't carry on this long after the song ends.
const PAST_THE_END: f64 = 5.0;

/// What is known about a song's lyrics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Synced(Box<Record>),
    /// There are words, but no times for them.
    PlainOnly,
    Instrumental,
    NotFound,
}

/// Asks the service for a song, trying each way of reading its title.
pub fn find(source: &mut dyn Source, song: &Song) -> Result<Answer, Failure> {
    let mut answer = Answer::NotFound;
    for song in readings(song) {
        if song.duration.is_some()
            && let Some(record) = source.get(&song)?
        {
            answer = better(answer, choose(&song, vec![record]));
        }
        // An entry without times, or marked instrumental, is sometimes wrong
        // about that, so look for a better one.
        for artist in [Some(&*song.artist), None] {
            if matches!(answer, Answer::Synced(_)) {
                return Ok(answer);
            }
            let records = source.search(&song.title, artist)?;
            answer = better(answer, choose(&song, records));
        }
    }
    Ok(answer)
}

fn better(a: Answer, b: Answer) -> Answer {
    let rank = |answer: &Answer| match answer {
        Answer::Synced(_) => 3,
        Answer::PlainOnly => 2,
        Answer::Instrumental => 1,
        Answer::NotFound => 0,
    };
    if rank(&b) > rank(&a) { b } else { a }
}

/// Picks the best entry that is certainly this song.
fn choose(song: &Song, records: Vec<Record>) -> Answer {
    let mut records: Vec<Record> = records
        .into_iter()
        .filter(|record| {
            same_title(&record.track_name, &song.title)
                && same_artist(&record.artist_name, &song.artist)
        })
        .collect();
    match song.duration {
        Some(length) => records.retain(|r| r.duration.is_some_and(|d| same_length(d, length))),
        None => {
            // Without a length, only trust it if every version has the same one.
            let timed = || records.iter().filter(|r| synced(r).is_some());
            let first = timed().next().and_then(|r| r.duration);
            let agree = |r: &Record| {
                r.duration
                    .zip(first)
                    .is_some_and(|(a, b)| same_length(a, b))
            };
            if !timed().all(agree) {
                return Answer::NotFound;
            }
        }
    }

    let distance = |r: &Record| match (r.duration, song.duration) {
        (Some(a), Some(b)) => (a - b).abs(),
        _ => 0.0,
    };
    let best = records
        .iter()
        .filter(|record| synced(record).is_some())
        .min_by(|a, b| {
            let words = b.has_word_sync.cmp(&a.has_word_sync);
            words.then(distance(a).total_cmp(&distance(b)))
        });
    if let Some(best) = best {
        Answer::Synced(Box::new(best.clone()))
    } else if records.iter().any(|record| record.plain_lyrics.is_some()) {
        Answer::PlainOnly
    } else if records.iter().any(|record| record.instrumental) {
        Answer::Instrumental
    } else {
        Answer::NotFound
    }
}

/// The timed lyrics in an entry, if they make sense for its length.
pub fn synced(record: &Record) -> Option<Lyrics> {
    let words = record.lyricsfile.as_deref().and_then(lyricsfile::parse);
    let lyrics = match (words, &record.synced_lyrics) {
        (Some(words), _) => words,
        (None, Some(lines)) => lrc::parse(lines)?,
        (None, None) => return None,
    };
    let last = lyrics.lines.last()?.start;
    let length = record.duration.unwrap_or(f64::INFINITY);
    (last <= length + PAST_THE_END).then_some(lyrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers searches from a list, the way the real service would.
    #[derive(Default)]
    struct Fake {
        records: Vec<Record>,
        requests: usize,
    }

    impl Source for Fake {
        fn get(&mut self, song: &Song) -> Result<Option<Record>, Failure> {
            self.requests += 1;
            let matches = |r: &&Record| {
                r.track_name == song.title
                    && r.artist_name == song.artist
                    && r.duration.unwrap() == song.duration.unwrap()
            };
            Ok(self.records.iter().find(matches).cloned())
        }

        fn search(&mut self, title: &str, artist: Option<&str>) -> Result<Vec<Record>, Failure> {
            self.requests += 1;
            let matches = |r: &&Record| {
                r.track_name.contains(title) && artist.is_none_or(|a| r.artist_name.contains(a))
            };
            Ok(self.records.iter().filter(matches).cloned().collect())
        }
    }

    fn record(title: &str, artist: &str, duration: f64) -> Record {
        Record {
            track_name: title.into(),
            artist_name: artist.into(),
            duration: Some(duration),
            synced_lyrics: Some("[00:01.00]paper boats".into()),
            plain_lyrics: Some("paper boats".into()),
            ..Record::default()
        }
    }

    fn song(title: &str, artist: &str, duration: Option<f64>) -> Song {
        Song {
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration,
        }
    }

    fn ask(records: Vec<Record>, song: &Song) -> Answer {
        let mut fake = Fake {
            records,
            requests: 0,
        };
        find(&mut fake, song).unwrap()
    }

    fn found_length(answer: Answer) -> Option<f64> {
        match answer {
            Answer::Synced(record) => record.duration,
            _ => None,
        }
    }

    #[test]
    fn an_exact_match_takes_one_request() {
        let mut fake = Fake {
            records: vec![record("Boats", "A", 180.0)],
            requests: 0,
        };
        let answer = find(&mut fake, &song("Boats", "A", Some(180.0))).unwrap();
        assert_eq!(found_length(answer), Some(180.0));
        assert_eq!(fake.requests, 1);
    }

    #[test]
    fn searches_with_a_cleaned_title() {
        let records = vec![record("Boats", "A", 181.0)];
        let answer = ask(records, &song("Boats (Official Video)", "A", Some(180.0)));
        assert_eq!(found_length(answer), Some(181.0));
    }

    #[test]
    fn refuses_a_cover_and_a_different_length() {
        for wrong in [
            record("Boats", "Tribute Band", 180.0),
            record("Boats", "A", 212.0),
            record("Boats (Live)", "A", 180.0),
        ] {
            let answer = ask(vec![wrong], &song("Boats", "A", Some(180.0)));
            assert_eq!(answer, Answer::NotFound);
        }
    }

    #[test]
    fn doubts_an_entry_marked_instrumental() {
        let mut instrumental = record("Boats", "A", 180.0);
        instrumental.instrumental = true;
        instrumental.synced_lyrics = None;
        instrumental.plain_lyrics = None;
        let song = song("Boats", "A", Some(180.0));
        let alone = ask(vec![instrumental.clone()], &song);
        assert_eq!(alone, Answer::Instrumental);
        let sung = record("Boats", "Singer & A", 181.0);
        assert_eq!(
            found_length(ask(vec![instrumental, sung], &song)),
            Some(181.0)
        );
    }

    #[test]
    fn says_when_there_are_only_plain_lyrics() {
        let mut plain = record("Boats", "A", 180.0);
        plain.synced_lyrics = None;
        let answer = ask(vec![plain], &song("Boats", "A", Some(180.0)));
        assert_eq!(answer, Answer::PlainOnly);
    }

    #[test]
    fn prefers_word_times_then_the_closest_length() {
        let mut worded = record("Boats", "A", 182.0);
        worded.has_word_sync = true;
        let records = vec![record("Boats", "A", 179.0), record("Boats", "A", 180.5)];
        let song = song("Boats", "A", Some(180.0));
        assert_eq!(found_length(ask(records.clone(), &song)), Some(180.5));
        let with_words = [records, vec![worded]].concat();
        assert_eq!(found_length(ask(with_words, &song)), Some(182.0));
    }

    #[test]
    fn without_a_length_every_version_must_agree() {
        let song = song("Boats", "A", None);
        let same = vec![record("Boats", "A", 180.0), record("Boats", "A", 181.0)];
        assert!(found_length(ask(same, &song)).is_some());
        let mixed = vec![record("Boats", "A", 180.0), record("Boats", "A", 140.0)];
        assert_eq!(ask(mixed, &song), Answer::NotFound);
    }

    #[test]
    fn refuses_times_that_run_past_the_end() {
        let mut wrong = record("Boats", "A", 180.0);
        wrong.synced_lyrics = Some("[00:01.00]a\n[05:00.00]b".into());
        let answer = ask(vec![wrong], &song("Boats", "A", Some(180.0)));
        assert_eq!(answer, Answer::PlainOnly);
    }
}
