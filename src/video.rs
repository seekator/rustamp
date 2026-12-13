//! Video frames from a second `ffmpeg` process, timed by the audio clock.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};

use anyhow::{Context, Result};

use crate::media::{self, VideoInfo};

/// Largest decoded picture; bigger films are scaled down by ffmpeg.
const MAX: (u32, u32) = (1920, 1080);

/// Picture size to ask ffmpeg for: within `MAX`, proportions kept, even numbers.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let k = (MAX.0 as f64 / width as f64).min(MAX.1 as f64 / height as f64).min(1.0);
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
    (even(width as f64 * k), even(height as f64 * k))
}

pub struct Video {
    pub path: PathBuf,
    pub info: VideoInfo,
    pub size: (u32, u32),
    child: Child,
    frames: Receiver<Vec<u8>>,
    /// Time of the first frame of this process and how many frames were taken from it.
    start: f64,
    taken: u64,
}

impl Video {
    pub fn open(path: &Path, info: VideoInfo, at: f64, wake: impl Fn() + Send + 'static) -> Result<Self> {
        let size = fit(info.width, info.height);
        let mut child = media::tool("ffmpeg")
            .args(["-ss", &format!("{at:.3}"), "-i"])
            .arg(media::input(path))
            .args(["-map", "0:V:0", "-vf"])
            .arg(format!("fps={},scale={}:{},setsar=1", info.fps, size.0, size.1))
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()
            .context("cannot run ffmpeg (install ffmpeg)")?;
        let mut out = child.stdout.take().context("no ffmpeg output")?;
        // A short queue: the reader blocks, and ffmpeg with it, until frames are shown.
        let (tx, frames) = sync_channel(6);
        let len = size.0 as usize * size.1 as usize * 4;
        std::thread::Builder::new()
            .name("rustamp-video".into())
            .spawn(move || {
                loop {
                    let mut frame = vec![0; len];
                    if out.read_exact(&mut frame).is_err() || tx.send(frame).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Self {
            path: path.to_path_buf(),
            info,
            size,
            child,
            frames,
            start: at,
            taken: 0,
        })
    }

    /// Whether `pos` is somewhere this process cannot reach by just reading on (a seek).
    pub fn out_of_reach(&self, pos: f64) -> bool {
        let shown = self.start + self.taken as f64 / self.info.fps;
        pos < shown - 0.5 || pos > shown + 2.0
    }

    /// The newest frame due at `pos`, if it changed since the last call.
    pub fn frame_at(&mut self, pos: f64) -> Option<Vec<u8>> {
        let due = ((pos - self.start) * self.info.fps).floor() as i64 + 1;
        let mut latest = None;
        while (self.taken as i64) < due.max(1) {
            let Ok(f) = self.frames.try_recv() else { break };
            self.taken += 1;
            latest = Some(f);
        }
        latest
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes() {
        assert_eq!(super::fit(1280, 720), (1280, 720));
        assert_eq!(super::fit(3840, 2160), (1920, 1080));
        assert_eq!(super::fit(1080, 1920), (608, 1080));
        assert_eq!(super::fit(1, 1), (2, 2));
    }
}
