//! Drawing in skin pixel coordinates.

use eframe::egui::{
    self, Align2, Color32, ColorImage, FontId, Id, Pos2, Rect, Response, Sense, TextureHandle, TextureOptions, Ui,
    pos2, vec2,
};

use crate::skin::{PlColors, Sheet, Skin};

/// Sheets are uploaded this many times larger (nearest neighbour) and drawn with linear filtering:
/// pixel edges stay sharp, and fractional scales such as 1.25 come out even instead of lopsided.
const UPSCALE: u32 = crate::skin::HIRES;

pub struct Textures {
    sheets: Vec<TextureHandle>,
    /// Size of each sheet in skin pixels (the textures themselves are `UPSCALE` times larger).
    sizes: Vec<[u32; 2]>,
    pub vis: [Color32; 24],
    pub pl: PlColors,
    /// Colour of the skin's bitmap font, used for the diacritic marks it does not have.
    text_color: Color32,
    pub eq_line: Vec<Color32>,
    pub numbers_extended: bool,
    /// Sheets drawn by the built-in skin (which has extra sprites, such as a lit clutterbar A).
    pub builtin: Vec<bool>,
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl Textures {
    pub fn new(ctx: &egui::Context, skin: Skin) -> Self {
        // Brightest pixel of the letter "A" differs from its background the most.
        let text = &skin.sheets[Sheet::Text as usize];
        let background = text.get_pixel_checked(150, 0).map(|p| p.0);
        let text_color = (0..5)
            .flat_map(|x| (0..6).map(move |y| (x, y)))
            .filter_map(|(x, y)| text.get_pixel_checked(x, y))
            .filter(|p| Some(p.0) != background)
            .max_by_key(|p| p.0[0] as u32 + p.0[1] as u32 + p.0[2] as u32)
            .map(|p| Color32::from_rgb(p.0[0], p.0[1], p.0[2]))
            .unwrap_or(Color32::GREEN);
        let eq = &skin.sheets[Sheet::EqMain as usize];
        let eq_line = (0..19)
            .map(|y| {
                eq.get_pixel_checked(115, 294 + y)
                    .map(|p| Color32::from_rgb(p.0[0], p.0[1], p.0[2]))
                    .unwrap_or(Color32::GREEN)
            })
            .collect();
        let numbers_extended = skin.sheets[Sheet::Numbers as usize].width() >= 108;
        let builtin = skin.hires.iter().map(Option::is_some).collect();
        let sizes = skin.sheets.iter().map(|img| [img.width(), img.height()]).collect();
        let sheets = skin
            .sheets
            .iter()
            .enumerate()
            .map(|(i, img)| {
                // The built-in skin brings its own hi-res sheets with smooth lettering.
                let big = skin.hires[i].clone().unwrap_or_else(|| {
                    image::imageops::resize(
                        img,
                        img.width() * UPSCALE,
                        img.height() * UPSCALE,
                        image::imageops::FilterType::Nearest,
                    )
                });
                let size = [big.width() as usize, big.height() as usize];
                let image = ColorImage::from_rgba_unmultiplied(size, big.as_raw());
                ctx.load_texture(format!("skin{i}"), image, TextureOptions::LINEAR)
            })
            .collect();
        Self {
            sheets,
            sizes,
            builtin,
            vis: skin.vis.map(rgb),
            pl: skin.pl,
            text_color,
            eq_line,
            numbers_extended,
        }
    }
}

pub struct Canvas<'a> {
    pub ui: &'a mut Ui,
    pub tex: &'a Textures,
    /// Screen position of the current pane's top-left corner.
    pub origin: Pos2,
    /// Points per skin pixel.
    pub s: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(ui: &'a mut Ui, tex: &'a Textures, origin: Pos2, s: f32) -> Self {
        Self { ui, tex, origin, s }
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.origin + vec2(x, y) * self.s, vec2(w, h) * self.s)
    }

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        // A bare mesh: egui's edge smoothing would make one-pixel dots all but disappear.
        let mut mesh = egui::Mesh::default();
        mesh.add_colored_rect(self.rect(x, y, w, h), color);
        self.ui.painter().add(mesh);
    }

    /// Copies the `w`×`h` region at (`sx`,`sy`) of a sheet to (`x`,`y`). Skins with short sheets
    /// simply draw less.
    pub fn sprite(&self, sheet: Sheet, (sx, sy, w, h): (u32, u32, u32, u32), x: f32, y: f32) {
        let tex = &self.tex.sheets[sheet as usize];
        let [tw, th] = self.tex.sizes[sheet as usize];
        if sx >= tw || sy >= th {
            return;
        }
        let (w, h) = (w.min(tw - sx), h.min(th - sy));
        let uv = Rect::from_min_max(
            pos2(sx as f32 / tw as f32, sy as f32 / th as f32),
            pos2((sx + w) as f32 / tw as f32, (sy + h) as f32 / th as f32),
        );
        self.ui
            .painter()
            .image(tex.id(), self.rect(x, y, w as f32, h as f32), uv, Color32::WHITE);
    }

    pub fn hit(
        &mut self,
        id: impl std::hash::Hash + std::fmt::Debug,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        sense: Sense,
    ) -> Response {
        let rect = self.rect(x, y, w, h);
        self.ui.interact(rect, Id::new(("skin", id)), sense)
    }

    /// A push button with a normal and a pressed sprite of size `w`×`h`.
    #[allow(clippy::too_many_arguments)]
    pub fn button(
        &mut self,
        id: &str,
        sheet: Sheet,
        normal: (u32, u32),
        pressed: (u32, u32),
        (w, h): (u32, u32),
        x: f32,
        y: f32,
    ) -> Response {
        let r = self.hit(id, x, y, w as f32, h as f32, Sense::click());
        let (sx, sy) = if r.is_pointer_button_down_on() { pressed } else { normal };
        self.sprite(sheet, (sx, sy, w, h), x, y);
        r
    }

    /// Text on the skin's 5×6 character grid, clipped to `width` and shifted left by `offset`.
    /// Drawn with a smooth monospace font in the skin's text colour, one character per cell, so
    /// it stays clean at any size while keeping the classic uppercase marquee layout.
    pub fn text(&self, text: &str, x: f32, y: f32, width: f32, offset: f32) {
        let clip = self.rect(x, y - 1.0, width, 8.0);
        let painter = self.ui.painter().with_clip_rect(clip);
        let font = FontId::monospace(7.6 * self.s);
        let mut cx = x - offset;
        for ch in text.chars() {
            if cx > x - 5.0 && cx < x + width && ch != ' ' {
                let upper: String = ch.to_uppercase().collect();
                let center = self.origin + vec2(cx + 2.5, y + 3.4) * self.s;
                painter.text(center, Align2::CENTER_CENTER, upper, font.clone(), self.tex.text_color);
            }
            cx += 5.0;
        }
    }

    /// Proportional text for the playlist; `size` is in skin pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn label(&self, clip: Rect, x: f32, y: f32, align: Align2, size: f32, color: Color32, text: &str) {
        let pos = self.origin + vec2(x, y) * self.s;
        self.ui
            .painter()
            .with_clip_rect(clip)
            .text(pos, align, text, FontId::proportional(size * self.s), color);
    }
}
