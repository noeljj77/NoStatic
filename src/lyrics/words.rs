//! Splitting lines into words that can move on their own.
//!
//! Letters are never split below a grapheme cluster, because that breaks the
//! scripts of India apart, and words are never split at all.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// A single unspaced piece of Japanese or Chinese is cut before it gets longer.
const LONGEST_UNSPACED: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Space,
    Hiragana,
    Katakana,
    Han,
    Opening,
    Closing,
    Other,
}

fn kind(cluster: &str) -> Kind {
    let Some(first) = cluster.chars().next() else {
        return Kind::Space;
    };
    match first {
        c if c.is_whitespace() => Kind::Space,
        '\u{3041}'..='\u{309f}' => Kind::Hiragana,
        '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' => {
            Kind::Katakana
        }
        '々' | '〆' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' => Kind::Han,
        '\u{20000}'..='\u{3ffff}' => Kind::Han,
        '「' | '『' | '（' | '【' | '〈' | '《' | '〔' => Kind::Opening,
        '」' | '』' | '）' | '】' | '〉' | '》' | '〕' => Kind::Closing,
        '、' | '。' | '，' | '．' | '！' | '？' | '…' | '〜' | '・' => Kind::Closing,
        _ => Kind::Other,
    }
}

/// The letters of `text` as people see them.
pub fn clusters(text: &str) -> impl Iterator<Item = &str> {
    text.graphemes(true)
}

/// Where each word is. Punctuation stays with its word. Japanese and Chinese
/// have no spaces, so they are cut where the kind of letter changes, which is
/// usually where a word starts.
pub fn words(text: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut before = Kind::Space;
    let mut length = 0;
    let mut last = "";
    for (at, cluster) in text.grapheme_indices(true) {
        let now = kind(cluster);
        let end = at + cluster.len();
        let starts = match (before, now) {
            (_, Kind::Space) => false,
            (Kind::Space, _) => true,
            (Kind::Opening, _) | (_, Kind::Closing) => false,
            (_, Kind::Opening) | (Kind::Closing, _) => true,
            (Kind::Other, Kind::Other) => false,
            (Kind::Hiragana, Kind::Hiragana) => last == "を" || length >= LONGEST_UNSPACED,
            (Kind::Han, Kind::Hiragana) | (Kind::Katakana, Kind::Hiragana) => false,
            (a, b) => a != b || length >= LONGEST_UNSPACED,
        };
        match words.last_mut() {
            _ if starts => {
                words.push(at..end);
                length = 1;
            }
            Some(word) if now != Kind::Space => {
                word.end = end;
                length += 1;
            }
            _ => {}
        }
        before = now;
        last = cluster;
    }
    words
}

/// Roughly how many syllables it takes to sing `word`.
pub fn syllables(word: &str) -> f32 {
    let each = |cluster: &str| match kind(cluster) {
        Kind::Han => 1.8,
        Kind::Hiragana | Kind::Katakana => 1.0,
        Kind::Other => match cluster.chars().next() {
            Some('\u{ac00}'..='\u{d7a3}') => 1.0,
            // The scripts of India write about one syllable per cluster.
            Some('\u{0900}'..='\u{0dff}') => 0.9,
            Some(c) if is_rtl(c) => 0.5,
            Some(c) if c.is_alphanumeric() => 0.36,
            _ => 0.0,
        },
        _ => 0.0,
    };
    clusters(word).map(each).sum::<f32>().max(0.5)
}

fn is_rtl(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

/// The direction of the first letter that has one. `None` for bare numbers and
/// punctuation.
pub fn right_to_left(text: &str) -> Option<bool> {
    text.chars().find(|c| c.is_alphabetic()).map(is_rtl)
}

/// Cuts a line into phrases of at most `most` words, given as ranges of word
/// numbers. It cuts after punctuation where it can, and avoids leaving a small
/// word like "the" hanging at the end of a phrase.
pub fn phrases(words: &[&str], most: usize) -> Vec<Range<usize>> {
    let count = words.len();
    let most = most.max(1);
    if count == 0 {
        return Vec::new();
    }
    let pieces = count.div_ceil(most);
    let ideal = count as f32 / pieces as f32;
    // The cheapest way to have cut everything before each word.
    let mut best = vec![(0.0f32, 0usize); count + 1];
    for end in 1..=count {
        best[end] = (f32::INFINITY, end - 1);
        for start in end.saturating_sub(most)..end {
            let uneven = (end - start) as f32 - ideal;
            let cost = best[start].0 + 0.2 * uneven * uneven + cut_cost(words, end);
            if cost < best[end].0 {
                best[end] = (cost, start);
            }
        }
    }
    let mut phrases = Vec::new();
    let mut end = count;
    while end > 0 {
        let start = best[end].1;
        phrases.push(start..end);
        end = start;
    }
    phrases.reverse();
    phrases
}

/// English words that belong with what comes after them.
const LEADING: [&str; 22] = [
    "a", "an", "the", "my", "your", "his", "her", "our", "their", "its", "this", "that", "i",
    "i'm", "we", "you", "he", "she", "they", "it", "is", "no",
];
/// English words that start a new part of a sentence.
const JOINING: [&str; 22] = [
    "and", "but", "or", "so", "to", "of", "in", "on", "at", "by", "for", "from", "with", "into",
    "like", "when", "while", "where", "if", "until", "through", "over",
];

/// Whether a word only holds the others together.
pub fn is_small(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let mut small = LEADING.iter().chain(&JOINING);
    small.any(|small| small.eq_ignore_ascii_case(word))
}

/// How bad it is to cut a line before word number `at`.
pub fn cut_cost(words: &[&str], at: usize) -> f32 {
    if at == 0 || at >= words.len() {
        return 0.0;
    }
    let before = words[at - 1];
    let pause = [
        ',', ';', ':', '.', '!', '?', '…', '—', '،', '؟', '।', '、', '。',
    ];
    if before
        .trim_end_matches(['"', '”', '’', ')'])
        .ends_with(pause)
    {
        return 0.0;
    }
    let is_one_of = |list: &[&str], word: &str| list.iter().any(|w| w.eq_ignore_ascii_case(word));
    if is_one_of(&LEADING, before) || is_one_of(&JOINING, before) {
        4.0
    } else if is_one_of(&JOINING, words[at]) {
        0.4
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(text: &str) -> Vec<&str> {
        words(text).into_iter().map(|range| &text[range]).collect()
    }

    fn letters(text: &str) -> Vec<&str> {
        clusters(text).collect()
    }

    #[test]
    fn keeps_malayalam_letters_whole() {
        assert_eq!(letters("പെയ്യു"), ["പെ", "യ്യു"]);
        assert_eq!(letters("മഴ"), ["മ", "ഴ"]);
        assert_eq!(split("മഴ പെയ്യുമ്പോൾ വീട്"), ["മഴ", "പെയ്യുമ്പോൾ", "വീട്"]);
    }

    #[test]
    fn keeps_hindi_letters_whole() {
        assert_eq!(letters("बारिश"), ["बा", "रि", "श"]);
        assert_eq!(letters("क्षमा"), ["क्ष", "मा"]);
        assert_eq!(split("बारिश में घर।"), ["बारिश", "में", "घर।"]);
    }

    #[test]
    fn keeps_tamil_letters_whole() {
        assert_eq!(letters("வீடு"), ["வீ", "டு"]);
        assert_eq!(letters("மழையின்"), ["ம", "ழை", "யி", "ன்"]);
        assert_eq!(split("வீடு பாடுகிறது"), ["வீடு", "பாடுகிறது"]);
    }

    #[test]
    fn keeps_arabic_words_whole() {
        assert_eq!(split("تحت المطر، أغنية"), ["تحت", "المطر،", "أغنية"]);
        // A vowel mark belongs to its letter.
        assert_eq!(letters("بَيت").len(), 3);
        assert_eq!(right_to_left("«تحت المطر»"), Some(true));
        assert_eq!(right_to_left("12 rain"), Some(false));
        assert_eq!(right_to_left("12!"), None);
    }

    #[test]
    fn splits_korean_at_spaces() {
        assert_eq!(split("비가 오면 집은"), ["비가", "오면", "집은"]);
        assert_eq!(letters("비가"), ["비", "가"]);
        // The same letter written as separate parts is still one letter.
        assert_eq!(
            letters("\u{1112}\u{1161}\u{11ab}"),
            ["\u{1112}\u{1161}\u{11ab}"]
        );
    }

    #[test]
    fn keeps_emoji_whole() {
        for emoji in ["👩‍👩‍👧‍👦", "👍🏽", "🇮🇳", "❤️", "1️⃣"] {
            assert_eq!(letters(emoji), [emoji]);
        }
        assert_eq!(split("rain 👩‍👩‍👧‍👦🌧️ home"), ["rain", "👩‍👩‍👧‍👦🌧️", "home"]);
    }

    #[test]
    fn splits_japanese_where_words_usually_start() {
        assert_eq!(
            split("雨が降ると家は歌になる"),
            ["雨が", "降ると", "家は", "歌になる"]
        );
        assert_eq!(split("夜のラジオを消す"), ["夜の", "ラジオを", "消す"]);
        assert_eq!(split("「雨」、そして"), ["「雨」、", "そして"]);
        assert_eq!(split("夜 love 夜"), ["夜", "love", "夜"]);
        assert!(split(&"あ".repeat(30)).len() > 2);
    }

    #[test]
    fn copes_with_odd_spacing() {
        assert!(split("").is_empty());
        assert!(split("  \t ").is_empty());
        assert_eq!(split("  paper \u{3000} boats "), ["paper", "boats"]);
        assert_eq!(split("don't stop—now"), ["don't", "stop—now"]);
    }

    #[test]
    fn cuts_phrases_at_natural_places() {
        let cut = |text: &str, most| {
            let words: Vec<&str> = text.split(' ').collect();
            let phrases = phrases(&words, most);
            assert!(phrases.iter().all(|phrase| phrase.len() <= most));
            let join = |phrase: Range<usize>| words[phrase].join(" ");
            phrases.into_iter().map(join).collect::<Vec<_>>()
        };
        assert_eq!(cut("let it rain", 5), ["let it rain"]);
        assert_eq!(
            cut("when it rains, the house begins to sing", 5),
            ["when it rains,", "the house begins to sing"]
        );
        assert_eq!(
            cut("we carried the river home", 3),
            ["we carried", "the river home"]
        );
        assert!(phrases(&[], 4).is_empty());
    }
}
