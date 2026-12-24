//! What the user has chosen, remembered between runs.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Less,
    #[default]
    Normal,
    More,
}

impl Level {
    fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Less, true) | (Self::More, false) => Self::Normal,
            (Self::Normal, true) => Self::More,
            (Self::Normal, false) => Self::Less,
            (ended, _) => ended,
        }
    }
}

/// Milliseconds the sound can be late, and how much one step changes it.
const LATEST: u32 = 600;
const DELAY_STEP: u32 = 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The name of the scene. `None` is the first one.
    pub scene: Option<String>,
    /// Pick a scene for each song.
    pub auto: bool,
    /// The lyric style last used in each scene, by name.
    pub styles: BTreeMap<String, String>,
    /// How strongly everything moves with the music.
    pub intensity: Level,
    pub text: Level,
    /// How late sound is heard, for each speaker or headphones, in milliseconds.
    pub delays: BTreeMap<String, u32>,
    pub monitor: Option<String>,
    /// `None` does what Windows does with its own animations.
    pub calm: Option<bool>,
    pub offline: bool,
    /// The note about flashing lights has been read.
    pub warned: bool,
}

impl Settings {
    /// A missing or broken file gives the normal settings.
    pub fn load(path: &Path) -> Self {
        let text = fs::read(path).ok();
        let settings = text.and_then(|text| serde_json::from_slice(&text).ok());
        settings.unwrap_or_default()
    }

    pub fn save(&self, path: &PathBuf) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)
    }

    pub fn calm(&self, animations: bool) -> bool {
        self.calm.unwrap_or(!animations)
    }

    /// Goes from following Windows, to on, to off.
    pub fn step_calm(&mut self, forward: bool) {
        self.calm = match (self.calm, forward) {
            (None, true) | (Some(false), false) => Some(true),
            (Some(true), true) | (None, false) => Some(false),
            _ => None,
        };
    }

    pub fn step_intensity(&mut self, forward: bool) {
        self.intensity = self.intensity.step(forward);
    }

    pub fn step_text(&mut self, forward: bool) {
        self.text = self.text.step(forward);
    }

    /// How much bigger the words are than normal, as a share.
    pub fn bigger(&self) -> f32 {
        match self.text {
            Level::Less => -0.25,
            Level::Normal => 0.0,
            Level::More => 0.25,
        }
    }

    pub fn delay(&self, device: &str) -> u32 {
        self.delays.get(device).copied().unwrap_or(0).min(LATEST)
    }

    pub fn step_delay(&mut self, device: &str, forward: bool) {
        let now = self.delay(device);
        let delay = match forward {
            true => (now + DELAY_STEP).min(LATEST),
            false => now.saturating_sub(DELAY_STEP),
        };
        match delay {
            0 => self.delays.remove(device),
            _ => self.delays.insert(device.to_string(), delay),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_the_same_and_survives_a_broken_file() {
        let name = format!("nostatic-test-{}-settings.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut settings = Settings {
            scene: Some("Paper".into()),
            calm: Some(true),
            ..Settings::default()
        };
        settings.step_delay("Headphones", true);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        // A file from another version can miss things or have others.
        fs::write(&path, r#"{"offline": true, "colour": 3}"#).unwrap();
        assert!(Settings::load(&path).offline);
        fs::write(&path, "{broken").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn calm_mode_follows_windows_until_it_is_set() {
        let mut settings = Settings::default();
        assert!(settings.calm(false) && !settings.calm(true));
        settings.step_calm(true);
        assert!(settings.calm(true));
        settings.step_calm(true);
        assert!(!settings.calm(false));
        settings.step_calm(true);
        assert_eq!(settings.calm, None);
        settings.step_calm(false);
        assert_eq!(settings.calm, Some(false));
    }

    #[test]
    fn each_device_has_its_own_delay_within_limits() {
        let mut settings = Settings::default();
        for _ in 0..100 {
            settings.step_delay("Headphones", true);
        }
        settings.step_delay("Speakers", false);
        assert_eq!(settings.delay("Headphones"), LATEST);
        assert_eq!(settings.delay("Speakers"), 0);
        assert_eq!(settings.delays.len(), 1);
    }
}
