//! Reading `.lrc` lyrics.

use super::{Line, Lyrics, Word};

/// Reads timed lyrics. Returns `None` if the text has no usable times in it.
pub fn parse(text: &str) -> Option<Lyrics> {
    let mut lines: Vec<Line> = Vec::new();
    let mut offset = 0.0;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = raw.trim();
        let mut starts = Vec::new();
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(time) = seconds(tag) {
                starts.push(time);
            } else if let Some((name, value)) = tag.split_once(':')
                && starts.is_empty()
            {
                if name.trim().eq_ignore_ascii_case("offset") {
                    // Milliseconds. Positive means the lyrics come sooner.
                    offset = value.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
                }
            } else {
                // Not a tag, so it belongs to the words, like "[Chorus]".
                break;
            }
            rest = after.trim_start();
        }
        let Some(first) = starts.first().copied() else {
            continue;
        };
        let (text, words) = split_words(rest, first);
        lines.extend(starts.into_iter().map(|start| {
            let shift = start - first;
            let words = words.iter().map(|word| Word {
                start: word.start + shift,
                text: word.text.clone(),
            });
            Line {
                start,
                text: text.clone(),
                words: words.collect(),
            }
        }));
    }
    if lines.iter().all(|line| line.text.is_empty()) {
        return None;
    }

    for line in &mut lines {
        line.start = (line.start - offset).max(0.0);
        for word in &mut line.words {
            word.start = (word.start - offset).max(0.0);
        }
    }
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Two lines at one moment are usually a line and its translation.
    lines.dedup_by(|later, kept| {
        let together = later.start == kept.start;
        if together && !later.text.is_empty() {
            if !kept.text.is_empty() {
                kept.text.push('\n');
            }
            kept.text.push_str(&later.text);
            kept.words.clear();
        }
        together
    });
    Some(Lyrics { lines })
}

/// Reads `mm:ss`, `mm:ss.xx` or `mm:ss:xx`.
fn seconds(tag: &str) -> Option<f64> {
    let (minutes, rest) = tag.trim().split_once(':')?;
    let rest = rest.replace(':', ".");
    let plain = |text: &str| text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if minutes.is_empty() || !plain(minutes) || !plain(&rest) {
        return None;
    }
    Some(minutes.parse::<u32>().ok()? as f64 * 60.0 + rest.parse::<f64>().ok()?)
}

/// Takes `<mm:ss.xx>` word times out of a line.
fn split_words(line: &str, line_start: f64) -> (String, Vec<Word>) {
    let mut text = String::new();
    let mut words: Vec<Word> = Vec::new();
    let mut start = line_start;
    let mut timed = false;
    let mut add = |piece: &str, start: f64| {
        text.push_str(piece);
        if !piece.trim().is_empty() {
            words.push(Word {
                start,
                text: piece.trim().to_string(),
            });
        }
    };
    let mut rest = line;
    let mut from = 0;
    while let Some(open) = rest[from..].find('<').map(|i| i + from) {
        let close = rest[open..].find('>').map(|i| i + open);
        let time = close.and_then(|close| seconds(&rest[open + 1..close]));
        let (Some(close), Some(time)) = (close, time) else {
            from = open + 1;
            continue;
        };
        add(&rest[..open], start);
        (start, timed) = (time, true);
        rest = &rest[close + 1..];
        from = 0;
    }
    add(rest, start);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (text, if timed { words } else { Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple(text: &str) -> Vec<(f64, String)> {
        let lines = parse(text).unwrap().lines.into_iter();
        lines.map(|line| (line.start, line.text)).collect()
    }

    #[test]
    fn reads_times_in_every_common_form() {
        let lines = simple("[00:01]a\n[00:02.5]b\n[00:03.25]c\n[01:04.125]d\n[00:05:50]e");
        let starts: Vec<f64> = lines.iter().map(|line| line.0).collect();
        assert_eq!(starts, [1.0, 2.5, 3.25, 5.5, 64.125]);
    }

    #[test]
    fn repeats_a_line_with_several_times() {
        let lines = simple("[00:30.00][00:10.00] paper boats\n[00:20.00]rain");
        assert_eq!(lines[0], (10.0, "paper boats".into()));
        assert_eq!(lines[1], (20.0, "rain".into()));
        assert_eq!(lines[2], (30.0, "paper boats".into()));
    }

    #[test]
    fn reads_word_times() {
        let lyrics = parse("[00:01.00]<00:01.00> slow <00:01.50>river <00:02.00>").unwrap();
        let line = &lyrics.lines[0];
        assert_eq!(line.text, "slow river");
        let words: Vec<_> = line.words.iter().map(|w| (w.start, &*w.text)).collect();
        assert_eq!(words, [(1.0, "slow"), (1.5, "river")]);
        assert!(
            parse("[00:01.00]slow river").unwrap().lines[0]
                .words
                .is_empty()
        );
    }

    #[test]
    fn moves_word_times_with_a_repeated_line() {
        let lyrics = parse("[00:01.00][00:11.00]<00:01.00>slow <00:01.50>river").unwrap();
        assert_eq!(lyrics.lines[1].words[1].start, 11.5);
    }

    #[test]
    fn applies_the_offset_tag() {
        assert_eq!(simple("[offset:+500]\n[00:10.00]a")[0].0, 9.5);
        assert_eq!(simple("[00:10.00]a\n[offset: -250 ]")[0].0, 10.25);
        assert_eq!(simple("[offset:lots]\n[00:10.00]a")[0].0, 10.0);
        assert_eq!(simple("[offset:5000]\n[00:01.00]a")[0].0, 0.0);
    }

    #[test]
    fn keeps_blank_lines_as_gaps() {
        let lines = simple("[ti:Test]\n\n[00:01.00]a\n[00:05.00]\n[00:09.00]b");
        assert_eq!(lines[1], (5.0, String::new()));
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn keeps_brackets_that_are_words() {
        assert_eq!(simple("[00:01.00][Chorus] hey <3")[0].1, "[Chorus] hey <3");
        assert_eq!(
            simple("[00:01.00][note: soft] hey")[0].1,
            "[note: soft] hey"
        );
    }

    #[test]
    fn joins_a_line_and_its_translation() {
        assert_eq!(simple("[00:01.00]മഴ\n[00:01.00]rain")[0].1, "മഴ\nrain");
    }

    #[test]
    fn survives_broken_files() {
        for broken in [
            "",
            "just words\nno times",
            "[ti:Only tags]",
            "[00:01.00]\n[00:02.00]",
            "[00:01.00",
            "[xx:yy]a",
            "[:]a",
            "[-1:00]a",
            "[99999999999:00]a",
            "[00:1.2.3]a",
            "[00:inf]a",
        ] {
            assert_eq!(parse(broken), None, "{broken:?}");
        }
        let lines = simple("\u{feff}[00:01.00]fine\r\n[oops\n]\n[00:02.00]<<00:03>also <fine");
        assert_eq!(lines[0].1, "fine");
        assert_eq!(lines.len(), 2);
    }
}
