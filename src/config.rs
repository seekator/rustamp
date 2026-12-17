//! Persistent settings stored as JSON in `$XDG_CONFIG_HOME/rustamp/config.json`.

use std::collections::BTreeMap;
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
    /// AUTO button: load the equalizer setting saved for the current track.
    pub eq_auto: bool,
    /// Settings saved per file.
    pub track_eq: BTreeMap<String, EqSettings>,
    /// The listener's own setting, kept while a track's setting is in `eq`.
    pub eq_normal: Option<EqSettings>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub vis_mode: VisMode,
    pub show_eq: bool,
    pub show_playlist: bool,
    pub show_remaining: bool,
    /// Clutterbar A: keep the player above other windows.
    pub always_on_top: bool,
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
            eq_auto: false,
            track_eq: BTreeMap::new(),
            eq_normal: None,
            shuffle: false,
            repeat: Repeat::Off,
            vis_mode: VisMode::Spectrum,
            show_eq: true,
            show_playlist: true,
            show_remaining: false,
            always_on_top: false,
            scale: 1.25,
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
    /// Puts into `eq` what should play for `track`: its saved setting while AUTO is on,
    /// otherwise the listener's own.
    pub fn apply_track_eq(&mut self, track: Option<&str>) {
        if let Some(normal) = self.eq_normal.take() {
            self.eq = normal;
        }
        if self.eq_auto
            && let Some(saved) = track.and_then(|t| self.track_eq.get(t))
        {
            self.eq_normal = Some(std::mem::replace(&mut self.eq, saved.clone()));
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_loads_track_setting_and_gives_the_normal_one_back() {
        let mut cfg = Config::default();
        cfg.eq.preamp_db = 1.0;
        let mut saved = cfg.eq.clone();
        saved.preamp_db = 5.0;
        cfg.track_eq.insert("a".into(), saved);

        cfg.apply_track_eq(Some("a"));
        assert_eq!(cfg.eq.preamp_db, 1.0, "AUTO is off");
        cfg.eq_auto = true;
        cfg.apply_track_eq(Some("a"));
        cfg.apply_track_eq(Some("a"));
        assert_eq!(cfg.eq.preamp_db, 5.0);
        // Survives a restart, then another track restores the normal setting.
        let mut cfg: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        cfg.apply_track_eq(Some("b"));
        assert_eq!((cfg.eq.preamp_db, cfg.eq_normal), (1.0, None));
    }
}
