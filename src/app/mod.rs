//! Application state: playlist, transport and dialogs. Drawing lives in the
//! submodules.

mod canvas;
mod equalizer;
mod main_window;
mod playlist_window;
mod popups;
mod video_window;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Ui, vec2};
use rand::RngExt;

use crate::audio::{Engine, PlayState};
use crate::config::{Config, Repeat};
use crate::playlist::{self, Meta, PLAYLIST_EXTENSIONS, Track};
use crate::skin::Skin;
use crate::vis::Visualizer;
use canvas::{Canvas, Textures};

/// Width of every classic window, and height of the main and equalizer windows, in skin pixels.
pub const WIDTH: f32 = 275.0;
pub const PANE: f32 = 116.0;

struct Entry {
    id: u64,
    track: Track,
}

#[derive(Clone, Copy, PartialEq)]
enum DialogAction {
    AddFiles,
    AddFolder,
    Import,
    Export,
    LoadSkin,
}

#[derive(Clone, Copy)]
enum SortKey {
    Title,
    Artist,
    Path,
    Duration,
}

pub struct RustampApp {
    engine: Engine,
    cfg: Config,
    entries: Vec<Entry>,
    next_id: u64,
    current: Option<u64>,
    selected: HashSet<u64>,
    anchor: Option<u64>,
    history: Vec<u64>,
    scroll_to_current: bool,
    /// First visible playlist row.
    scroll: f32,
    drag_row: Option<usize>,

    meta_tx: Sender<PathBuf>,
    meta_rx: Receiver<(PathBuf, Meta)>,
    dialog_tx: Sender<(DialogAction, Vec<PathBuf>)>,
    dialog_rx: Receiver<(DialogAction, Vec<PathBuf>)>,
    dialog_open: bool,

    video: video_window::VideoState,

    textures: Arc<Textures>,
    vis: Visualizer,
    last_frame: Instant,
    seek_drag: Option<f32>,
    message: Option<(String, Instant)>,
    failed_in_row: usize,
    preset_name: Option<String>,
    /// Track the equalizer was last set up for, and the normal setting at that moment.
    eq_track: Option<String>,
    eq_at_load: crate::eq::EqSettings,
    /// Text of the "jump to track" box while it is open.
    jump: Option<String>,
    /// Clutterbar I: the file info window is open.
    info_open: bool,
    dirty_since: Option<Instant>,
    /// Until then a resize request is pending and the window size is not yet meaningful.
    resizing_until: Instant,
}

impl RustampApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config, args: Vec<PathBuf>, enqueue: bool) -> Self {
        setup_style(&cc.egui_ctx);
        let engine = Engine::new(cfg.volume, cfg.balance, cfg.eq.clone());

        // Background tag reader so huge playlists never block the UI.
        let (meta_tx, job_rx) = mpsc::channel::<PathBuf>();
        let (res_tx, meta_rx) = mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::Builder::new()
            .name("rustamp-tags".into())
            .spawn(move || {
                for path in job_rx {
                    let meta = playlist::read_meta(&path);
                    if res_tx.send((path, meta)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .expect("failed to spawn tag thread");

        let mut skin_error = None;
        let skin = match &cfg.skin {
            Some(p) => Skin::load(p).unwrap_or_else(|e| {
                skin_error = Some(format!("Skin: {e:#}"));
                crate::skin_default::build()
            }),
            None => crate::skin_default::build(),
        };
        let (dialog_tx, dialog_rx) = mpsc::channel();
        let mut app = Self {
            textures: Arc::new(Textures::new(&cc.egui_ctx, skin)),
            engine,
            entries: Vec::new(),
            next_id: 1,
            current: None,
            selected: HashSet::new(),
            anchor: None,
            history: Vec::new(),
            scroll_to_current: true,
            scroll: 0.0,
            drag_row: None,
            meta_tx,
            meta_rx,
            dialog_tx,
            dialog_rx,
            dialog_open: false,
            video: Default::default(),
            vis: Visualizer::new(),
            last_frame: Instant::now(),
            seek_drag: None,
            message: None,
            failed_in_row: 0,
            preset_name: None,
            eq_track: None,
            eq_at_load: cfg.eq.clone(),
            jump: None,
            info_open: false,
            dirty_since: None,
            resizing_until: Instant::now() + Duration::from_millis(800),
            cfg,
        };
        if let Some(e) = skin_error {
            app.notify(e);
        }

        let mut saved = std::mem::take(&mut app.cfg.playlist);
        // Entries left over from the removed Spotify support.
        saved.retain(|t| !t.path.to_string_lossy().starts_with("spotify:"));
        let saved_current = app.cfg.current;
        app.add_tracks(saved);
        app.current = saved_current.and_then(|i| app.entries.get(i)).map(|e| e.id);

        if !args.is_empty() {
            if !enqueue {
                app.clear_playlist();
            }
            let first_new = app.entries.len();
            let tracks: Vec<Track> = args.iter().flat_map(|p| playlist::expand_path(p)).collect();
            app.add_tracks(tracks);
            if let Some(e) = app.entries.get(first_new) {
                let id = e.id;
                app.play_id(id);
            }
        } else if let Some(track) = app.current_track() {
            // Restore the last audio track (paused at the start) so Play continues where we left
            // off. A video would open its window, so it loads only when asked to play.
            if !crate::media::is_video(&track.path) {
                app.engine.load(track.path.clone(), false);
            }
        }
        app
    }

    // ---------------------------------------------------------------------------------------
    // Playlist management
    // ---------------------------------------------------------------------------------------

    fn add_tracks(&mut self, tracks: Vec<Track>) {
        for track in tracks {
            if !track.meta_loaded {
                let _ = self.meta_tx.send(track.path.clone());
            }
            self.entries.push(Entry {
                id: self.next_id,
                track,
            });
            self.next_id += 1;
        }
        self.mark_dirty();
    }

    fn add_paths(&mut self, paths: &[PathBuf]) {
        let tracks: Vec<Track> = paths.iter().flat_map(|p| playlist::expand_path(p)).collect();
        let n = tracks.len();
        self.add_tracks(tracks);
        self.notify(format!("Tracks added: {n}"));
    }

    fn clear_playlist(&mut self) {
        self.entries.clear();
        self.selected.clear();
        self.history.clear();
        self.current = None;
        self.anchor = None;
        self.mark_dirty();
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    fn current_index(&self) -> Option<usize> {
        self.current.and_then(|id| self.index_of(id))
    }

    fn current_track(&self) -> Option<&Track> {
        self.current_index().map(|i| &self.entries[i].track)
    }

    fn remove_selected(&mut self) {
        let sel = std::mem::take(&mut self.selected);
        self.entries.retain(|e| !sel.contains(&e.id));
        self.mark_dirty();
    }

    fn remove_missing(&mut self) {
        let before = self.entries.len();
        self.entries.retain(|e| e.track.path.exists());
        let removed = before - self.entries.len();
        self.notify(format!("Missing removed: {removed}"));
        self.mark_dirty();
    }

    fn sort(&mut self, key: SortKey) {
        let lower = |s: &Option<String>| s.as_deref().unwrap_or("").to_lowercase();
        match key {
            SortKey::Title => self.entries.sort_by_key(|e| e.track.display_name().to_lowercase()),
            SortKey::Artist => self.entries.sort_by(|a, b| {
                (lower(&a.track.artist), lower(&a.track.album), &a.track.path).cmp(&(
                    lower(&b.track.artist),
                    lower(&b.track.album),
                    &b.track.path,
                ))
            }),
            SortKey::Path => self.entries.sort_by(|a, b| a.track.path.cmp(&b.track.path)),
            SortKey::Duration => self.entries.sort_by(|a, b| {
                a.track
                    .duration
                    .unwrap_or(0.0)
                    .total_cmp(&b.track.duration.unwrap_or(0.0))
            }),
        }
        self.mark_dirty();
    }

    fn shuffle_list(&mut self) {
        let mut rng = rand::rng();
        for i in (1..self.entries.len()).rev() {
            let j = rng.random_range(0..=i);
            self.entries.swap(i, j);
        }
        self.mark_dirty();
    }

    fn move_selected(&mut self, delta: i32) {
        if self.selected.is_empty() {
            return;
        }
        let n = self.entries.len();
        let idx: Vec<usize> = (0..n)
            .filter(|&i| self.selected.contains(&self.entries[i].id))
            .collect();
        if delta < 0 {
            if idx[0] == 0 {
                return;
            }
            for &i in &idx {
                self.entries.swap(i, i - 1);
            }
        } else {
            if *idx.last().unwrap() + 1 >= n {
                return;
            }
            for &i in idx.iter().rev() {
                self.entries.swap(i, i + 1);
            }
        }
        self.mark_dirty();
    }

    fn apply_meta(&mut self) {
        let mut any = false;
        while let Ok((path, meta)) = self.meta_rx.try_recv() {
            for e in self
                .entries
                .iter_mut()
                .filter(|e| e.track.path == path && !e.track.meta_loaded)
            {
                let t = &mut e.track;
                t.meta_loaded = true;
                t.title = meta.title.clone().or(t.title.take());
                t.artist = meta.artist.clone().or(t.artist.take());
                t.album = meta.album.clone().or(t.album.take());
                t.duration = meta.duration.or(t.duration);
                any = true;
            }
        }
        if any {
            self.mark_dirty();
        }
    }

    // ---------------------------------------------------------------------------------------
    // Transport
    // ---------------------------------------------------------------------------------------

    fn play_id(&mut self, id: u64) {
        let Some(i) = self.index_of(id) else { return };
        if let Some(cur) = self.current.filter(|&c| c != id) {
            self.history.push(cur);
            if self.history.len() > 500 {
                self.history.remove(0);
            }
        }
        self.current = Some(id);
        self.scroll_to_current = true;
        self.engine.load(self.entries[i].track.path.clone(), true);
        self.mark_dirty();
    }

    fn play(&mut self) {
        match self.engine.status().state {
            PlayState::Paused => self.engine.pause(),
            PlayState::Playing => self.engine.seek(0.0),
            PlayState::Stopped => {
                let id = self
                    .current
                    .filter(|&id| self.index_of(id).is_some())
                    .or_else(|| self.selected.iter().copied().find(|id| self.index_of(*id).is_some()))
                    .or_else(|| self.entries.first().map(|e| e.id));
                if let Some(id) = id {
                    if self.current == Some(id) && self.engine.status().duration.is_some() {
                        self.engine.play();
                    } else {
                        self.play_id(id);
                    }
                }
            }
        }
    }

    fn next_id(&self, auto: bool) -> Option<u64> {
        let n = self.entries.len();
        if n == 0 {
            return None;
        }
        let cur = self.current_index();
        if auto && self.cfg.repeat == Repeat::One {
            return cur.map(|i| self.entries[i].id);
        }
        if self.cfg.shuffle && n > 1 {
            let mut rng = rand::rng();
            loop {
                let i = rng.random_range(0..n);
                if Some(i) != cur {
                    return Some(self.entries[i].id);
                }
            }
        }
        match cur {
            Some(i) if i + 1 < n => Some(self.entries[i + 1].id),
            Some(_) if self.cfg.repeat == Repeat::All || !auto => Some(self.entries[0].id),
            Some(_) => None,
            None => Some(self.entries[0].id),
        }
    }

    fn next(&mut self, auto: bool) {
        match self.next_id(auto) {
            Some(id) if auto && Some(id) == self.current => {
                // Repeat one: restart without touching history.
                self.engine.seek(0.0);
                self.engine.play();
            }
            Some(id) => self.play_id(id),
            None => self.engine.stop(),
        }
    }

    fn prev(&mut self) {
        if self.engine.position() > 3.0 {
            self.engine.seek(0.0);
            return;
        }
        if self.cfg.shuffle {
            while let Some(id) = self.history.pop() {
                if self.index_of(id).is_some() {
                    self.current = Some(id);
                    if let Some(i) = self.index_of(id) {
                        self.engine.load(self.entries[i].track.path.clone(), true);
                        self.scroll_to_current = true;
                    }
                    return;
                }
            }
        }
        let n = self.entries.len();
        if n == 0 {
            return;
        }
        let i = match self.current_index() {
            Some(0) | None => n - 1,
            Some(i) => i - 1,
        };
        let id = self.entries[i].id;
        self.play_id(id);
    }

    fn seek_relative(&mut self, delta: f64) {
        let st = self.engine.status();
        if st.state == PlayState::Stopped {
            return;
        }
        let mut pos = self.engine.position() + delta;
        if let Some(d) = st.duration {
            pos = pos.min(d - 0.5);
        }
        self.engine.seek(pos.max(0.0));
    }

    fn set_volume(&mut self, v: f32) {
        self.cfg.volume = v.clamp(0.0, 1.0);
        self.engine.set_volume(self.cfg.volume);
        self.mark_dirty();
    }

    // ---------------------------------------------------------------------------------------
    // Dialogs, skins and persistence
    // ---------------------------------------------------------------------------------------

    /// Opens the desktop's native file chooser (XDG portal) without blocking playback.
    fn open_dialog(&mut self, ctx: &egui::Context, action: DialogAction) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let start = self
            .cfg
            .last_dir
            .clone()
            .filter(|d| d.is_dir())
            .or_else(dirs::audio_dir)
            .or_else(dirs::home_dir);
        let tx = self.dialog_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut d = rfd::FileDialog::new();
            if let Some(dir) = start {
                d = d.set_directory(dir);
            }
            let picked: Vec<PathBuf> = match action {
                DialogAction::AddFiles => d
                    .set_title("Add files")
                    .add_filter("Music and video", &playlist::media_extensions())
                    .add_filter("Playlists", PLAYLIST_EXTENSIONS)
                    .pick_files()
                    .unwrap_or_default(),
                DialogAction::AddFolder => d.set_title("Add folder").pick_folder().into_iter().collect(),
                DialogAction::Import => d
                    .set_title("Load playlist")
                    .add_filter("Playlists", PLAYLIST_EXTENSIONS)
                    .pick_file()
                    .into_iter()
                    .collect(),
                DialogAction::Export => d
                    .set_title("Save playlist")
                    .set_file_name("playlist.m3u8")
                    .add_filter("Playlists", PLAYLIST_EXTENSIONS)
                    .save_file()
                    .into_iter()
                    .collect(),
                DialogAction::LoadSkin => d
                    .set_title("Load skin")
                    .add_filter("Winamp skins", &["wsz", "zip"])
                    .pick_file()
                    .into_iter()
                    .collect(),
            };
            let _ = tx.send((action, picked));
            ctx.request_repaint();
        });
    }

    fn handle_dialog(&mut self, ctx: &egui::Context) {
        let Ok((action, picked)) = self.dialog_rx.try_recv() else {
            return;
        };
        self.dialog_open = false;
        let Some(first) = picked.first() else { return };
        self.cfg.last_dir = if first.is_dir() {
            Some(first.clone())
        } else {
            first.parent().map(Path::to_path_buf)
        };
        match action {
            DialogAction::AddFiles | DialogAction::AddFolder => self.add_paths(&picked),
            DialogAction::Import => match playlist::import(first) {
                Ok(tracks) => {
                    self.clear_playlist();
                    self.add_tracks(tracks);
                }
                Err(e) => self.notify(format!("Error: {e:#}")),
            },
            DialogAction::Export => {
                let tracks: Vec<Track> = self.entries.iter().map(|e| e.track.clone()).collect();
                match playlist::export(first, &tracks) {
                    Ok(p) => self.notify(format!("Saved {}", p.display())),
                    Err(e) => self.notify(format!("Error: {e:#}")),
                }
            }
            DialogAction::LoadSkin => self.set_skin(ctx, Some(first.clone())),
        }
    }

    fn set_skin(&mut self, ctx: &egui::Context, path: Option<PathBuf>) {
        let skin = match &path {
            Some(p) => match Skin::load(p) {
                Ok(s) => s,
                Err(e) => return self.notify(format!("Skin: {e:#}")),
            },
            None => crate::skin_default::build(),
        };
        self.textures = Arc::new(Textures::new(ctx, skin));
        self.cfg.skin = path;
        self.mark_dirty();
    }

    fn notify(&mut self, msg: String) {
        log::info!("{msg}");
        self.message = Some((msg, Instant::now()));
    }

    fn mark_dirty(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    fn save_config(&mut self) {
        self.cfg.playlist = self.entries.iter().map(|e| e.track.clone()).collect();
        self.cfg.current = self.current_index();
        self.cfg.save();
        self.cfg.playlist.clear();
        self.dirty_since = None;
    }

    // ---------------------------------------------------------------------------------------
    // Window geometry
    // ---------------------------------------------------------------------------------------

    /// Asks the window manager for a window that exactly fits the visible panes. Tiling
    /// compositors ignore this for tiled windows; the layout then scales to the tile.
    fn request_size(&mut self, ctx: &egui::Context, scale: f32) {
        let size = window_size(&self.cfg, scale);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        // hyprctl works in logical pixels, which is what egui points are at zoom 1.
        crate::hypr::resize(size.x.round() as u32, size.y.round() as u32);
        self.cfg.scale = scale;
        self.resizing_until = Instant::now() + Duration::from_millis(500);
        self.mark_dirty();
    }

    /// Turns a tiled player window back into a floating one of the right size (Hyprland).
    fn make_floating(&mut self) {
        let size = window_size(&self.cfg, self.cfg.scale);
        crate::hypr::float(size.x.round() as u32, size.y.round() as u32);
        self.resizing_until = Instant::now() + Duration::from_secs(1);
    }

    fn toggle_eq(&mut self, ctx: &egui::Context) {
        self.cfg.show_eq = !self.cfg.show_eq;
        self.request_size(ctx, self.cfg.scale);
    }

    fn toggle_playlist(&mut self, ctx: &egui::Context) {
        self.cfg.show_playlist = !self.cfg.show_playlist;
        self.request_size(ctx, self.cfg.scale);
    }

    fn double_size(&mut self, ctx: &egui::Context) {
        let s = if self.cfg.scale < 1.9 { 2.5 } else { 1.25 };
        self.request_size(ctx, s);
    }

    // ---------------------------------------------------------------------------------------
    // Input
    // ---------------------------------------------------------------------------------------

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.preset_name.is_some() || self.jump.is_some() {
            return;
        }
        let (keys, mods) = ctx.input(|i| {
            let keys: Vec<Key> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, .. } => Some(*key),
                    _ => None,
                })
                .collect();
            (keys, i.modifiers)
        });
        for key in keys {
            match key {
                Key::Z => self.prev(),
                Key::X => self.play(),
                Key::C => self.engine.pause(),
                Key::V if !mods.ctrl => self.engine.stop(),
                Key::B => self.next(false),
                Key::L if mods.ctrl => self.open_dialog(ctx, DialogAction::Import),
                Key::L if mods.shift => self.open_dialog(ctx, DialogAction::AddFolder),
                Key::L => self.open_dialog(ctx, DialogAction::AddFiles),
                Key::S if mods.ctrl => self.open_dialog(ctx, DialogAction::Export),
                Key::S if mods.alt => self.open_dialog(ctx, DialogAction::LoadSkin),
                Key::S => {
                    self.cfg.shuffle = !self.cfg.shuffle;
                    self.mark_dirty();
                }
                Key::R => self.cycle_repeat(),
                Key::J => self.jump = Some(String::new()),
                Key::W => self.toggle_video(),
                Key::D if mods.ctrl => self.double_size(ctx),
                Key::T if mods.ctrl => self.toggle_always_on_top(ctx),
                Key::G if mods.alt => self.toggle_eq(ctx),
                Key::E if mods.alt => self.toggle_playlist(ctx),
                Key::Plus | Key::Equals if mods.ctrl => self.request_size(ctx, (self.cfg.scale + 0.25).min(4.0)),
                Key::Minus if mods.ctrl => self.request_size(ctx, (self.cfg.scale - 0.25).max(1.0)),
                Key::A if mods.ctrl => self.selected = self.entries.iter().map(|e| e.id).collect(),
                Key::ArrowLeft => self.seek_relative(-5.0),
                Key::ArrowRight => self.seek_relative(5.0),
                Key::ArrowUp if mods.ctrl || mods.alt => self.move_selected(-1),
                Key::ArrowDown if mods.ctrl || mods.alt => self.move_selected(1),
                Key::ArrowUp => self.set_volume(self.cfg.volume + 0.05),
                Key::ArrowDown => self.set_volume(self.cfg.volume - 0.05),
                Key::Delete => self.remove_selected(),
                Key::Enter => {
                    let first = self
                        .entries
                        .iter()
                        .find(|e| self.selected.contains(&e.id))
                        .map(|e| e.id);
                    if let Some(id) = first {
                        self.play_id(id);
                    }
                }
                _ => {}
            }
        }
    }

    fn cycle_repeat(&mut self) {
        self.cfg.repeat = match self.cfg.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.mark_dirty();
    }

    /// Draws the visible panes scaled as one block, so proportions hold in any window shape.
    fn draw(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let ctx = ui.ctx().clone();
        let eq_h = if self.cfg.show_eq { PANE } else { 0.0 };
        let top = PANE + eq_h;
        let min_h = top + if self.cfg.show_playlist { PANE } else { 0.0 };
        let ppp = ctx.pixels_per_point();
        // The chosen size is a maximum: a bigger window only makes the playlist taller, a smaller
        // one shrinks the whole player so that it still fits.
        let mut s = self
            .cfg
            .scale
            .min(area.width() / WIDTH)
            .min(area.height() / min_h)
            .max(0.25);
        // Exact whole-pixel scales keep the pixel art even.
        if (s * ppp - (s * ppp).round()).abs() < 0.02 {
            s = (s * ppp).round() / ppp;
        }
        let pl_h = if self.cfg.show_playlist {
            ((area.height() / s + 0.01).floor() - top).max(PANE)
        } else {
            0.0
        };
        let total = top + pl_h;
        let snap = |v: f32| (v * ppp).round() / ppp;
        let origin = egui::pos2(
            area.min.x + snap(((area.width() - WIDTH * s) / 2.0).max(0.0)),
            area.min.y + snap(((area.height() - total * s) / 2.0).max(0.0)),
        );

        // Remember the playlist height, but not the one a tile imposes (a tile is not our width).
        let own_window = (area.width() - WIDTH * s).abs() < 2.0;
        if Instant::now() > self.resizing_until
            && own_window
            && self.cfg.show_playlist
            && self.cfg.playlist_height != pl_h
        {
            self.cfg.playlist_height = pl_h;
            self.mark_dirty();
        }

        let textures = self.textures.clone();
        let mut c = Canvas::new(ui, &textures, origin, s);
        self.main_window(&mut c);
        if self.cfg.show_eq {
            c.origin.y += PANE * s;
            self.equalizer(&mut c);
            c.origin.y -= PANE * s;
        }
        if self.cfg.show_playlist {
            c.origin.y += top * s;
            self.playlist_window(&mut c, pl_h);
        }
    }
}

impl eframe::App for RustampApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;

        self.apply_meta();

        // Playback events from the engine.
        if self.engine.take_finished() {
            self.failed_in_row = 0;
            self.next(true);
        }
        if let Some(err) = self.engine.take_error() {
            // A sound device problem would repeat for every track: do not skip through the list.
            let global = err.starts_with("audio output");
            self.notify(format!("Error: {err}"));
            self.failed_in_row += 1;
            // Skip unplayable files, but never loop forever over a broken playlist.
            if !global && self.failed_in_row < self.entries.len().min(20) {
                self.next(true);
            }
        } else if self.engine.status().state == PlayState::Playing {
            self.failed_in_row = 0;
        }

        // Drag & drop.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(&dropped);
        }

        self.follow_track_eq();
        self.handle_keys(&ctx);
        self.handle_dialog(&ctx);

        let status = self.engine.status();
        let playing = status.state == PlayState::Playing;
        self.engine.visual_samples(&mut self.vis.samples);
        self.vis.update(status.output_rate, dt, playing);

        let title = match self.current_track() {
            Some(t) if status.state != PlayState::Stopped => format!("{} — Rustamp", t.display_name()),
            _ => "Rustamp".to_string(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        self.draw(ui);
        self.popups(&ctx);

        if self.dirty_since.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
            self.save_config();
        }

        // A playing film needs the repaints even with the visualizer off.
        let animating = playing || self.vis.peaks.iter().any(|&p| p > 0.0);
        ctx.request_repaint_after(if animating {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(250)
        });
    }

    /// Fully transparent: whatever the panes do not cover shows the desktop, with no frame.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_config();
    }
}

pub fn window_size(cfg: &Config, scale: f32) -> egui::Vec2 {
    let mut h = PANE;
    if cfg.show_eq {
        h += PANE;
    }
    if cfg.show_playlist {
        h += cfg.playlist_height.max(PANE);
    }
    vec2(WIDTH * scale, h * scale)
}

fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    // Ctrl +/- resizes the player instead of zooming the interface.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|style| {
        style.interaction.selectable_labels = false;
    });
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
