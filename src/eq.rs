//! 10-band graphic equalizer modelled after the classic Winamp EQ.

use serde::{Deserialize, Serialize};

pub const BANDS: usize = 10;
pub const FREQS: [f32; BANDS] = [
    60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0,
];
pub const LABELS: [&str; BANDS] = ["60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K"];
pub const MAX_DB: f32 = 12.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqSettings {
    pub enabled: bool,
    pub preamp_db: f32,
    pub gains_db: [f32; BANDS],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            preamp_db: 0.0,
            gains_db: [0.0; BANDS],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EqPreset {
    pub name: String,
    pub preamp_db: f32,
    pub gains_db: [f32; BANDS],
}

/// Built-in presets (classic Winamp/XMMS values, scaled to the ±12 dB range).
pub fn builtin_presets() -> Vec<EqPreset> {
    const RAW: &[(&str, [f32; BANDS])] = &[
        ("Flat", [0.0; BANDS]),
        ("Classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6]),
        ("Club", [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0]),
        ("Dance", [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0]),
        ("Full Bass", [-8.0, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2]),
        (
            "Full Bass & Treble",
            [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0],
        ),
        (
            "Full Treble",
            [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 16.0, 16.0, 16.0, 16.8],
        ),
        (
            "Laptop / Headphones",
            [4.8, 11.2, 5.6, -3.2, -2.4, 1.6, 4.8, 9.6, 12.8, 14.4],
        ),
        ("Large Hall", [10.4, 10.4, 5.6, 5.6, 0.0, -4.8, -4.8, -4.8, 0.0, 0.0]),
        ("Live", [-4.8, 0.0, 4.0, 5.6, 5.6, 5.6, 4.0, 2.4, 2.4, 2.4]),
        ("Party", [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2]),
        ("Pop", [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]),
        ("Reggae", [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0]),
        ("Rock", [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]),
        ("Ska", [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6]),
        ("Soft", [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0]),
        ("Soft Rock", [4.0, 4.0, 2.4, 0.0, -4.0, -5.6, -3.2, 0.0, 2.4, 8.8]),
        ("Techno", [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8]),
    ];
    RAW.iter()
        .map(|(name, g)| {
            let gains_db = g.map(|v| (v * 0.6).clamp(-MAX_DB, MAX_DB));
            // Lower the preamp for boost-heavy presets so they do not clip.
            let peak = gains_db.iter().cloned().fold(0.0f32, f32::max);
            EqPreset {
                name: name.to_string(),
                preamp_db: -(peak * 0.5).round(),
                gains_db,
            }
        })
        .collect()
}

/// RBJ "Audio EQ Cookbook" peaking biquad.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    // Per-channel state (stereo), transposed direct form II.
    z1: [f32; 2],
    z2: [f32; 2],
    active: bool,
}

impl Biquad {
    fn set_peaking(&mut self, rate: f32, freq: f32, q: f32, gain_db: f32) {
        if gain_db.abs() < 0.01 || freq >= rate * 0.45 {
            self.active = false;
            return;
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / rate;
        let alpha = w0.sin() / (2.0 * q);
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
        if !self.active {
            self.z1 = [0.0; 2];
            self.z2 = [0.0; 2];
        }
        self.active = true;
    }

    #[inline]
    fn process(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }
}

/// Stereo equalizer processor, owned by the audio callback.
pub struct Equalizer {
    rate: f32,
    filters: [Biquad; BANDS],
    preamp: f32,
    enabled: bool,
}

impl Equalizer {
    pub fn new(rate: u32, settings: &EqSettings) -> Self {
        let mut eq = Self {
            rate: rate as f32,
            filters: [Biquad::default(); BANDS],
            preamp: 1.0,
            enabled: false,
        };
        eq.apply(settings);
        eq
    }

    pub fn apply(&mut self, s: &EqSettings) {
        self.enabled = s.enabled;
        self.preamp = 10f32.powf(s.preamp_db / 20.0);
        for (i, f) in self.filters.iter_mut().enumerate() {
            // Q ≈ 1.4 gives roughly one-octave bands like Winamp's EQ.
            f.set_peaking(self.rate, FREQS[i], 1.4, s.gains_db[i]);
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        let (mut l, mut r) = (l * self.preamp, r * self.preamp);
        for f in self.filters.iter_mut().filter(|f| f.active) {
            l = f.process(0, l);
            r = f.process(1, r);
        }
        (l, r)
    }
}
