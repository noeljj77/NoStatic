//! Finding the right entry for a song, and refusing the wrong ones.

use serde::{Deserialize, Serialize};

use super::matching::{Song, artists, cut_short, readings, same_artist, same_length, same_title};
use super::source::{Failure, Record, Source};
use super::{Lyrics, lrc, lyricsfile};

/// Timed lyrics can't carry on this long after the song ends.
const PAST_THE_END: f64 = 5.0;
/// Entries whose singing starts within this many seconds have the same timing.
const SAME_START: f64 = 0.5;
/// How many entries are enough to compare.
const FEW: usize = 3;
/// It takes this many times more entries to doubt one of the right length.
const OUTVOTED: usize = 3;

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
        let mut records = Vec::new();
        if song.duration.is_some() {
            records.extend(source.get(&song)?);
        }
        let known = !records.is_empty();
        // Entries often name only the first of several artists.
        let first = artists(&song.artist).into_iter().next();
        let first = first.filter(|first| !first.eq_ignore_ascii_case(&song.artist));
        let searches = [first.as_deref(), Some(&*song.artist), None];
        let skip = usize::from(first.is_none());
        for artist in searches.into_iter().skip(skip) {
            for record in source.search(&song.title, artist)? {
                if !records.contains(&record) {
                    records.push(record);
                }
            }
            // One entry can be wrong, or marked instrumental by mistake, so look
            // at a few before believing any of them.
            let enough = known || records.iter().filter(|r| synced(r).is_some()).count() >= FEW;
            let chosen = choose(&song, &records);
            if enough && matches!(chosen, Answer::Synced(_)) {
                return Ok(chosen);
            }
        }
        answer = better(answer, choose(&song, &records));
        if matches!(answer, Answer::Synced(_)) {
            return Ok(answer);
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
fn choose(song: &Song, records: &[Record]) -> Answer {
    let mut records: Vec<&Record> = records
        .iter()
        .filter(|record| {
            same_title(&record.track_name, &song.title)
                && same_artist(&record.artist_name, &song.artist)
        })
        .collect();
    if let Some(best) = best(&records, song.duration) {
        return Answer::Synced(Box::new(best.clone()));
    }
    if let Some(length) = song.duration {
        let could_be = |d| same_length(d, length) || cut_short(length, d);
        records.retain(|record| record.duration.is_some_and(could_be));
    } else if records.iter().any(|record| synced(record).is_some()) {
        // There are several versions, and no telling which one is playing.
        return Answer::NotFound;
    }
    if records.iter().any(|record| record.plain_lyrics.is_some()) {
        Answer::PlainOnly
    } else if records.iter().any(|record| record.instrumental) {
        Answer::Instrumental
    } else {
        Answer::NotFound
    }
}

/// The entry with the right times, if that is certain enough.
fn best<'a>(records: &[&'a Record], length: Option<f64>) -> Option<&'a Record> {
    let timed = records.iter().filter_map(|record| {
        let lyrics = synced(record)?;
        let first = lyrics
            .lines
            .iter()
            .find(|line| !line.text.trim().is_empty());
        Some((*record, first?.start))
    });
    let timed: Vec<(&Record, f64)> = timed.collect();
    let Some(length) = length else {
        // Without a length, only trust it if every version has the same one.
        let (first, _) = timed.first()?;
        let same = |(record, _): &(&Record, f64)| {
            let lengths = record.duration.zip(first.duration);
            lengths.is_some_and(|(a, b)| same_length(a, b))
        };
        let worded = timed.iter().find(|(record, _)| record.has_word_sync);
        let best = worded.map_or(*first, |(record, _)| *record);
        return timed.iter().all(same).then_some(best);
    };

    // The player may have left the end of the song out of its length.
    let exact = |record: &Record| record.duration.is_some_and(|d| same_length(d, length));
    let longer = |record: &Record| record.duration.is_some_and(|d| cut_short(length, d));
    let possible: Vec<_> = timed
        .into_iter()
        .filter(|(record, _)| exact(record) || longer(record))
        .collect();
    // Nearly every song has several entries. The ones with the right times all
    // start singing at the same moment.
    let alike = |to: f64| {
        let same = |(_, at): &&(&Record, f64)| (at - to).abs() <= SAME_START;
        possible.iter().filter(same).count()
    };
    let (_, usual) = possible.iter().max_by_key(|(_, at)| alike(*at))?;
    let agreed = alike(*usual);
    let is_usual = |at: f64| (at - usual).abs() <= SAME_START;
    // An entry of the right length only gives way to many that disagree.
    let odd = possible
        .iter()
        .filter(|(record, at)| exact(record) && !is_usual(*at))
        .count();
    let sure = agreed * 2 > possible.len() && (odd == 0 || agreed >= odd * OUTVOTED);

    let same_as = |record: &Record| {
        let lengths = possible.iter().filter_map(|(other, _)| other.duration);
        let own = record.duration.unwrap_or_default();
        lengths.filter(|other| same_length(*other, own)).count()
    };
    let distance = |record: &Record| (record.duration.unwrap_or_default() - length).abs();
    possible
        .iter()
        .filter(|(record, at)| if sure { is_usual(*at) } else { exact(record) })
        .map(|(record, _)| *record)
        .max_by(|a, b| {
            let words = a.has_word_sync.cmp(&b.has_word_sync);
            let right = exact(a).cmp(&exact(b));
            let closer = match exact(a) && exact(b) {
                true => distance(b).total_cmp(&distance(a)),
                false => same_as(a).cmp(&same_as(b)),
            };
            words.then(right).then(closer)
        })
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
                r.track_name.contains(title)
                    && artist
                        .is_none_or(|a| r.artist_name.to_lowercase().contains(&a.to_lowercase()))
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
    fn an_exact_match_takes_two_requests() {
        let mut fake = Fake {
            records: vec![record("Boats", "A", 180.0)],
            requests: 0,
        };
        let answer = find(&mut fake, &song("Boats", "A", Some(180.0))).unwrap();
        assert_eq!(found_length(answer), Some(180.0));
        assert_eq!(fake.requests, 2);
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

    fn starting_at(start: &str, duration: f64) -> Record {
        Record {
            synced_lyrics: Some(format!("[00:{start}]paper boats")),
            ..record("Boats", "A", duration)
        }
    }

    #[test]
    fn allows_for_a_player_that_blends_songs_together() {
        // The player says 204, but the song is 210 seconds long.
        let song = song("Boats", "A", Some(204.0));
        let right = || starting_at("05.35", 210.0);
        assert_eq!(found_length(ask(vec![right()], &song)), Some(210.0));

        // A longer version with a different start is outvoted.
        let video = starting_at("11.00", 214.0);
        let mixed = vec![video.clone(), right(), starting_at("05.60", 210.5)];
        let found = found_length(ask(mixed, &song)).unwrap();
        assert!((210.0..211.0).contains(&found));

        // With no majority there is no telling which one is right.
        assert_eq!(found_length(ask(vec![video, right()], &song)), None);
        // An entry of exactly the right length still comes first.
        let exact = vec![right(), starting_at("05.35", 204.0)];
        assert_eq!(found_length(ask(exact, &song)), Some(204.0));
        // Unless it stands alone against many others.
        let alone = starting_at("01.00", 204.0);
        let others = [209.5, 210.0, 210.5].map(|length| starting_at("05.35", length));
        let many = [vec![alone], others.to_vec()].concat();
        assert!(found_length(ask(many, &song)).unwrap() > 209.0);
        // A song is never shorter than the player says.
        assert_eq!(
            found_length(ask(vec![record("Boats", "A", 198.0)], &song)),
            None
        );
    }

    #[test]
    fn finds_an_entry_that_names_only_the_first_artist() {
        let mut fake = Fake {
            records: vec![record("Boats", "First", 181.0)],
            requests: 0,
        };
        let song = song("Boats", "First, Second", Some(180.0));
        assert_eq!(found_length(find(&mut fake, &song).unwrap()), Some(181.0));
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
