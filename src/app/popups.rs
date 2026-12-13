//! Menus and small windows that are not part of the skin.

use eframe::egui::{self, Align2, Key, Ui, vec2};

use super::{DialogAction, RustampApp};
use crate::eq::EqPreset;

impl RustampApp {
    pub(super) fn options_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ui.button("Dodaj pliki…  (L)").clicked() {
            self.open_dialog(&ctx, DialogAction::AddFiles);
            ui.close();
        }
        if ui.button("Okno wideo  (W)").clicked() {
            self.toggle_video();
            ui.close();
        }
        ui.separator();
        if ui.button("Wczytaj skórkę .wsz…  (Alt+S)").clicked() {
            self.open_dialog(&ctx, DialogAction::LoadSkin);
            ui.close();
        }
        if ui.button("Skórka domyślna").clicked() {
            self.set_skin(&ctx, None);
            ui.close();
        }
        ui.separator();
        let mut eq = self.cfg.show_eq;
        if ui.checkbox(&mut eq, "Korektor  (Alt+G)").clicked() {
            self.toggle_eq(&ctx);
        }
        let mut pl = self.cfg.show_playlist;
        if ui.checkbox(&mut pl, "Playlista  (Alt+E)").clicked() {
            self.toggle_playlist(&ctx);
        }
        if ui.button("Podwójny rozmiar  (Ctrl+D)").clicked() {
            self.double_size(&ctx);
            ui.close();
        }
        if crate::hypr::available() && ui.button("Pływające okno").clicked() {
            self.make_floating();
            ui.close();
        }
        ui.separator();
        if ui.button("Zamknij").clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(super) fn popups(&mut self, ctx: &egui::Context) {
        self.preset_window(ctx);
        self.jump_window(ctx);
        self.video_window(ctx);
    }

    fn preset_window(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.preset_name.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        egui::Window::new("Zapisz preset")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                let r = ui.text_edit_singleline(&mut name);
                r.request_focus();
                save = ui.input(|i| i.key_pressed(Key::Enter)) | ui.button("Zapisz").clicked();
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
            self.notify(format!("Zapisano preset {name}"));
            self.mark_dirty();
        } else if open && !escape {
            self.preset_name = Some(name);
        }
    }

    /// Winamp's "jump to file": type, press Enter, the first match plays.
    fn jump_window(&mut self, ctx: &egui::Context) {
        let Some(mut query) = self.jump.take() else { return };
        let mut open = true;
        let mut chosen = None;
        egui::Window::new("Skocz do utworu")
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
