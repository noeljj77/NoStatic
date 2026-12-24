//! Timed lyrics: parsing, matching, finding and timing.

pub mod choose;
pub mod finder;
pub mod lrc;
pub mod lrclib;
pub mod lyricsfile;
pub mod matching;
pub mod searcher;
pub mod source;
pub mod store;
pub mod timing;
pub mod words;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    /// In time order. A line with no text marks a gap.
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// Seconds from the start of the song.
    pub start: f64,
    /// Only filled in when the file says.
    pub end: Option<f64>,
    pub text: String,
    /// Only filled in when the file has real word times.
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub start: f64,
    pub end: Option<f64>,
    pub text: String,
}

impl Lyrics {
    /// Puts lines in order. Two at one moment are usually a line and its
    /// translation, so they are joined into one.
    pub fn new(mut lines: Vec<Line>) -> Self {
        lines.sort_by(|a, b| a.start.total_cmp(&b.start));
        lines.dedup_by(|later, kept| {
            let together = later.start == kept.start;
            if together && kept.text.is_empty() {
                std::mem::swap(later, kept);
            } else if together && !later.text.is_empty() {
                kept.text.push('\n');
                kept.text.push_str(&later.text);
            }
            together
        });
        Self { lines }
    }
}
