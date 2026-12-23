//! When every line and word is sung, worked out once for each song.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::words::{self, syllables};
use super::{Line, Lyrics, Word};

/// Lines come in slightly early, so they can be read as they are sung.
pub const LEAD: f64 = 0.15;
/// Lines stay up at most this long, so words leave during a long gap.
const LONGEST_LINE: f64 = 12.0;
/// How long a line stays after it has probably been sung.
const LINGER: f64 = 3.0;
/// The slowest a line is likely to be sung, in seconds for each syllable.
const SLOWEST: f64 = 0.5;
/// How much of the time until the next line is singing, when that is a guess.
const SUNG_SHARE: f64 = 0.9;

/// One word, and when it is sung.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedWord {
    /// Where it is in the line's text.
    pub place: Range<usize>,
    pub start: f64,
    pub end: f64,
}

/// A line with everything needed to perform it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub text: String,
    /// More text at the same moment, usually a translation.
    pub under: Option<String>,
    pub words: Vec<TimedWord>,
    /// True if the word times are real. Otherwise they are only a guess, and
    /// must not be shown as if they were exact.
    pub exact: bool,
    pub start: f64,
    /// When it has to leave.
    pub end: f64,
    /// Which line of the song this is, not counting gaps.
    pub number: usize,
    /// The same for every line with the same words, so they can look the same.
    pub look: u64,
    /// How many times this line has already been sung.
    pub returns: u32,
}

impl Cue {
    /// The song position where the line starts to appear.
    pub fn enters(&self) -> f64 {
        self.start - LEAD
    }

    /// The song position where the line starts to leave.
    pub fn leaves(&self) -> f64 {
        self.end - LEAD
    }

    pub fn word(&self, word: &TimedWord) -> &str {
        &self.text[word.place.clone()]
    }
}

/// All the lines of a song, in order, without the gaps.
pub type Script = Vec<Arc<Cue>>;

/// The line that should be on screen at `position`, if any, and the one after.
pub fn at(script: &Script, position: f64) -> (Option<&Arc<Cue>>, Option<&Arc<Cue>>) {
    let next = script.partition_point(|cue| cue.enters() <= position);
    let current = next.checked_sub(1).and_then(|index| script.get(index));
    let current = current.filter(|cue| position < cue.leaves());
    (current, script.get(next))
}

pub fn script(lyrics: &Lyrics) -> Script {
    let mut sung: HashMap<u64, u32> = HashMap::new();
    let mut script = Script::new();
    for (index, line) in lyrics.lines.iter().enumerate() {
        if line.text.trim().is_empty() {
            continue;
        }
        let next = lyrics.lines.get(index + 1).map(|next| next.start);
        let look = look(&line.text);
        let returns = sung.entry(look).or_default();
        let mut cue = cue(line, next.unwrap_or(f64::INFINITY));
        (cue.look, cue.returns, cue.number) = (look, *returns, script.len());
        *returns += 1;
        script.push(Arc::new(cue));
    }
    script
}

fn cue(line: &Line, next: f64) -> Cue {
    let (text, under) = match line.text.split_once('\n') {
        Some((text, under)) => (text, Some(under.to_string())),
        None => (&*line.text, None),
    };
    let places = words::words(text);
    let real = real_times(line, text, &places, next);
    let exact = real.is_some();
    let words = real.unwrap_or_else(|| guess_times(line.start, text, &places, next));
    let sung = words.last().map_or(line.start, |word| word.end);
    let end = next
        .min(line.start + LONGEST_LINE.max(sung + 0.5 - line.start))
        .min(line.end.unwrap_or(0.0).max(sung) + LINGER);
    Cue {
        text: text.to_string(),
        under,
        words,
        exact,
        start: line.start,
        end,
        number: 0,
        look: 0,
        returns: 0,
    }
}

/// Spreads the words over the line by how long they take to sing.
fn guess_times(start: f64, text: &str, places: &[Range<usize>], next: f64) -> Vec<TimedWord> {
    let lengths: Vec<f64> = places
        .iter()
        .map(|place| syllables(&text[place.clone()]) as f64)
        .collect();
    let total: f64 = lengths.iter().sum();
    let length = ((next - start) * SUNG_SHARE).min(total * SLOWEST);
    let pace = length / total.max(f64::EPSILON);
    let mut at = start;
    let time = |(place, length): (&Range<usize>, f64)| {
        let start = at;
        at += length * pace;
        TimedWord {
            place: place.clone(),
            start,
            end: at,
        }
    };
    places.iter().zip(lengths).map(time).collect()
}

/// Matches real times to our words. The timed pieces can be words, parts of
/// words, or several words, so they are matched letter by letter. `None` if
/// there are no times or they don't fit the text.
fn real_times(
    line: &Line,
    text: &str,
    places: &[Range<usize>],
    next: f64,
) -> Option<Vec<TimedWord>> {
    let letters = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let mut pieces: Vec<(Range<usize>, f64, f64)> = Vec::new();
    let mut at = 0;
    for (index, word) in line.words.iter().enumerate() {
        let count = letters(&word.text);
        let after = line.words.get(index + 1).map(|next| next.start);
        let end = word_end(word, after, next);
        if count > 0 {
            pieces.push((at..at + count, word.start, end));
            at += count;
        }
    }
    let spoken = |text: &str| text.split_whitespace().collect::<String>();
    let timed: String = line.words.iter().map(|word| spoken(&word.text)).collect();
    if pieces.is_empty() || timed != spoken(text) {
        return None;
    }

    // The moment the singing reaches a letter, or leaves it.
    let moment = |letter: usize, leaving: bool| {
        let inside = |(range, _, _): &&(Range<usize>, f64, f64)| match leaving {
            true => range.start < letter && letter <= range.end,
            false => range.contains(&letter),
        };
        let (range, start, end) = pieces.iter().find(inside)?;
        let share = (letter - range.start) as f64 / range.len() as f64;
        Some(start + (end - start) * share)
    };
    let mut from = 0;
    let mut words = Vec::with_capacity(places.len());
    for place in places {
        let to = from + letters(&text[place.clone()]);
        let start = moment(from, false)?;
        words.push(TimedWord {
            place: place.clone(),
            start,
            end: moment(to, true)?.max(start),
        });
        from = to;
    }
    Some(words)
}

/// When a timed piece stops, if the file doesn't say.
fn word_end(word: &Word, after: Option<f64>, next_line: f64) -> f64 {
    let longest = word.start + syllables(&word.text) as f64 * SLOWEST;
    let end = word.end.or(after).unwrap_or(longest.min(next_line));
    end.max(word.start)
}

/// A number for the words of a line, ignoring case and punctuation (FNV-1a).
fn look(text: &str) -> u64 {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    let bytes = letters.flat_map(char::to_lowercase).map(u32::from);
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, letter| {
        (hash ^ letter as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::lrc;

    fn read(text: &str) -> Script {
        script(&lrc::parse(text).unwrap())
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn spreads_words_by_length_when_there_are_no_times() {
        let script = read("[00:10.00]we remember everything\n[00:12.00]a");
        let cue = &script[0];
        assert!(!cue.exact);
        let long = |index: usize| cue.words[index].end - cue.words[index].start;
        assert_eq!(cue.words[0].start, 10.0);
        assert!(long(0) < long(1) && long(1) < long(2));
        assert!(near(cue.words[2].end, 10.0 + 2.0 * SUNG_SHARE));
        assert!(near(cue.words[1].start, cue.words[0].end));
    }

    #[test]
    fn a_short_line_is_not_stretched_over_a_long_gap() {
        let script = read("[00:10.00]paper boats\n[00:40.00]rain");
        let cue = &script[0];
        assert!(cue.words[1].end < 13.0);
        assert!(cue.end < 16.0 && cue.end > cue.words[1].end);
        // The last line has nothing after it, and still leaves.
        assert!(script[1].end < 45.0);
    }

    #[test]
    fn uses_real_word_times() {
        let script = read("[00:01.00]<00:01.20>slow <00:01.50>river <00:02.80>\n[00:09.00]a");
        let cue = &script[0];
        assert!(cue.exact);
        assert_eq!((cue.words[0].start, cue.words[0].end), (1.2, 1.5));
        assert_eq!((cue.words[1].start, cue.words[1].end), (1.5, 2.8));
    }

    #[test]
    fn joins_timed_syllables_and_splits_timed_phrases() {
        let piece = |start, end, text: &str| Word {
            start,
            end: Some(end),
            text: text.into(),
        };
        let line = Line {
            start: 1.0,
            text: "remember the rain".into(),
            words: vec![
                piece(1.0, 1.2, "re"),
                piece(1.2, 1.4, "mem"),
                piece(1.4, 1.8, "ber "),
                piece(2.0, 2.7, "the rain"),
            ],
            ..Line::default()
        };
        let cue = cue(&line, 5.0);
        assert!(cue.exact);
        let times: Vec<_> = cue
            .words
            .iter()
            .map(|word| (word.start, word.end))
            .collect();
        assert!(near(times[0].0, 1.0) && near(times[0].1, 1.8));
        assert!(near(times[1].0, 2.0) && near(times[1].1, 2.3));
        assert!(near(times[2].0, 2.3) && near(times[2].1, 2.7));
    }

    #[test]
    fn guesses_when_word_times_belong_to_other_words() {
        let mut line = Line {
            start: 1.0,
            text: "slow river".into(),
            ..Line::default()
        };
        line.words.push(Word {
            start: 1.0,
            end: None,
            text: "fast".into(),
        });
        assert!(!cue(&line, 5.0).exact);
    }

    #[test]
    fn notices_when_a_line_comes_back() {
        let script = read(
            "[00:01.00]Let it rain!\n[00:04.00]we wait\n[00:07.00]let it rain\n[00:10.00]Let it rain",
        );
        let returns: Vec<u32> = script.iter().map(|cue| cue.returns).collect();
        assert_eq!(returns, [0, 0, 1, 2]);
        assert_eq!(script[0].look, script[3].look);
        assert_ne!(script[0].look, script[1].look);
    }

    #[test]
    fn finds_the_line_for_a_moment() {
        let script = read("[00:10.00]one\n[00:14.00]two\n[00:15.00]\n[01:00.00]three");
        let number = |position| {
            let (current, next) = at(&script, position);
            (current.map(|cue| cue.number), next.map(|cue| cue.number))
        };
        assert_eq!(number(9.8), (None, Some(0)));
        assert_eq!(number(9.9), (Some(0), Some(1)));
        assert_eq!(number(13.9), (Some(1), Some(2)));
        assert_eq!(number(15.0), (None, Some(2)));
        assert_eq!(number(60.0), (Some(2), None));
        assert_eq!(number(90.0), (None, None));
    }

    #[test]
    fn keeps_a_translation_apart() {
        let script = read("[00:01.00]മഴ\n[00:01.00]rain");
        assert_eq!(script[0].text, "മഴ");
        assert_eq!(script[0].under.as_deref(), Some("rain"));
        assert_eq!(script[0].words.len(), 1);
    }
}
