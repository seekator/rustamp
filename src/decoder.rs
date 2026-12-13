//! Audio sources: everything Symphonia supports, plus Ogg Opus via a pure-Rust decoder.
//!
//! Every source yields interleaved **stereo** f32 frames at its native sample rate.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::ffmpeg::FfmpegSource;
use anyhow::{Context, Result, anyhow, bail};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

pub trait Source: Send {
    fn sample_rate(&self) -> u32;
    fn duration(&self) -> Option<f64>;
    /// Short technical description, e.g. "FLAC · 44 kHz · stereo".
    fn info(&self) -> String;
    fn channels(&self) -> usize;
    /// Nominal or average bitrate, when known.
    fn bitrate_kbps(&self) -> Option<u32>;
    /// Decodes the next chunk and appends stereo samples to `out`. Returns `false` at end of stream.
    fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool>;
    /// Seeks and returns the position actually reached, in seconds.
    fn seek(&mut self, secs: f64) -> Result<f64>;
}

pub fn open(path: &Path) -> Result<Box<dyn Source>> {
    if crate::media::needs_ffmpeg(path) {
        return Ok(Box::new(FfmpegSource::open(path)?));
    }
    open_builtin(path).or_else(|e| match FfmpegSource::open(path) {
        Ok(source) => Ok(Box::new(source) as Box<dyn Source>),
        Err(_) => Err(e),
    })
}

fn open_builtin(path: &Path) -> Result<Box<dyn Source>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "opus" || ((ext == "ogg" || ext == "oga") && is_ogg_opus(path)) {
        return Ok(Box::new(OpusSource::open(path)?));
    }
    Ok(Box::new(SymphoniaSource::open(path, &ext)?))
}

/// File size over duration: good enough for the kbps display.
fn average_kbps(path: &Path, duration: Option<f64>) -> Option<u32> {
    let len = std::fs::metadata(path).ok()?.len() as f64;
    duration
        .filter(|d| *d > 0.5)
        .map(|d| (len * 8.0 / d / 1000.0).round() as u32)
}

fn channels_label(n: usize) -> String {
    match n {
        1 => "mono".into(),
        2 => "stereo".into(),
        n => format!("{n} ch"),
    }
}

/// Mixes `ch`-channel interleaved samples down/up to stereo and appends them to `out`.
fn to_stereo(input: &[f32], ch: usize, out: &mut Vec<f32>) {
    match ch {
        0 => {}
        1 => input.iter().for_each(|&s| out.extend_from_slice(&[s, s])),
        2 => out.extend_from_slice(input),
        _ => {
            // Assume the common FL, FR, FC, LFE, RL, RR, ... ordering.
            const C: f32 = std::f32::consts::FRAC_1_SQRT_2;
            let norm = 1.0 / (1.0 + C + C);
            for f in input.chunks_exact(ch) {
                let c = f[2];
                let (rl, rr) = if ch >= 6 {
                    (f[4], f[5])
                } else if ch >= 5 {
                    (f[3], f[4])
                } else {
                    (0.0, 0.0)
                };
                out.push((f[0] + C * c + C * rl) * norm);
                out.push((f[1] + C * c + C * rr) * norm);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Symphonia
// ---------------------------------------------------------------------------------------------

struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    rate: u32,
    channels: usize,
    time_base: Option<TimeBase>,
    duration: Option<f64>,
    codec: String,
    tmp: Vec<f32>,
    path: std::path::PathBuf,
    ext: String,
}

impl SymphoniaSource {
    fn open(path: &Path, ext: &str) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if !ext.is_empty() {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| anyhow!("unsupported format: {e}"))?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow!("no audio track"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| anyhow!("missing codec parameters"))?
            .clone();
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| anyhow!("unsupported codec: {e}"))?;

        let rate = params.sample_rate.ok_or_else(|| anyhow!("unknown sample rate"))?;
        let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(2);
        let time_base = track.time_base;
        let duration = match (time_base, track.duration, track.num_frames) {
            (Some(tb), Some(d), _) => tb.calc_duration(d).map(|t| t.as_secs_f64()),
            (_, _, Some(n)) => Some(n as f64 / rate as f64),
            _ => None,
        };
        let codec = symphonia::default::get_codecs()
            .get_audio_decoder(params.codec)
            .map(|d| d.codec.info.short_name.to_uppercase())
            .unwrap_or_else(|| ext.to_uppercase());
        let track_id = track.id;

        Ok(Self {
            format,
            decoder,
            track_id,
            rate,
            channels,
            time_base,
            duration,
            codec,
            tmp: Vec::new(),
            path: path.to_path_buf(),
            ext: ext.to_string(),
        })
    }
}

impl SymphoniaSource {
    fn try_seek(&mut self, secs: f64) -> Result<f64> {
        let time = Time::try_from_secs_f64(secs.max(0.0)).ok_or_else(|| anyhow!("bad seek time"))?;
        let seeked = self
            .format
            .seek(
                SeekMode::Coarse,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| anyhow!("seek failed: {e}"))?;
        self.decoder.reset();
        Ok(self
            .time_base
            .and_then(|tb| tb.calc_time(seeked.actual_ts))
            .map(|t| t.as_secs_f64())
            .unwrap_or(secs))
    }
}

impl Source for SymphoniaSource {
    fn sample_rate(&self) -> u32 {
        self.rate
    }

    fn duration(&self) -> Option<f64> {
        self.duration
    }

    fn info(&self) -> String {
        format!(
            "{} · {:.1} kHz · {}",
            self.codec,
            self.rate as f64 / 1000.0,
            channels_label(self.channels)
        )
    }

    fn channels(&self) -> usize {
        self.channels
    }

    fn bitrate_kbps(&self) -> Option<u32> {
        average_kbps(&self.path, self.duration)
    }

    fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(false),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
                Err(SymError::ResetRequired) => return Ok(false),
                Err(e) => bail!("read error: {e}"),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    let ch = buf.spec().channels().count();
                    self.tmp.resize(buf.samples_interleaved(), 0.0);
                    buf.copy_to_slice_interleaved(&mut self.tmp);
                    to_stereo(&self.tmp, ch, out);
                    return Ok(true);
                }
                // Corrupt frames are skipped, like most players do.
                Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => continue,
                Err(e) => bail!("decode error: {e}"),
            }
        }
    }

    fn seek(&mut self, secs: f64) -> Result<f64> {
        match self.try_seek(secs) {
            Ok(pos) => Ok(pos),
            Err(e) => {
                // Some demuxers (e.g. MKV) cannot seek once they hit the end of the stream:
                // reopen the file and try again from a fresh state.
                log::debug!("{e:#}; reopening {}", self.path.display());
                *self = Self::open(&self.path.clone(), &self.ext.clone())?;
                if secs <= 0.0 { Ok(0.0) } else { self.try_seek(secs) }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Ogg Opus
// ---------------------------------------------------------------------------------------------

const OPUS_RATE: u32 = 48_000;

fn is_ogg_opus(path: &Path) -> bool {
    let Ok(f) = File::open(path) else { return false };
    let mut reader = ogg::PacketReader::new(BufReader::new(f));
    matches!(reader.read_packet(), Ok(Some(p)) if p.data.starts_with(b"OpusHead"))
}

struct OpusSource {
    reader: ogg::PacketReader<BufReader<File>>,
    // Opus streams may mix mono- and stereo-coded packets, and this decoder needs the
    // channel count to match, so keep one of each and pick per packet.
    mono: opus_rs::OpusDecoder,
    stereo: opus_rs::OpusDecoder,
    serial: u32,
    channels: usize,
    pre_skip: u64,
    skip: usize,
    duration: Option<f64>,
    pcm: Vec<f32>,
    bitrate: Option<u32>,
}

impl OpusSource {
    fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        let mut reader = ogg::PacketReader::new(BufReader::new(file));
        let head = reader.read_packet()?.ok_or_else(|| anyhow!("empty Ogg stream"))?;
        if !head.data.starts_with(b"OpusHead") || head.data.len() < 19 {
            bail!("not an Ogg Opus stream");
        }
        let channels = head.data[9] as usize;
        let pre_skip = u16::from_le_bytes([head.data[10], head.data[11]]) as u64;
        if head.data[18] != 0 && channels > 2 {
            bail!("multichannel (surround) Opus is not supported");
        }
        let serial = head.stream_serial();
        // OpusTags comment header.
        reader.read_packet()?;

        let mono = opus_rs::OpusDecoder::new(OPUS_RATE as i32, 1).map_err(|e| anyhow!("opus: {e}"))?;
        let stereo = opus_rs::OpusDecoder::new(OPUS_RATE as i32, 2).map_err(|e| anyhow!("opus: {e}"))?;
        let duration = last_granule(path, serial)
            .map(|gp| gp.saturating_sub(pre_skip) as f64 / OPUS_RATE as f64)
            .filter(|d| *d > 0.0);
        Ok(Self {
            reader,
            mono,
            stereo,
            serial,
            channels,
            pre_skip,
            skip: pre_skip as usize,
            duration,
            pcm: vec![0.0; 5760 * 2],
            bitrate: average_kbps(path, duration),
        })
    }
}

/// Finds the granule position of the last page of the stream, which gives the duration.
fn last_granule(path: &Path, serial: u32) -> Option<u64> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(256 * 1024);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let mut best = None;
    let mut i = 0;
    while i + 27 <= buf.len() {
        if &buf[i..i + 4] == b"OggS" {
            let gp = u64::from_le_bytes(buf[i + 6..i + 14].try_into().ok()?);
            let s = u32::from_le_bytes(buf[i + 14..i + 18].try_into().ok()?);
            if s == serial && gp != u64::MAX {
                best = Some(gp);
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    best
}

impl Source for OpusSource {
    fn sample_rate(&self) -> u32 {
        OPUS_RATE
    }

    fn duration(&self) -> Option<f64> {
        self.duration
    }

    fn info(&self) -> String {
        format!("OPUS · 48.0 kHz · {}", channels_label(self.channels))
    }

    fn channels(&self) -> usize {
        self.channels
    }

    fn bitrate_kbps(&self) -> Option<u32> {
        self.bitrate
    }

    fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        loop {
            let Some(packet) = self.reader.read_packet()? else {
                return Ok(false);
            };
            if packet.stream_serial() != self.serial {
                continue;
            }
            let Some(&toc) = packet.data.first() else { continue };
            let is_stereo = toc & 0x04 != 0;
            let dec = if is_stereo { &mut self.stereo } else { &mut self.mono };
            let frames = match dec.decode(&packet.data, 5760, &mut self.pcm) {
                Ok(n) => n,
                Err(e) => {
                    log::debug!("opus packet skipped: {e}");
                    continue;
                }
            };
            let skip = self.skip.min(frames);
            self.skip -= skip;
            if skip < frames {
                if is_stereo {
                    out.extend_from_slice(&self.pcm[skip * 2..frames * 2]);
                } else {
                    self.pcm[skip..frames]
                        .iter()
                        .for_each(|&s| out.extend_from_slice(&[s, s]));
                }
                return Ok(true);
            }
        }
    }

    fn seek(&mut self, secs: f64) -> Result<f64> {
        let target = (secs.max(0.0) * OPUS_RATE as f64) as u64;
        // Opus recommends ~80 ms of pre-roll before the target for a clean decoder state.
        let preroll = 3840u64;
        let gp = (target + self.pre_skip).saturating_sub(preroll);
        if !self.reader.seek_absgp(Some(self.serial), gp)? {
            bail!("seek failed");
        }
        // Fresh decoders: stale state from before the seek would cause a glitch.
        self.mono = opus_rs::OpusDecoder::new(OPUS_RATE as i32, 1).map_err(|e| anyhow!("opus: {e}"))?;
        self.stereo = opus_rs::OpusDecoder::new(OPUS_RATE as i32, 2).map_err(|e| anyhow!("opus: {e}"))?;
        self.skip = 0;
        Ok(gp.saturating_sub(self.pre_skip) as f64 / OPUS_RATE as f64)
    }
}
