//! The 275×116 equalizer window.

use eframe::egui::{self, Sense, ViewportCommand};

use super::canvas::Canvas;
use super::{RustampApp, WIDTH};
use crate::eq::{self, BANDS, MAX_DB};
use crate::skin::Sheet;

impl RustampApp {
    pub(super) fn equalizer(&mut self, c: &mut Canvas) {
        let ctx = c.ui.ctx().clone();
        let mut changed = false;

        c.sprite(Sheet::EqMain, (0, 0, 275, 116), 0.0, 0.0);
        let focused = ctx.input(|i| i.focused);
        c.sprite(Sheet::EqMain, (0, if focused { 134 } else { 149 }, 275, 14), 0.0, 0.0);
        let bar = c.hit("eq-title", 0.0, 0.0, WIDTH, 14.0, Sense::click_and_drag());
        if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if c.button("eq-close", Sheet::EqMain, (0, 116), (0, 125), (9, 9), 264.0, 3.0)
            .clicked()
        {
            self.toggle_eq(&ctx);
        }

        let on = self.cfg.eq.enabled;
        let (n, p) = if on { (69, 187) } else { (10, 128) };
        if c.button("eq-on", Sheet::EqMain, (n, 119), (p, 119), (26, 12), 14.0, 18.0)
            .clicked()
        {
            self.cfg.eq.enabled = !on;
            changed = true;
        }
        let auto = self.cfg.eq_auto;
        let (n, p) = if auto { (95, 213) } else { (36, 154) };
        if c.button("eq-auto", Sheet::EqMain, (n, 119), (p, 119), (32, 12), 40.0, 18.0)
            .clicked()
        {
            self.cfg.eq_auto = !auto;
            self.load_track_eq();
            self.notify(if auto { "AUTO wyłączone" } else { "AUTO włączone" }.into());
        }
        let presets = c.button(
            "eq-presets",
            Sheet::EqMain,
            (224, 164),
            (224, 176),
            (44, 12),
            217.0,
            18.0,
        );
        egui::Popup::menu(&presets).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().content_rect().height() - 40.0).max(120.0))
                .show(ui, |ui| {
                    let track = self.eq_track.clone();
                    if ui
                        .add_enabled(track.is_some(), egui::Button::new("Zapisz dla tego utworu"))
                        .clicked()
                    {
                        self.save_track_eq();
                        ui.close();
                    }
                    if track.is_some_and(|t| self.cfg.track_eq.contains_key(&t))
                        && ui.button("Usuń ustawienie utworu").clicked()
                    {
                        self.forget_track_eq();
                        ui.close();
                    }
                    ui.separator();
                    for p in eq::builtin_presets() {
                        if ui.button(&p.name).clicked() {
                            self.apply_preset(&p);
                            changed = true;
                            ui.close();
                        }
                    }
                    if !self.cfg.custom_presets.is_empty() {
                        ui.separator();
                        let mut delete = None;
                        for (i, p) in self.cfg.custom_presets.clone().iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui.button(&p.name).clicked() {
                                    self.apply_preset(p);
                                    changed = true;
                                    ui.close();
                                }
                                if ui.small_button("✖").on_hover_text("Usuń preset").clicked() {
                                    delete = Some(i);
                                }
                            });
                        }
                        if let Some(i) = delete {
                            self.cfg.custom_presets.remove(i);
                            self.mark_dirty();
                        }
                    }
                    ui.separator();
                    if ui.button("Zapisz bieżące jako…").clicked() {
                        self.preset_name = Some(String::new());
                        ui.close();
                    }
                });
        });

        changed |= eq_slider(c, "preamp", 21.0, &mut self.cfg.eq.preamp_db);
        for (i, (label, gain)) in eq::LABELS.iter().zip(&mut self.cfg.eq.gains_db).enumerate() {
            changed |= eq_slider(c, label, 78.0 + i as f32 * 18.0, gain);
        }
        // Clicking the dB labels sets all bands at once.
        for (y, v, id) in [(36.0, MAX_DB, "max"), (64.0, 0.0, "zero"), (92.0, -MAX_DB, "min")] {
            if c.hit(id, 42.0, y, 22.0, 9.0, Sense::click()).clicked() {
                self.cfg.eq.gains_db = [v; BANDS];
                changed = true;
            }
        }
        self.eq_graph(c);

        if changed {
            self.engine.set_eq(&self.cfg.eq);
            self.mark_dirty();
        }
    }

    /// Called every frame: reacts to a change of the current track.
    pub(super) fn follow_track_eq(&mut self) {
        let track = self.current_track().map(|t| t.path.to_string_lossy().into_owned());
        if track != self.eq_track {
            self.eq_track = track;
            self.load_track_eq();
        }
    }

    fn load_track_eq(&mut self) {
        self.eq_at_load = self.cfg.eq_normal.clone().unwrap_or_else(|| self.cfg.eq.clone());
        self.cfg.apply_track_eq(self.eq_track.as_deref());
        self.engine.set_eq(&self.cfg.eq);
        self.mark_dirty();
    }

    fn save_track_eq(&mut self) {
        let Some(track) = self.eq_track.clone() else { return };
        self.cfg.track_eq.insert(track, self.cfg.eq.clone());
        if self.cfg.eq_auto {
            // The sliders were moved for this track: the next one gets what was there before.
            self.cfg.eq_normal.get_or_insert_with(|| self.eq_at_load.clone());
            self.notify("Zapisano korektor dla utworu".into());
        } else {
            self.notify("Zapisano dla utworu (włącz AUTO)".into());
        }
        self.mark_dirty();
    }

    fn forget_track_eq(&mut self) {
        let Some(track) = self.eq_track.clone() else { return };
        self.cfg.track_eq.remove(&track);
        self.load_track_eq();
        self.notify("Usunięto ustawienie utworu".into());
    }

    fn apply_preset(&mut self, p: &eq::EqPreset) {
        self.cfg.eq.gains_db = p.gains_db;
        self.cfg.eq.preamp_db = p.preamp_db;
        self.cfg.eq.enabled = true;
        self.notify(format!("Preset: {}", p.name));
    }

    fn eq_graph(&self, c: &Canvas) {
        let (x0, y0) = (86.0, 17.0);
        c.sprite(Sheet::EqMain, (0, 294, 113, 19), x0, y0);
        let to_y = |db: f32| (9.0 - db / MAX_DB * 9.0).round().clamp(0.0, 18.0);
        c.sprite(Sheet::EqMain, (0, 314, 113, 1), x0, y0 + to_y(self.cfg.eq.preamp_db));
        // Catmull-Rom curve through the band gains.
        let g = &self.cfg.eq.gains_db;
        let mut last: Option<i32> = None;
        for x in 0..109 {
            let t = x as f32 / 108.0 * (BANDS - 1) as f32;
            let i = (t as usize).min(BANDS - 2);
            let f = t - i as f32;
            let p0 = g[i.saturating_sub(1)];
            let (p1, p2) = (g[i], g[i + 1]);
            let p3 = g[(i + 2).min(BANDS - 1)];
            let v = 0.5
                * (2.0 * p1
                    + (-p0 + p2) * f
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f
                    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f * f * f);
            let y = to_y(v) as i32;
            let prev = last.unwrap_or(y);
            last = Some(y);
            for yy in y.min(prev + 1)..=y.max(prev - 1) {
                c.fill(
                    x0 + 2.0 + x as f32,
                    y0 + yy as f32,
                    1.0,
                    1.0,
                    c.tex.eq_line[yy.clamp(0, 18) as usize],
                );
            }
        }
    }
}

/// One vertical ±12 dB slider at (`x`, 38). Double click resets it.
fn eq_slider(c: &mut Canvas, id: &str, x: f32, value: &mut f32) -> bool {
    let old = *value;
    let r = c.hit(("eq-band", id), x, 38.0, 14.0, 63.0, Sense::click_and_drag());
    if r.double_clicked() {
        *value = 0.0;
    } else if let Some(p) = r.interact_pointer_pos()
        && (r.dragged() || r.is_pointer_button_down_on())
    {
        let y = (p.y - c.rect(x, 38.0, 14.0, 63.0).min.y) / c.s;
        let f = 1.0 - ((y - 5.5) / 52.0).clamp(0.0, 1.0);
        let v = -MAX_DB + f * 2.0 * MAX_DB;
        // Snap to the centre line.
        *value = if v.abs() < 0.8 { 0.0 } else { (v * 10.0).round() / 10.0 };
    }
    if r.hovered() {
        let wheel = c.ui.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0.0 {
            *value = (*value + wheel.signum() * 0.5).clamp(-MAX_DB, MAX_DB);
        }
    }
    let f = ((*value + MAX_DB) / (2.0 * MAX_DB)).clamp(0.0, 1.0);
    let n = (f * 27.0).round() as u32;
    c.sprite(
        Sheet::EqMain,
        (13 + 15 * (n % 14), 164 + 65 * (n / 14), 14, 63),
        x,
        38.0,
    );
    let knob_y = if r.is_pointer_button_down_on() { 176 } else { 164 };
    c.sprite(
        Sheet::EqMain,
        (0, knob_y, 11, 11),
        x + 1.0,
        38.0 + ((1.0 - f) * 52.0).round(),
    );
    r.on_hover_text(format!("{id}: {:+.1} dB", *value));
    old != *value
}
