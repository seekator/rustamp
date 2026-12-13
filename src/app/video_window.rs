//! The separate video window.

use eframe::egui::{self, Color32, ColorImage, Key, Rect, Sense, TextureOptions, ViewportCommand, vec2};

use super::RustampApp;
use crate::audio::PlayState;
use crate::media::{self, VideoInfo};
use crate::video::Video;

#[derive(Default)]
pub struct VideoState {
    video: Option<Video>,
    texture: Option<egui::TextureHandle>,
    /// What was probed last, so each track is examined once.
    probed: Option<(std::path::PathBuf, Option<VideoInfo>)>,
    /// The user closed the window.
    pub hidden: bool,
    fullscreen: bool,
}

impl RustampApp {
    pub(super) fn toggle_video(&mut self) {
        self.video.hidden = !self.video.hidden;
    }

    /// Picture information of the current track, if it is a film that is loaded.
    fn current_video(&mut self) -> Option<(std::path::PathBuf, VideoInfo)> {
        self.engine.status().duration?;
        let path = self
            .current_track()
            .map(|t| t.path.clone())
            .filter(|p| media::is_video(p))?;
        if self.video.probed.as_ref().is_none_or(|(p, _)| *p != path) {
            let info = media::probe(&path).ok().and_then(|i| i.video);
            self.video.probed = Some((path.clone(), info));
            self.video.hidden = false;
        }
        let info = self.video.probed.as_ref()?.1.clone()?;
        Some((path, info))
    }

    pub(super) fn video_window(&mut self, ctx: &egui::Context) {
        let Some((path, info)) = self.current_video().filter(|_| !self.video.hidden) else {
            self.video.video = None;
            self.video.texture = None;
            return;
        };
        let status = self.engine.status();
        let pos = if status.state == PlayState::Stopped {
            0.0
        } else {
            self.engine.position()
        };

        if self
            .video
            .video
            .as_ref()
            .is_none_or(|v| v.path != path || v.out_of_reach(pos))
        {
            if self.video.video.as_ref().is_some_and(|v| v.path != path) {
                self.video.texture = None;
            }
            let wake = ctx.clone();
            match Video::open(&path, info.clone(), pos, move || wake.request_repaint()) {
                Ok(v) => self.video.video = Some(v),
                Err(e) => {
                    self.video.hidden = true;
                    self.notify(format!("Wideo: {e:#}"));
                    return;
                }
            }
        }
        if let Some(v) = self.video.video.as_mut()
            && let Some(frame) = v.frame_at(pos)
        {
            let size = [v.size.0 as usize, v.size.1 as usize];
            let image = ColorImage::from_rgba_premultiplied(size, &frame);
            match self.video.texture.as_mut() {
                Some(t) => t.set(image, TextureOptions::LINEAR),
                None => self.video.texture = Some(ctx.load_texture("video", image, TextureOptions::LINEAR)),
            }
        }

        // Open at the film's own size, but no larger than a comfortable window.
        let k = (960.0 / info.width as f32).min(640.0 / info.height as f32).min(1.0);
        let start = vec2((info.width as f32 * k).max(320.0), (info.height as f32 * k).max(180.0));
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let builder = egui::ViewportBuilder::default()
            .with_title(format!("{title} — Rustamp"))
            .with_app_id("rustamp-video")
            .with_inner_size(start);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("video"), builder, |ui, _| {
            let area = ui.max_rect();
            ui.painter().rect_filled(area, 0.0, Color32::BLACK);
            if let Some(tex) = &self.video.texture {
                // Letterboxed: the picture keeps its proportions in any window or tile.
                let picture = vec2(info.width as f32, info.height as f32);
                let k = (area.width() / picture.x).min(area.height() / picture.y);
                let rect = Rect::from_center_size(area.center(), picture * k);
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
            }
            let click = ui.interact(area, ui.id().with("video"), Sense::click());
            let (keys, close) = ui.input(|i| {
                let keys: Vec<Key> = i
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, .. } => Some(*key),
                        _ => None,
                    })
                    .collect();
                (keys, i.viewport().close_requested())
            });
            let mut fullscreen = self.video.fullscreen;
            if click.double_clicked() {
                fullscreen = !fullscreen;
            }
            for key in keys {
                match key {
                    Key::F => fullscreen = !fullscreen,
                    Key::Escape => fullscreen = false,
                    Key::Space | Key::C => self.engine.pause(),
                    Key::X => self.play(),
                    Key::V => self.engine.stop(),
                    Key::Z => self.prev(),
                    Key::B => self.next(false),
                    Key::W => self.video.hidden = true,
                    Key::ArrowLeft => self.seek_relative(-5.0),
                    Key::ArrowRight => self.seek_relative(5.0),
                    Key::ArrowUp => self.set_volume(self.cfg.volume + 0.05),
                    Key::ArrowDown => self.set_volume(self.cfg.volume - 0.05),
                    _ => {}
                }
            }
            if fullscreen != self.video.fullscreen {
                self.video.fullscreen = fullscreen;
                ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(fullscreen));
            }
            if close {
                self.video.hidden = true;
                self.video.fullscreen = false;
            }
        });
    }
}
