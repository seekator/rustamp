//! Audio through an `ffmpeg` process, for video files and formats the built-in decoders lack.
//! The samples go through the same equalizer and visualizer as everything else.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};

use anyhow::{Context, Result};

use crate::decoder::Source;
use crate::media::{self, Info};

const RATE: u32 = 48_000;
/// Stereo frames read per chunk.
const CHUNK: usize = 2048;

pub struct FfmpegSource {
    path: PathBuf,
    info: Info,
    process: Option<(Child, ChildStdout)>,
    /// Frames still to be produced for a video without sound, which needs silence as its clock.
    silence: Option<u64>,
}

impl FfmpegSource {
    pub fn open(path: &Path) -> Result<Self> {
        let info = media::probe(path)?;
        let mut source = Self {
            path: path.to_path_buf(),
            info,
            process: None,
            silence: None,
        };
        source.start(0.0)?;
        Ok(source)
    }

    fn stop(&mut self) {
        if let Some((mut child, _)) = self.process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn start(&mut self, at: f64) -> Result<()> {
        self.stop();
        if !self.info.audio {
            let left = (self.info.duration.unwrap_or(0.0) - at).max(0.0);
            self.silence = Some((left * RATE as f64) as u64);
            return Ok(());
        }
        let mut child = media::tool("ffmpeg")
            .args(["-ss", &format!("{at:.3}"), "-i"])
            .arg(media::input(&self.path))
            .args([
                "-map",
                "0:a:0",
                "-f",
                "f32le",
                "-ac",
                "2",
                "-ar",
                &RATE.to_string(),
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .context("cannot run ffmpeg (install ffmpeg)")?;
        let out = child.stdout.take().context("no ffmpeg output")?;
        self.process = Some((child, out));
        Ok(())
    }
}

impl Source for FfmpegSource {
    fn sample_rate(&self) -> u32 {
        RATE
    }

    fn duration(&self) -> Option<f64> {
        self.info.duration
    }

    fn info(&self) -> String {
        format!("{} · {:.1} kHz", self.info.codec, self.info.sample_rate as f64 / 1000.0)
    }

    fn channels(&self) -> usize {
        self.info.channels
    }

    fn bitrate_kbps(&self) -> Option<u32> {
        let len = std::fs::metadata(&self.path).ok()?.len() as f64;
        self.info
            .duration
            .filter(|d| *d > 0.5)
            .map(|d| (len * 8.0 / d / 1000.0).round() as u32)
    }

    fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        if let Some(left) = self.silence.as_mut() {
            let n = (*left).min(CHUNK as u64);
            *left -= n;
            out.resize(out.len() + n as usize * 2, 0.0);
            return Ok(n > 0);
        }
        let Some((_, pipe)) = self.process.as_mut() else {
            return Ok(false);
        };
        let mut bytes = [0u8; CHUNK * 8];
        let mut len = 0;
        while len < bytes.len() {
            match pipe.read(&mut bytes[len..]) {
                Ok(0) => break,
                Ok(n) => len += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        // Whole stereo frames only; a partial one can occur at the very end.
        out.extend(
            bytes[..len - len % 8]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b)),
        );
        Ok(len >= 8)
    }

    fn seek(&mut self, secs: f64) -> Result<f64> {
        let at = secs.max(0.0);
        self.start(at)?;
        Ok(at)
    }
}

impl Drop for FfmpegSource {
    fn drop(&mut self) {
        self.stop();
    }
}
