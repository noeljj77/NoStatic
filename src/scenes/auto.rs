//! Picks a scene to suit each song, and only as a song starts.

use crate::audio::AudioFrame;
use crate::kept::Kept;

/// How long to listen to the start of a song nobody has played here before.
const LISTEN_SECONDS: f32 = 6.0;
/// After this long, a song is known well enough to remember.
const KNOWN_SECONDS: f32 = 40.0;
/// Beats a second in a calm song and a lively one.
const BEATS: [f32; 2] = [0.9, 2.4];
/// Scenes this much further from the song than the best one are also fine.
const CLOSE: f32 = 0.2;

pub struct Auto {
    pub on: bool,
    /// How lively each song is, from 0 to 1.
    songs: Kept<f32>,
    song: u64,
    chosen: bool,
    kept: bool,
    /// What has been heard of this song.
    seconds: f32,
    beats: f32,
    energy: f32,
}

impl Auto {
    pub fn new(songs: Kept<f32>) -> Self {
        Self {
            on: false,
            songs,
            song: 0,
            chosen: true,
            kept: false,
            seconds: 0.0,
            beats: 0.0,
            energy: 0.0,
        }
    }

    /// Switches it on or off. Once on, it starts with the song that is playing.
    pub fn switch(&mut self, on: bool) {
        self.chosen = self.on == on && self.chosen;
        self.on = on;
    }

    pub fn song_started(&mut self, song: u64) {
        self.song = song;
        (self.chosen, self.kept) = (false, false);
        (self.seconds, self.beats, self.energy) = (0.0, 0.0, 0.0);
    }

    /// Listens to a frame. Gives how lively the song is when it is time to pick
    /// a scene for it, which is once for each song.
    pub fn hear(&mut self, seconds: f32, audio: &AudioFrame) -> Option<f32> {
        if !audio.silent {
            self.seconds += seconds;
            self.beats += audio.onset as u8 as f32;
            self.energy += audio.energy * seconds;
        }
        if self.seconds > KNOWN_SECONDS && !self.kept && self.song != 0 {
            self.kept = true;
            self.songs.set(self.song, Some(self.lively()));
        }
        if self.chosen || !self.on {
            return None;
        }
        let known = self.songs.get(self.song);
        let lively = known.or((self.seconds > LISTEN_SECONDS).then(|| self.lively()))?;
        self.chosen = true;
        Some(lively)
    }

    fn lively(&self) -> f32 {
        let seconds = self.seconds.max(1.0);
        let beats = (self.beats / seconds - BEATS[0]) / (BEATS[1] - BEATS[0]);
        (0.65 * beats.clamp(0.0, 1.0) + 0.35 * self.energy / seconds).clamp(0.0, 1.0)
    }
}

/// Which of the scenes suits a song, given how lively each scene is. The same
/// song always gets the same one.
pub fn pick(scenes: &[f32], lively: f32, song: u64) -> usize {
    let away = |scene: &f32| (scene - lively).abs();
    let nearest = scenes.iter().map(away).fold(f32::INFINITY, f32::min);
    let close = |index: &usize| away(&scenes[*index]) <= nearest + CLOSE;
    let fine: Vec<usize> = (0..scenes.len()).filter(close).collect();
    fine[(song >> 7) as usize % fine.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    /// Plays a song with a beat every `gap` frames, and gives every choice.
    fn play(
        auto: &mut Auto,
        song: u64,
        gap: usize,
        energy: f32,
        seconds: usize,
    ) -> Vec<(usize, f32)> {
        auto.song_started(song);
        let mut choices = Vec::new();
        for frame in 0..seconds * 60 {
            let audio = AudioFrame {
                onset: frame % gap == 0,
                energy,
                ..AudioFrame::default()
            };
            choices.extend(auto.hear(FRAME, &audio).map(|lively| (frame, lively)));
        }
        choices
    }

    #[test]
    fn picks_once_for_each_song_and_only_at_its_start() {
        let mut auto = Auto::new(Kept::load(None));
        assert!(play(&mut auto, 1, 60, 0.3, 60).is_empty());
        auto.switch(true);
        let calm = play(&mut auto, 2, 70, 0.2, 200);
        let lively = play(&mut auto, 3, 26, 0.8, 200);
        assert_eq!((calm.len(), lively.len()), (1, 1));
        assert!(calm[0].0 < 60 * 8 && lively[0].0 < 60 * 8);
        assert!(calm[0].1 < 0.25 && lively[0].1 > 0.75);
        // It has heard this one before, so it knows right away.
        assert_eq!(play(&mut auto, 3, 26, 0.8, 5)[0].0, 0);
    }

    #[test]
    fn waits_for_sound() {
        let mut auto = Auto::new(Kept::load(None));
        auto.switch(true);
        auto.song_started(5);
        let silent = AudioFrame {
            silent: true,
            ..AudioFrame::default()
        };
        assert!((0..1000).all(|_| auto.hear(FRAME, &silent).is_none()));
    }

    #[test]
    fn picks_scenes_that_suit_the_song() {
        let scenes = [0.5, 0.1, 0.3, 0.9];
        for song in (0..64).map(|song| song << 7) {
            assert!([1, 2].contains(&pick(&scenes, 0.1, song)));
            assert_eq!(pick(&scenes, 1.0, song), 3);
        }
        let picked: Vec<usize> = (0..8).map(|song| pick(&scenes, 0.2, song << 7)).collect();
        assert!(picked.contains(&1) && picked.contains(&2));
        assert_eq!(pick(&scenes, 0.2, 640), pick(&scenes, 0.2, 640));
    }
}
