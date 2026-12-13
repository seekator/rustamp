//! Which files are handled how, and `ffprobe`/`ffmpeg` helpers.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow};
use serde_json::Value;

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "asf", "flv", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "ogv",
    "vob", "divx",
];

/// Audio formats the built-in decoders lack; `ffmpeg` handles them.
pub const FFMPEG_AUDIO_EXTENSIONS: &[&str] = &[
    "wma", "ape", "wv", "mpc", "ac3", "eac3", "dts", "amr", "tta", "au", "dsf", "dff", "spx", "ra",
];

pub fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_video(path: &Path) -> bool {
    VIDEO_EXTENSIONS.contains(&extension(path).as_str())
}

pub fn needs_ffmpeg(path: &Path) -> bool {
    let e = extension(path);
    VIDEO_EXTENSIONS.contains(&e.as_str()) || FFMPEG_AUDIO_EXTENSIONS.contains(&e.as_str())
}

/// An `ffmpeg`/`ffprobe` command that may only touch local files. Playlist-like containers must
/// not be able to make the player fetch anything from the network.
pub fn tool(name: &str) -> Command {
    let mut c = Command::new(name);
    c.args(["-v", "error", "-protocol_whitelist", "file,pipe"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// `file:` keeps names containing a colon from being read as a protocol.
pub fn input(path: &Path) -> std::ffi::OsString {
    let mut s = std::ffi::OsString::from("file:");
    s.push(path);
    s
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoInfo {
    /// Display size, after rotation and non-square pixels.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

#[derive(Debug, Default)]
pub struct Info {
    pub duration: Option<f64>,
    pub video: Option<VideoInfo>,
    pub audio: bool,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: usize,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

pub fn probe(path: &Path) -> Result<Info> {
    let out = tool("ffprobe")
        .args(["-print_format", "json", "-show_format", "-show_streams"])
        .arg(input(path))
        .output()
        .context("cannot run ffprobe (install ffmpeg)")?;
    if !out.status.success() {
        return Err(anyhow!("unsupported or damaged file"));
    }
    parse(&serde_json::from_slice(&out.stdout)?)
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n > 0.0)
}

/// Parses "30000/1001" or "16:9".
fn ratio(v: &Value) -> Option<f64> {
    let (a, b) = v.as_str()?.split_once(['/', ':'])?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b)
}

fn parse(root: &Value) -> Result<Info> {
    let mut info = Info {
        duration: number(&root["format"]["duration"]),
        ..Default::default()
    };
    let empty = Vec::new();
    for s in root["streams"].as_array().unwrap_or(&empty) {
        match s["codec_type"].as_str() {
            Some("audio") if !info.audio => {
                info.audio = true;
                info.codec = s["codec_name"].as_str().unwrap_or("").to_uppercase();
                info.sample_rate = number(&s["sample_rate"]).unwrap_or(48_000.0) as u32;
                info.channels = s["channels"].as_u64().unwrap_or(2) as usize;
            }
            // Cover art is a "video" stream too, but not a film.
            Some("video") if info.video.is_none() && s["disposition"]["attached_pic"].as_u64() != Some(1) => {
                let (Some(mut w), Some(mut h)) = (number(&s["width"]), number(&s["height"])) else {
                    continue;
                };
                if let Some(sar) = ratio(&s["sample_aspect_ratio"]) {
                    w *= sar.clamp(0.1, 10.0);
                }
                let rotation = s["side_data_list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find_map(|d| d["rotation"].as_f64())
                    .unwrap_or(0.0);
                if (rotation.abs() - 90.0).abs() < 1.0 || (rotation.abs() - 270.0).abs() < 1.0 {
                    std::mem::swap(&mut w, &mut h);
                }
                let fps = ratio(&s["avg_frame_rate"])
                    .or_else(|| ratio(&s["r_frame_rate"]))
                    .unwrap_or(30.0);
                info.video = Some(VideoInfo {
                    width: w.round() as u32,
                    height: h.round() as u32,
                    fps: if (1.0..=120.0).contains(&fps) {
                        fps.min(60.0)
                    } else {
                        30.0
                    },
                });
            }
            _ => {}
        }
    }
    let tag = |name: &str| {
        let tags = root["format"]["tags"].as_object()?;
        tags.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .and_then(|(_, v)| v.as_str())
            .map(str::to_string)
    };
    (info.title, info.artist, info.album) = (tag("title"), tag("artist"), tag("album"));
    if !info.audio && info.video.is_none() {
        return Err(anyhow!("no audio or video stream"));
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_probe_output() {
        let v = serde_json::json!({
            "format": {"duration": "12.5", "tags": {"TITLE": "T"}},
            "streams": [
                {"codec_type": "video", "width": 600, "height": 600, "disposition": {"attached_pic": 1}},
                {"codec_type": "video", "width": 1920, "height": 1080, "avg_frame_rate": "30000/1001",
                 "side_data_list": [{"rotation": -90}]},
                {"codec_type": "audio", "codec_name": "aac", "sample_rate": "44100", "channels": 6}
            ]
        });
        let i = parse(&v).unwrap();
        assert_eq!(i.duration, Some(12.5));
        let video = i.video.unwrap();
        assert_eq!((video.width, video.height), (1080, 1920));
        assert!((video.fps - 29.97).abs() < 0.01);
        assert_eq!((i.sample_rate, i.channels, i.title.as_deref()), (44100, 6, Some("T")));
        assert!(parse(&serde_json::json!({"streams": []})).is_err());
    }
}
