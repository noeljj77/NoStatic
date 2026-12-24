//! Small messages over the scene.

pub mod menu;
pub mod search;

use crate::lyrics::finder::Status;
use crate::render::fonts::Face;
use crate::render::text::{Anchor, Sprite};

/// The smallest letters for messages, in pixels.
const PLAIN_LEAST: f32 = 14.0;
const SECONDS: f32 = 4.0;
const FADE_SECONDS: f32 = 0.5;
const REASON_SECONDS: f32 = 10.0;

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

    pub fn draw(&self, time: f32, size: [f32; 2], colour: [f32; 3]) -> Option<Sprite> {
        let age = time - self.from;
        let alpha = (age / FADE_SECONDS).min((SECONDS - age) / FADE_SECONDS);
        (!self.text.is_empty() && alpha > 0.0)
            .then(|| line(&self.text, alpha.min(1.0), size, colour))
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
        Status::NotFound => Some("No lyrics found for this song\nPress / to search for them"),
        Status::Unreachable => Some("Can't look for lyrics right now"),
        Status::OfflineOnly => Some("No lyrics on this PC for this song"),
    }
}

/// The reason there are no lyrics. Once a song is playing it is only shown for
/// a while, so the scene can have the screen to itself.
#[derive(Default)]
pub struct Reason {
    text: Option<&'static str>,
    from: f32,
}

impl Reason {
    pub fn draw(
        &mut self,
        reason: Option<&'static str>,
        song: bool,
        time: f32,
        size: [f32; 2],
        colour: [f32; 3],
    ) -> Option<Sprite> {
        if self.text != reason {
            (self.text, self.from) = (reason, time);
        }
        let age = time - self.from;
        let end = if song { REASON_SECONDS } else { f32::INFINITY };
        let alpha = (age / FADE_SECONDS).min((end - age) / FADE_SECONDS);
        let alpha = alpha.clamp(0.0, 1.0);
        reason.map(|reason| line(reason, alpha, size, colour))
    }
}

/// Text in the place notices appear.
pub fn line(text: &str, alpha: f32, size: [f32; 2], [r, g, b]: [f32; 3]) -> Sprite {
    let height = (size[1] * 0.026).max(PLAIN_LEAST);
    let mut sprite = Sprite::new(text, Face::Plain, height, [r, g, b, 0.8 * alpha]);
    sprite.anchor = Anchor::Centre;
    sprite.wrap = Some(size[0] * 0.8);
    sprite.at = [size[0] / 2.0, size[1] * 0.945];
    sprite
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
