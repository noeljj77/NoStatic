//! Deciding whether lyrics belong to the song that is playing.
//!
//! Wrong lyrics are worse than none, so anything doubtful is refused.

use unicode_normalization::UnicodeNormalization;

/// How far apart two lengths can be and still be the same recording.
pub const SECONDS_APART: f64 = 2.0;
/// Players that blend songs together can say that a song ends where the blend
/// starts. This is the longest blend, in seconds.
const LONGEST_BLEND: f64 = 12.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// In seconds, when the player reports it.
    pub duration: Option<f64>,
}

/// Bracketed or trailing notes with one of these words don't change the song.
const NOTES: [&str; 21] = [
    "feat",
    "ft",
    "featuring",
    "with",
    "prod",
    "from",
    "official",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "lyrical",
    "visualizer",
    "visualiser",
    "remaster",
    "remastered",
    "explicit",
    "hd",
    "hq",
    "4k",
    "mv",
];
/// These mean a different recording, whatever else the note says.
const VERSIONS: [&str; 14] = [
    "live",
    "remix",
    "mix",
    "acoustic",
    "cover",
    "karaoke",
    "instrumental",
    "slowed",
    "sped",
    "reverb",
    "demo",
    "edit",
    "reprise",
    "unplugged",
];

/// Removes notes such as "(feat. …)", "- Remastered 2011" and "[Official Video]".
pub fn clean_title(title: &str) -> String {
    let mut clean = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let closer = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(close) = rest[open..].find(closer).map(|i| i + open) else {
            break;
        };
        clean.push_str(&rest[..open]);
        if !is_note(&rest[open + 1..close]) {
            clean.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    clean.push_str(rest);

    for separator in [" - ", " | "] {
        while let Some((before, note)) = clean.rsplit_once(separator)
            && is_note(note)
        {
            clean = before.to_string();
        }
    }
    let lower = clean.to_ascii_lowercase();
    for marker in [" feat. ", " feat ", " ft. ", " ft ", " featuring "] {
        if let Some(at) = lower.find(marker) {
            clean.truncate(at);
            break;
        }
    }
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        title.trim().to_string()
    } else {
        clean
    }
}

fn is_note(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words = || lower.split(|c: char| !c.is_alphanumeric());
    words().any(|word| NOTES.contains(&word)) && !words().any(|word| VERSIONS.contains(&word))
}

/// Letters and digits only, without case or Latin accents. Vowel signs in Indian
/// scripts are kept, because without them the words change.
fn key(text: &str) -> String {
    text.nfkd()
        .filter(|c| match *c {
            '\u{300}'..='\u{36f}' | '\u{2000}'..='\u{206f}' => false,
            c if c.is_ascii() => c.is_ascii_alphanumeric(),
            c => !c.is_whitespace(),
        })
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn same_title(a: &str, b: &str) -> bool {
    let (a, b) = (key(&clean_title(a)), key(&clean_title(b)));
    !a.is_empty() && a == b
}

/// The artist without the extras some players add to channel names.
pub fn clean_artist(artist: &str) -> &str {
    // Some players put "Artist — Album" here.
    let artist = artist.split(" — ").next().unwrap_or(artist).trim();
    let artist = artist.strip_suffix(" - Topic").unwrap_or(artist);
    artist.strip_suffix("VEVO").unwrap_or(artist).trim()
}

/// Each artist in a list such as "A, B & C feat. D".
pub fn artists(list: &str) -> Vec<String> {
    let mut list = format!(" {} ", clean_artist(list)).to_lowercase();
    for word in [
        "feat.",
        "feat",
        "ft.",
        "ft",
        "featuring",
        "with",
        "and",
        "x",
    ] {
        list = list.replace(&format!(" {word} "), ",");
    }
    let names = list.split([',', '&', ';', '/', '،', '•']);
    names
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

/// True when the two lists are the same or have an artist in common.
pub fn same_artist(a: &str, b: &str) -> bool {
    let (whole_a, whole_b) = (key(clean_artist(a)), key(clean_artist(b)));
    if !whole_a.is_empty() && whole_a == whole_b {
        return true;
    }
    let keys = |list| {
        artists(list)
            .iter()
            .map(|name| key(name))
            .collect::<Vec<_>>()
    };
    let (a, b) = (keys(a), keys(b));
    a.iter().any(|name| !name.is_empty() && b.contains(name))
}

pub fn same_length(a: f64, b: f64) -> bool {
    (a - b).abs() <= SECONDS_APART
}

/// True when `said` could be `whole` without the part that is blended into the
/// next song.
pub fn cut_short(said: f64, whole: f64) -> bool {
    let missing = whole - said;
    missing > SECONDS_APART && missing <= LONGEST_BLEND + SECONDS_APART
}

/// Other ways to read a song, for players that put "Artist - Title" in the title.
pub fn readings(song: &Song) -> Vec<Song> {
    let reading = |title: &str, artist: &str| Song {
        title: clean_title(title),
        artist: clean_artist(artist).to_string(),
        ..song.clone()
    };
    let mut readings = vec![reading(&song.title, &song.artist)];
    if let Some((artist, title)) = clean_title(&song.title).split_once(" - ") {
        let split = reading(title, artist);
        if same_artist(artist, &song.artist) {
            readings.insert(0, split);
        } else {
            readings.push(split);
        }
    }
    readings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_notes_from_titles() {
        for (title, clean) in [
            ("Paper Boats", "Paper Boats"),
            ("Paper Boats - Remastered 2011", "Paper Boats"),
            ("Paper Boats - 2011 Remaster", "Paper Boats"),
            ("Paper Boats (feat. Someone Else)", "Paper Boats"),
            ("Paper Boats ft. Someone", "Paper Boats"),
            ("Paper Boats (Official Video) [HD]", "Paper Boats"),
            (
                "Paper Boats [Official Lyric Video] (feat. A)",
                "Paper Boats",
            ),
            ("Paper Boats (From \"A Film\")", "Paper Boats"),
            ("Paper Boats | Official Video", "Paper Boats"),
            ("Paper (Boats)", "Paper (Boats)"),
            ("Paper - Boats", "Paper - Boats"),
            ("(Official Video)", "(Official Video)"),
            ("Paper Boats (unclosed", "Paper Boats (unclosed"),
        ] {
            assert_eq!(clean_title(title), clean);
        }
    }

    #[test]
    fn keeps_notes_that_mean_another_recording() {
        for title in [
            "Paper Boats (Live)",
            "Paper Boats - Acoustic",
            "Paper Boats (Official Remix)",
            "Paper Boats (Slowed + Reverb)",
            "Paper Boats - Instrumental",
        ] {
            assert!(!same_title(title, "Paper Boats"), "{title}");
        }
    }

    #[test]
    fn compares_titles_fairly() {
        assert!(same_title("Café del Mar", "CAFE DEL MAR"));
        assert!(same_title("Don’t Stop", "Don't stop"));
        assert!(!same_title("", ""));
        assert!(!same_title("Rain", "Rainy"));
        // These differ only in a vowel sign.
        assert!(!same_title("മഴ", "മാഴ"));
        assert!(same_title("മഴ", "മഴ (Official Video)"));
    }

    #[test]
    fn compares_artists_fairly() {
        assert!(same_artist("First, Second", "First"));
        assert!(same_artist("First & Second", "second feat. Third"));
        assert!(same_artist("Comma, the Name", "comma the name"));
        assert!(same_artist("First - Topic", "First"));
        assert!(same_artist("FirstVEVO", "First"));
        assert!(same_artist("First — An Album", "First"));
        assert!(!same_artist("First", "Tribute Band"));
        assert!(!same_artist("", ""));
        assert!(!same_artist("Alexander", "Alex"));
    }

    #[test]
    fn reads_an_artist_out_of_the_title() {
        let song = |title: &str, artist: &str| Song {
            title: title.into(),
            artist: artist.into(),
            ..Song::default()
        };
        let first = &readings(&song("First - Paper Boats (Official Video)", "FirstVEVO"))[0];
        assert_eq!((&*first.title, &*first.artist), ("Paper Boats", "First"));
        let all = readings(&song("First - Paper Boats", "Some Label"));
        assert_eq!(all.len(), 2);
        assert_eq!((&*all[1].title, &*all[1].artist), ("Paper Boats", "First"));
    }
}
