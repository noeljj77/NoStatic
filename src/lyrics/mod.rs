//! Timed lyrics: parsing, matching, finding and timing.

pub mod choose;
pub mod finder;
pub mod lrc;
pub mod lrclib;
pub mod matching;
pub mod source;
pub mod store;

/// Lines stay up at most this long, so words leave during a long gap.
const LONGEST_LINE: f64 = 12.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    /// In time order. A line with no text marks a gap.
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// Seconds from the start of the song.
    pub start: f64,
    pub text: String,
    /// Only filled in when the file has real word times.
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub start: f64,
    pub text: String,
}

impl Lyrics {
    /// The line being sung at `position`, and how far through it is from 0 to 1.
    pub fn at(&self, position: f64) -> Option<(usize, f32)> {
        let index = self.lines.partition_point(|line| line.start <= position);
        let index = index.checked_sub(1)?;
        let line = &self.lines[index];
        let next = self.lines.get(index + 1).map(|line| line.start);
        let end = next.unwrap_or(f64::INFINITY).min(line.start + LONGEST_LINE);
        if line.text.is_empty() || position >= end {
            return None;
        }
        Some((index, ((position - line.start) / (end - line.start)) as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics() -> Lyrics {
        lrc::parse("[00:10.00]one\n[00:14.00]two\n[00:16.00]\n[01:00.00]three").unwrap()
    }

    #[test]
    fn finds_the_line_being_sung() {
        let lyrics = lyrics();
        assert_eq!(lyrics.at(9.9), None);
        assert_eq!(lyrics.at(10.0), Some((0, 0.0)));
        assert_eq!(lyrics.at(12.0), Some((0, 0.5)));
        assert_eq!(lyrics.at(14.0), Some((1, 0.0)));
    }

    #[test]
    fn shows_nothing_in_gaps_and_after_the_end() {
        let lyrics = lyrics();
        assert_eq!(lyrics.at(16.5), None);
        assert_eq!(lyrics.at(60.0), Some((3, 0.0)));
        assert_eq!(lyrics.at(75.0), None);
        assert_eq!(Lyrics::default().at(5.0), None);
    }
}
