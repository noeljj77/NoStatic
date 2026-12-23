//! Small messages over the scene.

use crate::lyrics::finder::Status;
use crate::render::quads::Quad;
use crate::render::text::Text;

const SECONDS: f32 = 4.0;
const FADE_SECONDS: f32 = 0.5;
const COLOUR: [f32; 3] = [0.72, 0.74, 0.77];

/// A message near the bottom of the screen that leaves by itself.
#[derive(Default)]
pub struct Notice {
    text: String,
    from: f32,
}

impl Notice {
    pub fn show(&mut self, text: impl Into<String>, time: f32) {
        self.text = text.into();
        self.from = time;
    }

    pub fn draw(&self, time: f32, size: [f32; 2]) -> Option<Text> {
        let age = time - self.from;
        let alpha = (age / FADE_SECONDS).min((SECONDS - age) / FADE_SECONDS);
        (!self.text.is_empty() && alpha > 0.0).then(|| line(&self.text, alpha.min(1.0), size))
    }
}

/// Why there are no lyrics, so an empty screen never looks broken.
pub fn waiting(song: bool, silent: bool, status: Option<&Status>) -> Option<&'static str> {
    match (song, status) {
        (false, _) if silent => Some("Play a song to begin"),
        (false, _) => Some("Sound is playing, but no app is saying which song it is"),
        (true, None | Some(Status::Looking)) => Some("Looking for lyrics"),
        (true, Some(status)) => problem(status),
    }
}

/// What to say when the lyrics can't be shown.
fn problem(status: &Status) -> Option<&'static str> {
    match status {
        Status::Looking | Status::Found(_) => None,
        Status::PlainOnly => Some("The lyrics for this song have no timing"),
        Status::Instrumental => Some("Instrumental"),
        Status::NotFound => Some("No lyrics found for this song"),
        Status::Unreachable => Some("Can't look for lyrics right now"),
        Status::OfflineOnly => Some("No lyrics on this PC for this song"),
    }
}

/// A quiet line that widens with the sound, for when there are no words.
pub fn pulse(loudness: f32, size: [f32; 2]) -> Quad {
    let width = size[0] * (0.02 + 0.3 * loudness);
    let height = (size[1] * 0.003).max(2.0);
    let [r, g, b] = COLOUR;
    Quad {
        place: [(size[0] - width) / 2.0, size[1] / 2.0, width, height],
        colour: [r, g, b, 0.6],
    }
}

/// Text in the place notices appear.
pub fn line(text: &str, alpha: f32, size: [f32; 2]) -> Text {
    let [r, g, b] = COLOUR;
    Text {
        text: text.to_string(),
        centre: [size[0] / 2.0, size[1] * 0.88],
        size: (size[1] * 0.028).max(14.0),
        max_width: size[0] * 0.8,
        colour: [r, g, b, alpha],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Lyrics;

    #[test]
    fn always_explains_an_empty_screen() {
        assert!(waiting(false, true, None).is_some());
        assert_ne!(waiting(false, true, None), waiting(false, false, None));
        assert!(waiting(true, false, None).is_some());
        for status in [
            Status::Looking,
            Status::PlainOnly,
            Status::Instrumental,
            Status::NotFound,
            Status::Unreachable,
            Status::OfflineOnly,
        ] {
            assert!(waiting(true, false, Some(&status)).is_some(), "{status:?}");
        }
        let found = Status::Found(Lyrics::default());
        assert_eq!(waiting(true, false, Some(&found)), None);
    }
}
