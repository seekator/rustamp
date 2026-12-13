//! The playlist window: 275 skin pixels wide, as tall as the space left.

use eframe::egui::{self, Align2, Sense, ViewportCommand};

use super::canvas::{Canvas, rgb};
use super::{DialogAction, PANE, RustampApp, SortKey, WIDTH, fmt_time};
use crate::audio::PlayState;
use crate::skin::Sheet;

const ROW: f32 = 13.0;
const LIST_X: f32 = 12.0;
const LIST_W: f32 = 243.0;

impl RustampApp {
    pub(super) fn playlist_window(&mut self, c: &mut Canvas, h: f32) {
        let ctx = c.ui.ctx().clone();
        let focused = ctx.input(|i| i.focused);
        let list_h = h - 20.0 - 38.0;

        // --- Frame -------------------------------------------------------------------------
        let ty = if focused { 0 } else { 21 };
        for (from, to) in [(25.0_f32, 87.0), (187.0, 250.0)] {
            let mut x = from;
            while x < to {
                c.sprite(Sheet::PlEdit, (127, ty, (to - x).min(25.0) as u32, 20), x, 0.0);
                x += 25.0;
            }
        }
        c.sprite(Sheet::PlEdit, (0, ty, 25, 20), 0.0, 0.0);
        c.sprite(Sheet::PlEdit, (26, ty, 100, 20), 87.0, 0.0);
        c.sprite(Sheet::PlEdit, (153, ty, 25, 20), 250.0, 0.0);
        let mut y = 20.0;
        while y < h - 38.0 {
            let part = (h - 38.0 - y).min(29.0) as u32;
            c.sprite(Sheet::PlEdit, (0, 42, 12, part), 0.0, y);
            c.sprite(Sheet::PlEdit, (31, 42, 20, part), 255.0, y);
            y += 29.0;
        }
        c.sprite(Sheet::PlEdit, (0, 72, 125, 38), 0.0, h - 38.0);
        c.sprite(Sheet::PlEdit, (126, 72, 150, 38), 125.0, h - 38.0);

        let bar = c.hit("pl-title", 0.0, 0.0, WIDTH, 20.0, Sense::click_and_drag());
        if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if c.hit("pl-close", 264.0, 3.0, 9.0, 9.0, Sense::click()).clicked() {
            self.toggle_playlist(&ctx);
        }

        self.track_list(c, list_h);
        self.playlist_buttons(c, h);

        // Totals, mini clock and mini transport.
        let selected: f64 = self
            .entries
            .iter()
            .filter(|e| self.selected.contains(&e.id))
            .filter_map(|e| e.track.duration)
            .sum();
        let total: f64 = self.entries.iter().filter_map(|e| e.track.duration).sum();
        c.text(
            &format!("{}/{}", fmt_time(selected), fmt_time(total)),
            133.0,
            h - 28.0,
            85.0,
            0.0,
        );
        let status = self.engine.status();
        if status.state != PlayState::Stopped {
            c.text(
                &format!("{:>6}", fmt_time(self.engine.position())),
                191.0,
                h - 15.0,
                30.0,
                0.0,
            );
        }
        for (i, id) in [
            "mini-prev",
            "mini-play",
            "mini-pause",
            "mini-stop",
            "mini-next",
            "mini-eject",
        ]
        .iter()
        .enumerate()
        {
            if c.hit(id, 131.0 + i as f32 * 9.0, h - 15.0, 9.0, 9.0, Sense::click())
                .clicked()
            {
                match i {
                    0 => self.prev(),
                    1 => self.play(),
                    2 => self.engine.pause(),
                    3 => self.engine.stop(),
                    4 => self.next(false),
                    _ => self.open_dialog(&ctx, DialogAction::AddFiles),
                }
            }
        }

        // Resize grip.
        let grip = c.hit("pl-grip", 255.0, h - 20.0, 20.0, 20.0, Sense::drag());
        if grip.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeSouthEast);
        }
        if grip.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(egui::ResizeDirection::SouthEast));
        }
        debug_assert!(h >= PANE);
    }

    fn track_list(&mut self, c: &mut Canvas, list_h: f32) {
        let pl = c.tex.pl;
        c.fill(LIST_X, 20.0, LIST_W, list_h, rgb(pl.normal_bg));
        let rows = list_h / ROW;
        let max_scroll = (self.entries.len() as f32 - rows.floor()).max(0.0);

        let area = c.hit("pl-list", LIST_X, 20.0, LIST_W, list_h, Sense::click_and_drag());
        if area.contains_pointer() {
            let wheel = c.ui.input(|i| i.smooth_scroll_delta.y);
            self.scroll -= wheel / (ROW * c.s);
        }
        if std::mem::take(&mut self.scroll_to_current)
            && let Some(i) = self.current_index().map(|i| i as f32)
            && (i < self.scroll || i >= self.scroll + rows.floor())
        {
            self.scroll = i - (rows / 2.0).floor();
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);
        let first = self.scroll.round() as usize;

        let row_at = |p: egui::Pos2, c: &Canvas| {
            let y = (p.y - c.rect(0.0, 20.0, 1.0, 1.0).min.y) / c.s;
            first + (y / ROW).max(0.0) as usize
        };
        let pointer = area.interact_pointer_pos().or_else(|| area.hover_pos());
        let under = pointer.map(|p| row_at(p, c)).filter(|&i| i < self.entries.len());
        let mods = c.ui.input(|i| i.modifiers);
        let visible: Vec<usize> = (0..self.entries.len()).collect();

        if area.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = c.ui.input(|i| i.pointer.press_origin())
        {
            let i = row_at(origin, c);
            if i < self.entries.len() {
                let id = self.entries[i].id;
                if !self.selected.contains(&id) {
                    self.click_row(id, mods, &visible);
                }
                self.drag_row = Some(i);
            }
        }
        // Dragging reorders the selection.
        if area.dragged()
            && let (Some(from), Some(to)) = (self.drag_row, under)
            && from != to
        {
            self.move_selected(if to > from { 1 } else { -1 });
            self.drag_row = Some(if to > from { from + 1 } else { from - 1 });
        }
        if area.drag_stopped() {
            self.drag_row = None;
        }
        if area.double_clicked() {
            if let Some(i) = under {
                let id = self.entries[i].id;
                self.play_id(id);
            }
        } else if area.clicked() {
            match under {
                Some(i) => self.click_row(self.entries[i].id, mods, &visible),
                None => self.selected.clear(),
            }
        }
        if area.secondary_clicked()
            && let Some(i) = under
        {
            let id = self.entries[i].id;
            if !self.selected.contains(&id) {
                self.click_row(id, mods, &visible);
            }
        }
        area.context_menu(|ui| {
            if ui.button("Odtwórz  (Enter)").clicked() {
                if let Some(id) = self
                    .entries
                    .iter()
                    .find(|e| self.selected.contains(&e.id))
                    .map(|e| e.id)
                {
                    self.play_id(id);
                }
                ui.close();
            }
            if ui.button("Usuń zaznaczone  (Del)").clicked() {
                self.remove_selected();
                ui.close();
            }
            if ui.button("Kopiuj ścieżkę / link").clicked() {
                let text: Vec<String> = self
                    .entries
                    .iter()
                    .filter(|e| self.selected.contains(&e.id))
                    .map(|e| e.track.path.display().to_string())
                    .collect();
                ui.ctx().copy_text(text.join("\n"));
                ui.close();
            }
        });

        let clip = c.rect(LIST_X, 20.0, LIST_W, list_h);
        for (n, e) in self.entries.iter().enumerate().skip(first).take(rows.ceil() as usize) {
            let y = 20.0 + (n - first) as f32 * ROW;
            if self.selected.contains(&e.id) {
                c.fill(LIST_X, y, LIST_W, ROW.min(20.0 + list_h - y), rgb(pl.selected_bg));
            }
            let color = rgb(if self.current == Some(e.id) {
                pl.current
            } else {
                pl.normal
            });
            let dur = e.track.duration.map(fmt_time).unwrap_or_default();
            c.label(
                clip,
                LIST_X + LIST_W - 2.0,
                y + ROW / 2.0,
                Align2::RIGHT_CENTER,
                9.5,
                color,
                &dur,
            );
            let name_clip = c.rect(LIST_X, 20.0, LIST_W - 32.0, list_h);
            let name = format!("{}. {}", n + 1, e.track.display_name());
            c.label(
                name_clip,
                LIST_X + 2.0,
                y + ROW / 2.0,
                Align2::LEFT_CENTER,
                9.5,
                color,
                &name,
            );
        }
        if self.entries.is_empty() {
            let color = rgb(pl.normal);
            c.label(
                clip,
                WIDTH / 2.0 - 5.0,
                20.0 + list_h / 2.0,
                Align2::CENTER_CENTER,
                9.0,
                color,
                "Przeciągnij tu muzykę lub użyj ADD",
            );
        }

        // Scroll handle.
        let travel = (list_h - 18.0).max(1.0);
        let bar = c.hit("pl-scroll", 260.0, 20.0, 8.0, list_h, Sense::click_and_drag());
        if let Some(p) = bar.interact_pointer_pos()
            && (bar.dragged() || bar.is_pointer_button_down_on())
        {
            let y = (p.y - c.rect(0.0, 20.0, 1.0, 1.0).min.y) / c.s;
            self.scroll = (((y - 9.0) / travel).clamp(0.0, 1.0) * max_scroll).round();
        }
        let f = if max_scroll > 0.0 {
            self.scroll / max_scroll
        } else {
            0.0
        };
        let sx = if bar.is_pointer_button_down_on() { 61 } else { 52 };
        c.sprite(Sheet::PlEdit, (sx, 53, 8, 18), 260.0, 20.0 + (f * travel).round());
    }

    fn playlist_buttons(&mut self, c: &mut Canvas, h: f32) {
        let ctx = c.ui.ctx().clone();
        let y = h - 30.0;
        let add = c.hit("pl-add", 14.0, y, 22.0, 18.0, Sense::click());
        egui::Popup::menu(&add).show(|ui| {
            if ui.button("Pliki…  (L)").clicked() {
                self.open_dialog(&ctx, DialogAction::AddFiles);
                ui.close();
            }
            if ui.button("Folder…  (Shift+L)").clicked() {
                self.open_dialog(&ctx, DialogAction::AddFolder);
                ui.close();
            }
        });
        let rem = c.hit("pl-rem", 43.0, y, 22.0, 18.0, Sense::click());
        egui::Popup::menu(&rem).show(|ui| {
            if ui.button("Usuń zaznaczone  (Del)").clicked() {
                self.remove_selected();
                ui.close();
            }
            if ui.button("Zostaw tylko zaznaczone").clicked() {
                self.entries.retain(|e| self.selected.contains(&e.id));
                self.mark_dirty();
                ui.close();
            }
            if ui.button("Usuń brakujące pliki").clicked() {
                self.remove_missing();
                ui.close();
            }
            if ui.button("Wyczyść listę").clicked() {
                self.clear_playlist();
                ui.close();
            }
        });
        let sel = c.hit("pl-sel", 72.0, y, 22.0, 18.0, Sense::click());
        egui::Popup::menu(&sel).show(|ui| {
            if ui.button("Zaznacz wszystko  (Ctrl+A)").clicked() {
                self.selected = self.entries.iter().map(|e| e.id).collect();
                ui.close();
            }
            if ui.button("Odznacz").clicked() {
                self.selected.clear();
                ui.close();
            }
            if ui.button("Odwróć zaznaczenie").clicked() {
                self.selected = self
                    .entries
                    .iter()
                    .map(|e| e.id)
                    .filter(|id| !self.selected.contains(id))
                    .collect();
                ui.close();
            }
        });
        let misc = c.hit("pl-misc", 101.0, y, 22.0, 18.0, Sense::click());
        egui::Popup::menu(&misc).show(|ui| {
            for (label, key) in [
                ("Sortuj wg tytułu", SortKey::Title),
                ("Sortuj wg wykonawcy / albumu", SortKey::Artist),
                ("Sortuj wg ścieżki", SortKey::Path),
                ("Sortuj wg długości", SortKey::Duration),
            ] {
                if ui.button(label).clicked() {
                    self.sort(key);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Odwróć kolejność").clicked() {
                self.entries.reverse();
                self.mark_dirty();
                ui.close();
            }
            if ui.button("Przemieszaj").clicked() {
                self.shuffle_list();
                ui.close();
            }
            if ui.button("Skocz do utworu…  (J)").clicked() {
                self.jump = Some(String::new());
                ui.close();
            }
        });
        let list = c.hit("pl-list-opts", 231.0, y, 22.0, 18.0, Sense::click());
        egui::Popup::menu(&list).show(|ui| {
            if ui.button("Nowa lista").clicked() {
                self.clear_playlist();
                ui.close();
            }
            if ui.button("Wczytaj playlistę…  (Ctrl+L)").clicked() {
                self.open_dialog(&ctx, DialogAction::Import);
                ui.close();
            }
            if ui.button("Zapisz playlistę…  (Ctrl+S)").clicked() {
                self.open_dialog(&ctx, DialogAction::Export);
                ui.close();
            }
        });
    }

    pub(super) fn click_row(&mut self, id: u64, mods: egui::Modifiers, visible: &[usize]) {
        if mods.shift
            && let Some(anchor) = self.anchor
        {
            let pos = |x: u64| visible.iter().position(|&i| self.entries[i].id == x);
            if let (Some(a), Some(b)) = (pos(anchor), pos(id)) {
                if !mods.command {
                    self.selected.clear();
                }
                for &i in &visible[a.min(b)..=a.max(b)] {
                    self.selected.insert(self.entries[i].id);
                }
                return;
            }
        }
        if mods.command {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
        } else {
            self.selected.clear();
            self.selected.insert(id);
        }
        self.anchor = Some(id);
    }
}
