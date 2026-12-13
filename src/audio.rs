//! Playback engine: a decoder thread feeds a sample queue that the cpal output callback drains.
//! Volume, balance, the equalizer and the visualizer tap all live in the callback so that
//! changes are heard immediately.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::decoder::{self, Source};
use crate::eq::{EqSettings, Equalizer};

pub const VIS_SIZE: usize = 2048;
/// How much decoded audio is kept ahead of the output.
const BUFFER_SECS: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub state: PlayState,
    pub duration: Option<f64>,
    pub info: String,
    pub output_rate: u32,
    pub source_rate: u32,
    pub channels: usize,
    pub kbps: Option<u32>,
    pub error: Option<String>,
    /// Position at the last seek/load; the callback's frame counter is added on top.
    pos_base: f64,
}

struct VisRing {
    data: Vec<f32>,
    pos: usize,
}

pub struct Shared {
    queue: Mutex<VecDeque<f32>>,
    playing: AtomicBool,
    volume: AtomicU32,
    balance: AtomicU32,
    eq: Mutex<EqSettings>,
    eq_version: AtomicU64,
    frames_played: AtomicU64,
    out_rate: AtomicU32,
    eof: AtomicBool,
    finished: AtomicBool,
    vis: Mutex<VisRing>,
    status: Mutex<Status>,
}

enum Cmd {
    Load(PathBuf, bool),
    Play,
    Pause,
    Stop,
    Seek(f64),
}

pub struct Engine {
    tx: Sender<Cmd>,
    shared: Arc<Shared>,
}

impl Engine {
    pub fn new(volume: f32, balance: f32, eq: EqSettings) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            playing: AtomicBool::new(false),
            volume: AtomicU32::new(volume.to_bits()),
            balance: AtomicU32::new(balance.to_bits()),
            eq: Mutex::new(eq),
            eq_version: AtomicU64::new(1),
            frames_played: AtomicU64::new(0),
            out_rate: AtomicU32::new(44_100),
            eof: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            vis: Mutex::new(VisRing {
                data: vec![0.0; VIS_SIZE],
                pos: 0,
            }),
            status: Mutex::new(Status {
                state: PlayState::Stopped,
                duration: None,
                info: String::new(),
                output_rate: 0,
                source_rate: 0,
                channels: 0,
                kbps: None,
                error: None,
                pos_base: 0.0,
            }),
        });
        let (tx, rx) = mpsc::channel();
        let s = shared.clone();
        std::thread::Builder::new()
            .name("rustamp-decoder".into())
            .spawn(move || DecoderThread::new(s, rx).run())
            .expect("failed to spawn decoder thread");
        Self { tx, shared }
    }

    pub fn load(&self, path: PathBuf, autoplay: bool) {
        self.shared.status.lock().unwrap().error = None;
        let _ = self.tx.send(Cmd::Load(path, autoplay));
    }
    pub fn play(&self) {
        let _ = self.tx.send(Cmd::Play);
    }
    pub fn pause(&self) {
        let _ = self.tx.send(Cmd::Pause);
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }
    pub fn seek(&self, secs: f64) {
        let _ = self.tx.send(Cmd::Seek(secs));
    }

    pub fn set_volume(&self, v: f32) {
        self.shared.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    pub fn set_balance(&self, b: f32) {
        self.shared
            .balance
            .store(b.clamp(-1.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    pub fn set_eq(&self, eq: &EqSettings) {
        *self.shared.eq.lock().unwrap() = eq.clone();
        self.shared.eq_version.fetch_add(1, Ordering::Release);
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().unwrap().clone()
    }

    /// Takes the last error, if any (e.g. a file failed to open).
    pub fn take_error(&self) -> Option<String> {
        self.shared.status.lock().unwrap().error.take()
    }

    pub fn position(&self) -> f64 {
        let base = self.shared.status.lock().unwrap().pos_base;
        let rate = self.shared.out_rate.load(Ordering::Relaxed).max(1) as f64;
        base + self.shared.frames_played.load(Ordering::Relaxed) as f64 / rate
    }

    /// Returns `true` once after the current track has played to its end.
    pub fn take_finished(&self) -> bool {
        self.shared.finished.swap(false, Ordering::AcqRel)
    }

    /// Copies the most recent mono output samples (oldest first) into `out`.
    pub fn visual_samples(&self, out: &mut Vec<f32>) {
        let vis = self.shared.vis.lock().unwrap();
        out.clear();
        out.extend_from_slice(&vis.data[vis.pos..]);
        out.extend_from_slice(&vis.data[..vis.pos]);
    }
}

// ---------------------------------------------------------------------------------------------

/// Linear-interpolation resampler for interleaved stereo. It is only used when the output
/// device cannot be opened at the track's native rate.
struct Resampler {
    step: f64,
    pos: f64,
    prev: [f32; 2],
    primed: bool,
}

impl Resampler {
    fn new(src: u32, dst: u32) -> Self {
        Self {
            step: src as f64 / dst as f64,
            pos: 0.0,
            prev: [0.0; 2],
            primed: false,
        }
    }

    fn reset(&mut self) {
        self.pos = 0.0;
        self.primed = false;
    }

    fn process(&mut self, input: &[f32], out: &mut VecDeque<f32>) {
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend(input.iter().copied());
            return;
        }
        let n = input.len() / 2;
        if n == 0 {
            return;
        }
        if !self.primed {
            self.prev = [input[0], input[1]];
            self.primed = true;
        }
        // Virtual frame 0 is `prev`, frame k (k ≥ 1) is input frame k-1.
        let frame = |k: usize| {
            if k == 0 {
                self.prev
            } else {
                [input[(k - 1) * 2], input[(k - 1) * 2 + 1]]
            }
        };
        while self.pos < n as f64 {
            let i = self.pos as usize;
            let t = (self.pos - i as f64) as f32;
            let (a, b) = (frame(i), frame(i + 1));
            out.push_back(a[0] + (b[0] - a[0]) * t);
            out.push_back(a[1] + (b[1] - a[1]) * t);
            self.pos += self.step;
        }
        self.pos -= n as f64;
        self.prev = [input[(n - 1) * 2], input[(n - 1) * 2 + 1]];
    }
}

struct Output {
    _stream: cpal::Stream,
    rate: u32,
}

struct DecoderThread {
    shared: Arc<Shared>,
    rx: Receiver<Cmd>,
    source: Option<Box<dyn Source>>,
    output: Option<Output>,
    resampler: Resampler,
    chunk: Vec<f32>,
}

impl DecoderThread {
    fn new(shared: Arc<Shared>, rx: Receiver<Cmd>) -> Self {
        Self {
            shared,
            rx,
            source: None,
            output: None,
            resampler: Resampler::new(1, 1),
            chunk: Vec::new(),
        }
    }

    fn run(mut self) {
        loop {
            let want_more = self.source.is_some()
                && self.output.is_some()
                && !self.shared.eof.load(Ordering::Relaxed)
                && self.queue_len() < self.target_len();
            let cmd = if want_more {
                match self.rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match self.rx.recv_timeout(Duration::from_millis(15)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(cmd) = cmd {
                self.handle(cmd);
                continue;
            }
            if want_more {
                self.decode_chunk();
            }
        }
    }

    fn queue_len(&self) -> usize {
        self.shared.queue.lock().unwrap().len()
    }

    fn target_len(&self) -> usize {
        let rate = self.output.as_ref().map(|o| o.rate).unwrap_or(44_100);
        (rate as f64 * BUFFER_SECS) as usize * 2
    }

    fn set_error(&mut self, msg: String) {
        log::warn!("{msg}");
        self.shared.playing.store(false, Ordering::Release);
        self.source = None;
        let mut st = self.shared.status.lock().unwrap();
        st.error = Some(msg);
        st.duration = None;
        st.state = PlayState::Stopped;
    }

    /// Clears queued audio and makes `pos` the new playback position.
    fn reset_position(&mut self, pos: f64) {
        self.shared.queue.lock().unwrap().clear();
        self.shared.frames_played.store(0, Ordering::Relaxed);
        self.shared.eof.store(false, Ordering::Relaxed);
        self.shared.finished.store(false, Ordering::Relaxed);
        self.shared.status.lock().unwrap().pos_base = pos;
        self.resampler.reset();
    }

    fn set_state(&self, state: PlayState) {
        self.shared
            .playing
            .store(state == PlayState::Playing, Ordering::Release);
        self.shared.status.lock().unwrap().state = state;
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Load(path, autoplay) => {
                self.set_state(PlayState::Stopped);
                self.source = None;
                self.reset_position(0.0);
                self.shared.status.lock().unwrap().duration = None;
                let source = match decoder::open(&path) {
                    Ok(s) => s,
                    Err(e) => return self.set_error(format!("{}: {e:#}", path.display())),
                };
                let rate = source.sample_rate();
                if self.output.as_ref().map(|o| o.rate) != Some(rate) {
                    // Try to run the device at the track's rate so no resampling is needed.
                    self.output = None;
                    match build_output(self.shared.clone(), rate) {
                        Ok(o) => self.output = Some(o),
                        Err(e) => return self.set_error(format!("audio output: {e:#}")),
                    }
                }
                let out_rate = self.output.as_ref().unwrap().rate;
                self.resampler = Resampler::new(rate, out_rate);
                {
                    let mut st = self.shared.status.lock().unwrap();
                    st.duration = source.duration();
                    st.info = source.info();
                    st.output_rate = out_rate;
                    st.source_rate = rate;
                    st.channels = source.channels();
                    st.kbps = source.bitrate_kbps();
                }
                self.source = Some(source);
                if autoplay {
                    self.set_state(PlayState::Playing);
                }
            }
            Cmd::Play => {
                if self.source.is_some() {
                    self.set_state(PlayState::Playing);
                }
            }
            Cmd::Pause => {
                let state = self.shared.status.lock().unwrap().state;
                match state {
                    PlayState::Playing => self.set_state(PlayState::Paused),
                    PlayState::Paused => self.set_state(PlayState::Playing),
                    PlayState::Stopped => {}
                }
            }
            Cmd::Stop => {
                self.set_state(PlayState::Stopped);
                self.seek_to(0.0);
            }
            Cmd::Seek(secs) => self.seek_to(secs),
        }
    }

    fn seek_to(&mut self, secs: f64) {
        let Some(src) = self.source.as_mut() else { return };
        let pos = match src.seek(secs) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("{e:#}");
                return;
            }
        };
        self.reset_position(pos);
    }

    fn decode_chunk(&mut self) {
        let Some(src) = self.source.as_mut() else { return };
        self.chunk.clear();
        match src.decode_next(&mut self.chunk) {
            Ok(true) => {
                let mut q = self.shared.queue.lock().unwrap();
                self.resampler.process(&self.chunk, &mut q);
            }
            Ok(false) => self.shared.eof.store(true, Ordering::Release),
            Err(e) => {
                log::warn!("{e:#}");
                self.shared.eof.store(true, Ordering::Release);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

fn build_output(shared: Arc<Shared>, want_rate: u32) -> Result<Output> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| anyhow!("no output device"))?;
    let default = device.default_output_config()?;
    let mut chosen = default;
    if default.sample_rate() != want_rate
        && let Ok(ranges) = device.supported_output_configs()
    {
        let mut fallback = None;
        for r in ranges {
            if r.min_sample_rate() <= want_rate && want_rate <= r.max_sample_rate() && r.channels() >= 2 {
                let cfg = r.with_sample_rate(want_rate);
                if r.sample_format() == default.sample_format() && r.channels() == default.channels() {
                    fallback = Some(cfg);
                    break;
                }
                fallback.get_or_insert(cfg);
            }
        }
        if let Some(cfg) = fallback {
            chosen = cfg;
        }
    }

    let format = chosen.sample_format();
    let mut config: StreamConfig = chosen.into();
    config.buffer_size = cpal::BufferSize::Default;
    let rate = config.sample_rate;
    shared.out_rate.store(rate, Ordering::Relaxed);

    let stream = match format {
        SampleFormat::F32 => make_stream::<f32>(&device, config, shared),
        SampleFormat::F64 => make_stream::<f64>(&device, config, shared),
        SampleFormat::I16 => make_stream::<i16>(&device, config, shared),
        SampleFormat::I32 => make_stream::<i32>(&device, config, shared),
        SampleFormat::U16 => make_stream::<u16>(&device, config, shared),
        SampleFormat::U8 => make_stream::<u8>(&device, config, shared),
        SampleFormat::I8 => make_stream::<i8>(&device, config, shared),
        f => Err(anyhow!("unsupported sample format {f}")),
    }?;
    stream.play()?;
    log::info!("audio output opened at {rate} Hz ({format})");
    Ok(Output { _stream: stream, rate })
}

fn make_stream<T>(device: &cpal::Device, config: StreamConfig, shared: Arc<Shared>) -> Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut eq = Equalizer::new(config.sample_rate, &shared.eq.lock().unwrap());
    let mut eq_version = shared.eq_version.load(Ordering::Acquire);
    let mut vis_tmp: Vec<f32> = Vec::with_capacity(VIS_SIZE);

    let callback = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        let v = shared.eq_version.load(Ordering::Acquire);
        if v != eq_version
            && let Ok(s) = shared.eq.try_lock()
        {
            eq.apply(&s);
            eq_version = v;
        }
        let vol = f32::from_bits(shared.volume.load(Ordering::Relaxed));
        let gain = vol * vol; // perceptually smoother volume curve
        let bal = f32::from_bits(shared.balance.load(Ordering::Relaxed));
        let (gl, gr) = (gain * (1.0 - bal).min(1.0), gain * (1.0 + bal).min(1.0));
        let playing = shared.playing.load(Ordering::Acquire);

        let mut produced = 0u64;
        let mut starved = false;
        vis_tmp.clear();
        {
            let mut q = if playing {
                Some(shared.queue.lock().unwrap())
            } else {
                None
            };
            for frame in data.chunks_mut(channels) {
                let (l, r) = match q.as_mut().and_then(|q| Some((q.pop_front()?, q.pop_front()?))) {
                    Some((l, r)) => {
                        produced += 1;
                        let (l, r) = eq.process(l, r);
                        // The visualizer shows the equalized signal regardless of volume.
                        if vis_tmp.len() < VIS_SIZE {
                            vis_tmp.push((l + r) * 0.5);
                        }
                        ((l * gl).clamp(-1.0, 1.0), (r * gr).clamp(-1.0, 1.0))
                    }
                    None => {
                        starved |= playing;
                        (0.0, 0.0)
                    }
                };
                if channels == 1 {
                    frame[0] = T::from_sample((l + r) * 0.5);
                } else {
                    frame[0] = T::from_sample(l);
                    frame[1] = T::from_sample(r);
                    for s in &mut frame[2..] {
                        *s = T::from_sample(0.0f32);
                    }
                }
            }
        }
        shared.frames_played.fetch_add(produced, Ordering::Relaxed);
        if starved && shared.eof.load(Ordering::Acquire) {
            // Signal end of track exactly once; the UI decides what plays next.
            shared.playing.store(false, Ordering::Release);
            shared.finished.store(true, Ordering::Release);
        }
        if !vis_tmp.is_empty()
            && let Ok(mut vis) = shared.vis.try_lock()
        {
            for &s in &vis_tmp {
                let p = vis.pos;
                vis.data[p] = s;
                vis.pos = (p + 1) % VIS_SIZE;
            }
        }
    };
    let err = |e: cpal::Error| log::warn!("audio stream error: {e}");
    Ok(device.build_output_stream(config, callback, err, None)?)
}
