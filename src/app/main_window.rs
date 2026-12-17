//! The 275×116 main window.

use eframe::egui::{self, Color32, Sense, ViewportCommand};

use super::canvas::Canvas;
use super::{DialogAction, PANE, RustampApp, WIDTH, fmt_time};
use crate::audio::{PlayState, Status};
use crate::config::{Repeat, VisMode};
use crate::skin::Sheet;
use crate::vis::BARS;

impl RustampApp {
    pub(super) fn main_window(&mut self, c: &mut Canvas) {
        let ctx = c.ui.ctx().clone();
        let status = self.engine.status();
        let pos = self.engine.position();

        // Background first: a right click anywhere opens the menu, dragging moves the window.
        c.sprite(Sheet::Main, (0, 0, 275, 116), 0.0, 0.0);
        let background = c.hit("main", 0.0, 0.0, WIDTH, PANE, Sense::click_and_drag());
        if background.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        background.context_menu(|ui| self.options_menu(ui));

        // --- Title bar -----------------------------------------------------------------------
        let focused = ctx.input(|i| i.focused);
        c.sprite(Sheet::Titlebar, (27, if focused { 0 } else { 15 }, 275, 14), 0.0, 0.0);
        let bar = c.hit("title", 0.0, 0.0, WIDTH, 14.0, Sense::click_and_drag());
        if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if bar.double_clicked() {
            self.double_size(&ctx);
        }
        bar.context_menu(|ui| self.options_menu(ui));
        let menu = c.button("options", Sheet::Titlebar, (0, 0), (0, 9), (9, 9), 6.0, 3.0);
        egui::Popup::menu(&menu).show(|ui| self.options_menu(ui));
        if c.button("minimize", Sheet::Titlebar, (9, 0), (9, 9), (9, 9), 244.0, 3.0)
            .clicked()
        {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if c.button("close", Sheet::Titlebar, (18, 0), (18, 9), (9, 9), 264.0, 3.0)
            .clicked()
        {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        // --- Clutterbar ------------------------------------------------------------------------
        c.sprite(Sheet::Titlebar, (304, 0, 8, 43), 10.0, 22.0);
        let o = c.hit("clutter-o", 10.0, 25.0, 8.0, 8.0, Sense::click());
        egui::Popup::menu(&o).show(|ui| self.options_menu(ui));
        let on_top = self.cfg.always_on_top;
        if on_top {
            if c.tex.builtin[Sheet::Titlebar as usize] {
                c.sprite(Sheet::Titlebar, (312, 10, 8, 8), 10.0, 32.0);
            } else {
                // Classic skins have no lit A of the built-in kind: a soft highlight instead.
                c.fill(10.0, 32.0, 8.0, 8.0, Color32::from_rgba_unmultiplied(0, 232, 0, 70));
            }
        }
        let tip = if on_top {
            "Always on top: on (Ctrl+T)"
        } else {
            "Always on top: off (Ctrl+T)"
        };
        if c.hit("clutter-a", 10.0, 33.0, 8.0, 8.0, Sense::click())
            .on_hover_text(tip)
            .clicked()
        {
            self.toggle_always_on_top(&ctx);
        }
        if c.hit("clutter-i", 10.0, 41.0, 8.0, 8.0, Sense::click())
            .on_hover_text("File info")
            .clicked()
        {
            self.info_open = !self.info_open;
        }
        if c.hit("clutter-d", 10.0, 49.0, 8.0, 8.0, Sense::click())
            .on_hover_text("Double size (Ctrl+D)")
            .clicked()
        {
            self.double_size(&ctx);
        }
        if c.hit("clutter-v", 10.0, 57.0, 8.0, 8.0, Sense::click())
            .on_hover_text("Visualization: spectrum, oscilloscope or off")
            .clicked()
        {
            self.cycle_vis();
        }

        // --- Time and state --------------------------------------------------------------------
        let (state_x, work_x) = match status.state {
            PlayState::Playing => (0, 39),
            PlayState::Paused => (9, 36),
            PlayState::Stopped => (18, 36),
        };
        c.sprite(Sheet::PlayPaus, (state_x, 0, 9, 9), 26.0, 28.0);
        if status.state == PlayState::Playing {
            c.sprite(Sheet::PlayPaus, (work_x, 0, 3, 9), 24.0, 28.0);
        }
        self.time_display(c, &status, pos);
        if c.hit("time", 36.0, 26.0, 63.0, 13.0, Sense::click()).clicked() {
            self.cfg.show_remaining = !self.cfg.show_remaining;
            self.mark_dirty();
        }
        self.visualizer(c, status.state == PlayState::Playing);
        if c.hit("vis", 24.0, 43.0, 76.0, 16.0, Sense::click()).clicked() {
            self.cycle_vis();
        }

        // --- Title, bitrate, channels ------------------------------------------------------------
        self.marquee(c, &status, pos);
        if status.state != PlayState::Stopped {
            if let Some(k) = status.kbps {
                c.text(&format!("{:>3}", k.min(999)), 111.0, 43.0, 15.0, 0.0);
            }
            if status.source_rate > 0 {
                c.text(
                    &format!("{:>2}", (status.source_rate / 1000).min(99)),
                    156.0,
                    43.0,
                    10.0,
                    0.0,
                );
            }
        }
        let playing = status.state != PlayState::Stopped;
        c.sprite(
            Sheet::MonoSter,
            (29, if playing && status.channels == 1 { 0 } else { 12 }, 27, 12),
            212.0,
            41.0,
        );
        c.sprite(
            Sheet::MonoSter,
            (0, if playing && status.channels >= 2 { 0 } else { 12 }, 29, 12),
            239.0,
            41.0,
        );

        // --- Volume and balance ------------------------------------------------------------------
        let v = self.cfg.volume;
        c.sprite(Sheet::Volume, (0, 15 * (v * 27.0).round() as u32, 68, 13), 107.0, 57.0);
        if let Some(f) = slider(c, "volume", 107.0, 57.0, 68.0, 13.0, 14.0) {
            self.set_volume(f);
        }
        let grab = c.hit("volume", 107.0, 57.0, 68.0, 13.0, Sense::click_and_drag());
        let tx = if grab.is_pointer_button_down_on() { 0 } else { 15 };
        c.sprite(
            Sheet::Volume,
            (tx, 422, 14, 11),
            107.0 + (self.cfg.volume * 54.0).round(),
            58.0,
        );

        let b = self.cfg.balance;
        c.sprite(
            Sheet::Balance,
            (9, 15 * (b.abs() * 27.0).round() as u32, 38, 13),
            177.0,
            57.0,
        );
        if let Some(f) = slider(c, "balance", 177.0, 57.0, 38.0, 13.0, 14.0) {
            let nv = f * 2.0 - 1.0;
            // Snap to the centre like the original.
            self.cfg.balance = if nv.abs() < 0.12 { 0.0 } else { nv };
            self.engine.set_balance(self.cfg.balance);
            self.mark_dirty();
        }
        let grab = c.hit("balance", 177.0, 57.0, 38.0, 13.0, Sense::click_and_drag());
        let tx = if grab.is_pointer_button_down_on() { 0 } else { 15 };
        c.sprite(
            Sheet::Balance,
            (tx, 422, 14, 11),
            177.0 + ((self.cfg.balance + 1.0) * 12.0).round(),
            58.0,
        );

        // --- EQ / PL buttons ----------------------------------------------------------------------
        let y = if self.cfg.show_eq { 73 } else { 61 };
        if c.button("eq", Sheet::ShufRep, (0, y), (46, y), (23, 12), 219.0, 58.0)
            .on_hover_text("Equalizer (Alt+G)")
            .clicked()
        {
            self.toggle_eq(&ctx);
        }
        let y = if self.cfg.show_playlist { 73 } else { 61 };
        if c.button("pl", Sheet::ShufRep, (23, y), (69, y), (23, 12), 242.0, 58.0)
            .on_hover_text("Playlist (Alt+E)")
            .clicked()
        {
            self.toggle_playlist(&ctx);
        }

        // --- Position bar ---------------------------------------------------------------------
        c.sprite(Sheet::PosBar, (0, 0, 248, 10), 16.0, 72.0);
        let dur = status.duration.unwrap_or(0.0);
        if dur > 0.0 && status.state != PlayState::Stopped {
            let r = c.hit("posbar", 16.0, 72.0, 248.0, 10.0, Sense::click_and_drag());
            let at = slider(c, "posbar", 16.0, 72.0, 248.0, 10.0, 29.0);
            if let Some(f) = at {
                self.seek_drag = Some(f);
            }
            if (r.drag_stopped() || r.clicked())
                && let Some(f) = self.seek_drag.take()
            {
                self.engine.seek(f as f64 * dur);
            }
            let f = self.seek_drag.unwrap_or((pos / dur).clamp(0.0, 1.0) as f32);
            let tx = if r.is_pointer_button_down_on() { 278 } else { 248 };
            c.sprite(Sheet::PosBar, (tx, 0, 29, 10), 16.0 + (f * 219.0).round(), 72.0);
        } else {
            self.seek_drag = None;
        }

        // --- Transport ---------------------------------------------------------------------------
        let b = |c: &mut Canvas, id, sx, x, y, w, h: u32| {
            c.button(id, Sheet::CButtons, (sx, 0), (sx, h), (w, h), x, y).clicked()
        };
        if b(c, "prev", 0, 16.0, 88.0, 23, 18) {
            self.prev();
        }
        if b(c, "play", 23, 39.0, 88.0, 23, 18) {
            self.play();
        }
        if b(c, "pause", 46, 62.0, 88.0, 23, 18) {
            self.engine.pause();
        }
        if b(c, "stop", 69, 85.0, 88.0, 23, 18) {
            self.engine.stop();
        }
        if b(c, "next", 92, 108.0, 88.0, 22, 18) {
            self.next(false);
        }
        if b(c, "eject", 114, 136.0, 89.0, 22, 16) {
            self.open_dialog(&ctx, DialogAction::AddFiles);
        }

        // --- Shuffle / repeat ----------------------------------------------------------------
        let y = if self.cfg.shuffle { 30 } else { 0 };
        if c.button("shuffle", Sheet::ShufRep, (28, y), (28, y + 15), (47, 15), 164.0, 89.0)
            .on_hover_text("Shuffle (S)")
            .clicked()
        {
            self.cfg.shuffle = !self.cfg.shuffle;
            self.mark_dirty();
        }
        let y = if self.cfg.repeat != Repeat::Off { 30 } else { 0 };
        let tip = match self.cfg.repeat {
            Repeat::Off => "Repeat: off (R)",
            Repeat::All => "Repeat: whole list (R)",
            Repeat::One => "Repeat: one track (R)",
        };
        if c.button("repeat", Sheet::ShufRep, (0, y), (0, y + 15), (28, 15), 210.0, 89.0)
            .on_hover_text(tip)
            .clicked()
        {
            self.cycle_repeat();
        }
    }

    pub(super) fn toggle_always_on_top(&mut self, ctx: &egui::Context) {
        self.cfg.always_on_top = !self.cfg.always_on_top;
        let level = if self.cfg.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        self.notify(
            if self.cfg.always_on_top {
                "Always on top: on"
            } else {
                "Always on top: off"
            }
            .into(),
        );
        self.mark_dirty();
    }

    fn cycle_vis(&mut self) {
        self.cfg.vis_mode = match self.cfg.vis_mode {
            VisMode::Spectrum => VisMode::Oscilloscope,
            VisMode::Oscilloscope => VisMode::Off,
            VisMode::Off => VisMode::Spectrum,
        };
        // While stopped the display is empty in every mode: say what was chosen.
        let name = match self.cfg.vis_mode {
            VisMode::Spectrum => "spectrum",
            VisMode::Oscilloscope => "oscilloscope",
            VisMode::Off => "off",
        };
        self.notify(format!("Visualization: {name}"));
        self.mark_dirty();
    }

    fn time_display(&self, c: &mut Canvas, status: &Status, pos: f64) {
        let ext = c.tex.numbers_extended;
        let blink = status.state == PlayState::Paused && (c.ui.input(|i| i.time) * 2.0) as i64 % 2 == 1;
        if (status.state == PlayState::Stopped && pos <= 0.0) || blink {
            return;
        }
        let remaining = self.cfg.show_remaining && status.duration.is_some();
        let t = match status.duration {
            Some(d) if remaining => (d - pos).max(0.0),
            _ => pos,
        } as u64;
        if remaining {
            if ext {
                c.sprite(Sheet::Numbers, (99, 0, 9, 13), 36.0, 26.0);
            } else {
                c.sprite(Sheet::Numbers, (20, 6, 5, 1), 38.0, 32.0);
            }
        }
        let (m, s) = ((t / 60).min(99), t % 60);
        for (digit, x) in [(m / 10, 48.0), (m % 10, 60.0), (s / 10, 78.0), (s % 10, 90.0)] {
            c.sprite(Sheet::Numbers, (digit as u32 * 9, 0, 9, 13), x, 26.0);
        }
    }

    fn visualizer(&self, c: &Canvas, playing: bool) {
        let col = &c.tex.vis;
        let (x0, y0) = (24.0, 43.0);
        match self.cfg.vis_mode {
            VisMode::Off => {}
            VisMode::Spectrum => {
                for i in 0..BARS {
                    let x = x0 + i as f32 * 4.0;
                    let h = (self.vis.bars[i] * 16.0).round() as i32;
                    for row in 0..h {
                        c.fill(x, y0 + 15.0 - row as f32, 3.0, 1.0, col[2 + (15 - row) as usize]);
                    }
                    let peak = (self.vis.peaks[i] * 16.0).round().min(15.0);
                    if peak >= 1.0 {
                        c.fill(x, y0 + 15.0 - peak, 3.0, 1.0, col[23]);
                    }
                }
            }
            VisMode::Oscilloscope => {
                let s = &self.vis.samples;
                if !playing || s.len() < 576 {
                    return;
                }
                let start = s.len() - 576;
                let mut last: Option<i32> = None;
                for x in 0..75 {
                    let v = s[start + x * 576 / 75].clamp(-1.0, 1.0);
                    let y = (7.5 - v * 7.5).round() as i32;
                    let prev = last.unwrap_or(y);
                    last = Some(y);
                    let (a, b) = (y.min(prev + 1), y.max(prev - 1));
                    let color = col[18 + ((y - 8).unsigned_abs() / 2).min(4) as usize];
                    c.fill(x0 + x as f32, y0 + a as f32, 1.0, (b - a + 1) as f32, color);
                }
            }
        }
    }

    fn marquee(&mut self, c: &mut Canvas, status: &Status, pos: f64) {
        const W: f32 = 154.0;
        let message = self
            .message
            .as_ref()
            .filter(|(_, t)| t.elapsed().as_secs() < 4)
            .map(|(m, _)| m.clone());
        let text = if let Some(f) = self.seek_drag {
            let d = status.duration.unwrap_or(0.0);
            format!(
                "Seek: {}/{} ({}%)",
                fmt_time(f as f64 * d),
                fmt_time(d),
                (f * 100.0) as u32
            )
        } else if let Some(m) = message {
            m
        } else if let (Some(i), Some(t)) = (self.current_index(), self.current_track()) {
            let dur = t
                .duration
                .or(status.duration)
                .map(|d| format!(" ({})", fmt_time(d)))
                .unwrap_or_default();
            format!("{}. {}{dur}", i + 1, t.display_name())
        } else {
            let _ = pos;
            "RUSTAMP".into()
        };
        let len = text.chars().count() as f32 * 5.0;
        if len <= W {
            c.text(&text, 111.0, 27.0, W, 0.0);
            return;
        }
        let looped = format!("{text}  ***  {text}");
        let period = (text.chars().count() + 7) as f32 * 5.0;
        // Steps of one character, like the original.
        let offset = ((c.ui.input(|i| i.time) * 6.0).floor() as f32 * 5.0) % period;
        c.text(&looped, 111.0, 27.0, W, offset);
        c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Horizontal slider behaviour: the new 0..1 value while the user drags, clicks or scrolls.
fn slider(c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, h: f32, knob: f32) -> Option<f32> {
    let r = c.hit(id, x, y, w, h, Sense::click_and_drag());
    let rect = c.rect(x, y, w, h);
    let p = r.interact_pointer_pos()?;
    if !(r.is_pointer_button_down_on() || r.dragged() || r.clicked()) {
        return None;
    }
    Some((((p.x - rect.min.x) / c.s - knob / 2.0) / (w - knob)).clamp(0.0, 1.0))
}
