//! Menus and small windows that are not part of the skin.

use eframe::egui::{self, Align2, Key, Ui, vec2};

use super::{DialogAction, RustampApp};
use crate::eq::EqPreset;

impl RustampApp {
    pub(super) fn options_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ui.button("Add files…  (L)").clicked() {
            self.open_dialog(&ctx, DialogAction::AddFiles);
            ui.close();
        }
        if ui.button("Video window  (W)").clicked() {
            self.toggle_video();
            ui.close();
        }
        ui.separator();
        if ui.button("Load .wsz skin…  (Alt+S)").clicked() {
            self.open_dialog(&ctx, DialogAction::LoadSkin);
            ui.close();
        }
        if ui.button("Default skin").clicked() {
            self.set_skin(&ctx, None);
            ui.close();
        }
        ui.separator();
        let mut eq = self.cfg.show_eq;
        if ui.checkbox(&mut eq, "Equalizer  (Alt+G)").clicked() {
            self.toggle_eq(&ctx);
        }
        let mut pl = self.cfg.show_playlist;
        if ui.checkbox(&mut pl, "Playlist  (Alt+E)").clicked() {
            self.toggle_playlist(&ctx);
        }
        let mut on_top = self.cfg.always_on_top;
        if ui.checkbox(&mut on_top, "Always on top  (Ctrl+T)").clicked() {
            self.toggle_always_on_top(&ctx);
        }
        if ui.button("Double size  (Ctrl+D)").clicked() {
            self.double_size(&ctx);
            ui.close();
        }
        if crate::hypr::available() && ui.button("Floating window").clicked() {
            self.make_floating();
            ui.close();
        }
        ui.separator();
        if ui.button("Quit").clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn popups(&mut self, ctx: &egui::Context) {
        self.preset_window(ctx);
        self.jump_window(ctx);
        self.info_window(ctx);
        self.video_window(ctx);
    }

    fn preset_window(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.preset_name.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        egui::Window::new("Save preset")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                let r = ui.text_edit_singleline(&mut name);
                r.request_focus();
                save = ui.input(|i| i.key_pressed(Key::Enter)) | ui.button("Save").clicked();
            });
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        if save && !name.trim().is_empty() {
            let name = name.trim().to_string();
            self.cfg.custom_presets.retain(|p| p.name != name);
            self.cfg.custom_presets.push(EqPreset {
                name: name.clone(),
                preamp_db: self.cfg.eq.preamp_db,
                gains_db: self.cfg.eq.gains_db,
            });
            self.notify(format!("Preset saved: {name}"));
            self.mark_dirty();
        } else if open && !escape {
            self.preset_name = Some(name);
        }
    }

    /// Winamp's "jump to file": type, press Enter, the first match plays.
    /// Clutterbar I: details of the current track (or the selected one, or the first).
    fn info_window(&mut self, ctx: &egui::Context) {
        if !self.info_open {
            return;
        }
        let index = self
            .current_index()
            .or_else(|| self.entries.iter().position(|e| self.selected.contains(&e.id)))
            .or((!self.entries.is_empty()).then_some(0));
        let track = index.map(|i| self.entries[i].track.clone());
        let status = self.engine.status();
        let playing_this =
            index.is_some() && index == self.current_index() && status.state != crate::audio::PlayState::Stopped;
        let mut open = true;
        let mut copy = None;
        egui::Window::new("File info")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width((ui.ctx().content_rect().width() - 40.0).clamp(200.0, 420.0));
                let Some(t) = &track else {
                    ui.label("The playlist is empty.");
                    return;
                };
                egui::Grid::new("file-info")
                    .num_columns(2)
                    .spacing([10.0, 4.0])
                    .show(ui, |ui| {
                        let mut row = |name: &str, value: String| {
                            ui.strong(name);
                            ui.label(value);
                            ui.end_row();
                        };
                        row("Title", t.title.clone().unwrap_or_else(|| t.display_name()));
                        if let Some(a) = &t.artist {
                            row("Artist", a.clone());
                        }
                        if let Some(a) = &t.album {
                            row("Album", a.clone());
                        }
                        if let Some(d) = t.duration.or(if playing_this { status.duration } else { None }) {
                            row("Length", super::fmt_time(d));
                        }
                        if playing_this && !status.info.is_empty() {
                            let kbps = status.kbps.map(|k| format!(" · {k} kbps")).unwrap_or_default();
                            row("Format", format!("{}{kbps}", status.info));
                        }
                    });
                ui.separator();
                ui.add(egui::Label::new(t.path.display().to_string()).wrap());
                ui.horizontal(|ui| {
                    if ui.button("Copy path").clicked() {
                        copy = Some(t.path.display().to_string());
                    }
                    #[cfg(target_os = "macos")]
                    if ui.button("Show in Finder").clicked() {
                        let _ = std::process::Command::new("open").arg("-R").arg(&t.path).spawn();
                    }
                });
            });
        if let Some(text) = copy {
            ctx.copy_text(text);
            self.notify("Path copied".into());
        }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.info_open = false;
        }
    }

    fn jump_window(&mut self, ctx: &egui::Context) {
        let Some(mut query) = self.jump.take() else { return };
        let mut open = true;
        let mut chosen = None;
        egui::Window::new("Jump to track")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width((ui.ctx().content_rect().width() - 40.0).clamp(200.0, 420.0));
                ui.text_edit_singleline(&mut query).request_focus();
                let q = query.to_lowercase();
                let matches: Vec<(u64, String)> = self
                    .entries
                    .iter()
                    .map(|e| (e.id, e.track.display_name()))
                    .filter(|(_, n)| n.to_lowercase().contains(&q))
                    .take(200)
                    .collect();
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    chosen = matches.first().map(|m| m.0);
                }
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                    for (id, name) in &matches {
                        if ui.button(name).clicked() {
                            chosen = Some(*id);
                        }
                    }
                });
            });
        if let Some(id) = chosen {
            self.play_id(id);
        } else if open && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.jump = Some(query);
        }
    }
}
