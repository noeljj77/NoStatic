//! Looks for lyrics with the words the user types.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use super::choose::synced;
use super::matching::same_length;
use super::source::{Record, Source};

/// As many as fit on the screen.
pub const MOST: usize = 8;

/// `None` when the service can't be reached.
pub type Found = Option<Vec<Record>>;

pub struct Searcher {
    source: Arc<Mutex<Box<dyn Source>>>,
    /// Goes up with every search, so late answers to old ones are left out.
    number: u64,
    answers: Sender<(u64, Found)>,
    found: Receiver<(u64, Found)>,
}

impl Searcher {
    pub fn new(source: Box<dyn Source>) -> Self {
        let (answers, found) = channel();
        Self {
            source: Arc::new(Mutex::new(source)),
            number: 0,
            answers,
            found,
        }
    }

    /// Starts looking. `length` is the song's, in seconds.
    pub fn search(&mut self, words: &str, length: Option<f64>) {
        self.number += 1;
        let (number, answers) = (self.number, self.answers.clone());
        let (source, words) = (self.source.clone(), words.to_string());
        let look = move || {
            let mut source = source.lock().unwrap_or_else(PoisonError::into_inner);
            let found = match source.any(&words) {
                Ok(records) => Some(sort(records, length)),
                Err(failure) => {
                    eprintln!("Can't search for lyrics: {}", failure.reason);
                    None
                }
            };
            let _ = answers.send((number, found));
        };
        let thread = thread::Builder::new().name("search".into()).spawn(look);
        if thread.is_err() {
            let _ = self.answers.send((self.number, None));
        }
    }

    /// The answer to the last search, once. Never blocks.
    pub fn next(&self) -> Option<Found> {
        let mut answers = self.found.try_iter();
        answers.find_map(|(number, found)| (number == self.number).then_some(found))
    }
}

/// Entries with timing, the ones as long as the song first.
fn sort(records: Vec<Record>, length: Option<f64>) -> Vec<Record> {
    let mut timed: Vec<Record> = Vec::new();
    for record in records {
        if synced(&record).is_some() && !timed.contains(&record) {
            timed.push(record);
        }
    }
    let other_length = |record: &Record| {
        let lengths = record.duration.zip(length);
        !lengths.is_some_and(|(a, b)| same_length(a, b))
    };
    timed.sort_by_key(other_length);
    timed.truncate(MOST);
    timed
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::lyrics::matching::Song;
    use crate::lyrics::source::Failure;

    struct Fake;

    impl Source for Fake {
        fn get(&mut self, _: &Song) -> Result<Option<Record>, Failure> {
            Ok(None)
        }

        fn search(&mut self, words: &str, _: Option<&str>) -> Result<Vec<Record>, Failure> {
            if words == "fail" {
                return Err(Failure {
                    reason: "test".into(),
                    retry_after: None,
                });
            }
            let record = |seconds, lyrics: Option<&str>| Record {
                track_name: words.into(),
                duration: Some(seconds),
                synced_lyrics: lyrics.map(Into::into),
                ..Record::default()
            };
            let timed = Some("[00:01.00]rain");
            Ok(vec![
                record(300.0, timed),
                record(180.0, None),
                record(180.0, timed),
                record(180.0, timed),
            ])
        }
    }

    fn wait(searcher: &Searcher) -> Found {
        let answer = searcher.found.recv_timeout(Duration::from_secs(10));
        answer.unwrap().1
    }

    #[test]
    fn puts_the_right_length_first_and_leaves_out_what_has_no_timing() {
        let mut searcher = Searcher::new(Box::new(Fake));
        searcher.search("rain", Some(181.0));
        let lengths: Vec<_> = wait(&searcher)
            .unwrap()
            .iter()
            .map(|r| r.duration)
            .collect();
        assert_eq!(lengths, [Some(180.0), Some(300.0)]);
        searcher.search("fail", None);
        assert_eq!(wait(&searcher), None);
    }

    #[test]
    fn answers_to_older_searches_are_left_out() {
        let mut searcher = Searcher::new(Box::new(Fake));
        searcher.number = 2;
        searcher.answers.send((1, None)).unwrap();
        assert_eq!(searcher.next(), None);
        searcher.answers.send((2, Some(Vec::new()))).unwrap();
        assert_eq!(searcher.next(), Some(Some(Vec::new())));
        assert_eq!(searcher.next(), None);
    }
}
