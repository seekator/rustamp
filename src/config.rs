//! Persistent settings stored as JSON in `$XDG_CONFIG_HOME/rustamp/config.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::eq::{EqPreset, EqSettings};
use crate::playlist::Track;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisMode {
    #[default]
    Spectrum,
    Oscilloscope,
    Off,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub volume: f32,
    pub balance: f32,
    pub eq: EqSettings,
    pub custom_presets: Vec<EqPreset>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub vis_mode: VisMode,
    pub show_eq: bool,
    pub show_playlist: bool,
    pub show_remaining: bool,
    /// Chosen player size: screen points per skin pixel (1 = the original size).
    pub scale: f32,
    /// Playlist window height in skin pixels.
    pub playlist_height: f32,
    pub skin: Option<PathBuf>,
    pub last_dir: Option<PathBuf>,
    pub playlist: Vec<Track>,
    pub current: Option<usize>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            volume: 0.8,
            balance: 0.0,
            eq: EqSettings::default(),
            custom_presets: Vec::new(),
            shuffle: false,
            repeat: Repeat::Off,
            vis_mode: VisMode::Spectrum,
            show_eq: true,
            show_playlist: true,
            show_remaining: false,
            scale: 1.0,
            playlist_height: 174.0,
            skin: None,
            last_dir: None,
            playlist: Vec::new(),
            current: None,
        }
    }
}

fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("rustamp").join("config.json"))
}

impl Config {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_vec_pretty(self) {
            Ok(data) => {
                // Write atomically so a crash never leaves a truncated config behind.
                let tmp = p.with_extension("json.tmp");
                if std::fs::write(&tmp, data).is_ok() {
                    let _ = std::fs::rename(&tmp, &p);
                }
            }
            Err(e) => log::warn!("cannot serialize config: {e}"),
        }
    }
}
