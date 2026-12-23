//! Reading Lyricsfile, LRCLIB's own format, which can hold word times.
//!
//! See <https://github.com/tranxuanthang/lyricsfile>.

use serde::Deserialize;

use super::{Line, Lyrics, Word};

/// The only version there is so far. A later one could mean something else.
const VERSION: &str = "1.0";

#[derive(Deserialize)]
struct File {
    version: String,
    #[serde(default)]
    lines: Option<Vec<Timed>>,
}

/// A line, or a word in one.
#[derive(Deserialize)]
struct Timed {
    text: String,
    start_ms: u32,
    end_ms: Option<u32>,
    #[serde(default)]
    words: Option<Vec<Timed>>,
}

fn seconds(ms: u32) -> f64 {
    ms as f64 / 1000.0
}

/// Returns `None` unless the file has word times. Without them it says nothing
/// that the plain `.lrc` version doesn't.
pub fn parse(text: &str) -> Option<Lyrics> {
    let file: File = serde_saphyr::from_str(text).ok()?;
    let lines = file.lines.unwrap_or_default();
    let has_words = |line: &Timed| line.words.as_ref().is_some_and(|words| !words.is_empty());
    if file.version != VERSION || !lines.iter().any(has_words) {
        return None;
    }
    let word = |word: Timed| Word {
        start: seconds(word.start_ms),
        end: word.end_ms.map(seconds),
        text: word.text,
    };
    let line = |line: Timed| Line {
        start: seconds(line.start_ms),
        end: line.end_ms.map(seconds),
        text: line.text.split_whitespace().collect::<Vec<_>>().join(" "),
        words: line
            .words
            .unwrap_or_default()
            .into_iter()
            .map(word)
            .collect(),
    };
    Some(Lyrics::new(lines.into_iter().map(line).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str = "
version: '1.0'
metadata:
  title: Paper Boats
  artist: NoStatic Demo
lines:
  - text: slow river
    start_ms: 1000
    end_ms: 2500
    words:
      - text: 'slow '
        start_ms: 1000
        end_ms: 1400
      - text: 'river'
        start_ms: 1500
  - text: 'മഴ'
    start_ms: 4000
plain: |
  slow river
";

    #[test]
    fn reads_lines_and_words() {
        let lyrics = parse(WORDS).unwrap();
        assert_eq!(lyrics.lines.len(), 2);
        let line = &lyrics.lines[0];
        assert_eq!((line.start, line.end), (1.0, Some(2.5)));
        assert_eq!(line.words[0].end, Some(1.4));
        assert_eq!((line.words[1].start, line.words[1].end), (1.5, None));
        assert_eq!(lyrics.lines[1].text, "മഴ");
    }

    #[test]
    fn refuses_what_it_cannot_use() {
        let no_words = "version: '1.0'\nlines:\n  - text: a\n    start_ms: 0\n";
        for text in [
            "",
            "just words",
            "version: '1.0'\nplain: a",
            no_words,
            &WORDS.replace("'1.0'", "'2.0'"),
            &WORDS.replace("1500", "-1500"),
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }
}
