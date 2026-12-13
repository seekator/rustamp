//! Spectrum analyzer / oscilloscope state.

use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

pub const BARS: usize = 19;
const FFT_SIZE: usize = 2048;

pub struct Visualizer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex<f32>>,
    pub samples: Vec<f32>,
    pub bars: [f32; BARS],
    pub peaks: [f32; BARS],
    peak_hold: [f32; BARS],
}

impl Visualizer {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos())
            .collect();
        Self {
            fft,
            window,
            buf: vec![Complex::default(); FFT_SIZE],
            samples: Vec::with_capacity(FFT_SIZE),
            bars: [0.0; BARS],
            peaks: [0.0; BARS],
            peak_hold: [0.0; BARS],
        }
    }

    /// Updates bar heights (0..1) from `self.samples`; `active` is false when nothing plays.
    pub fn update(&mut self, rate: u32, dt: f32, active: bool) {
        let mut target = [0.0f32; BARS];
        if active && self.samples.len() >= FFT_SIZE {
            let start = self.samples.len() - FFT_SIZE;
            for (i, c) in self.buf.iter_mut().enumerate() {
                *c = Complex::new(self.samples[start + i] * self.window[i], 0.0);
            }
            self.fft.process(&mut self.buf);

            let rate = rate.max(8000) as f32;
            let bin_hz = rate / FFT_SIZE as f32;
            let (lo, hi) = (40.0f32, 16000.0f32.min(rate / 2.0));
            for (b, t) in target.iter_mut().enumerate() {
                let f0 = lo * (hi / lo).powf(b as f32 / BARS as f32);
                let f1 = lo * (hi / lo).powf((b + 1) as f32 / BARS as f32);
                let i0 = ((f0 / bin_hz) as usize).max(1);
                let i1 = ((f1 / bin_hz) as usize).max(i0 + 1).min(FFT_SIZE / 2);
                let peak = self.buf[i0..i1].iter().map(|c| c.norm()).fold(0.0f32, f32::max);
                // Normalise for the Hann window gain; map -60..0 dBFS to 0..1.
                let db = 20.0 * (peak * 4.0 / FFT_SIZE as f32 + 1e-9).log10();
                *t = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            }
        }
        for i in 0..BARS {
            // Fast attack, smooth fall-off like Winamp.
            self.bars[i] = if target[i] > self.bars[i] {
                target[i]
            } else {
                (self.bars[i] - dt * 1.6).max(target[i])
            };
            if self.bars[i] >= self.peaks[i] {
                self.peaks[i] = self.bars[i];
                self.peak_hold[i] = 0.4;
            } else if self.peak_hold[i] > 0.0 {
                self.peak_hold[i] -= dt;
            } else {
                self.peaks[i] = (self.peaks[i] - dt * 0.6).max(0.0);
            }
        }
    }
}
