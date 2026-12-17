//! The built-in skin: original pixel art drawn in code, laid out like a classic 2.x skin.

use std::cell::Cell;

use ab_glyph::{Font, FontRef, PxScale, point};
use image::{Rgba, RgbaImage};

use crate::font;
use crate::skin::{HIRES, PlColors, Sheet, Skin};

type C = [u8; 3];

const FACE: C = [58, 58, 90];
const FACE_DARK: C = [35, 35, 56];
const FACE_LIGHT: C = [96, 96, 136];
const EDGE_LO: C = [18, 18, 30];
const EDGE_HI: C = [128, 128, 170];
const BTN: C = [190, 196, 208];
const BTN_HI: C = [244, 246, 250];
const BTN_LO: C = [92, 98, 116];
const BTN_DOWN: C = [150, 156, 172];
const INK: C = [28, 32, 52];
const BLACK: C = [0, 0, 0];
const GREEN: C = [0, 232, 0];
const GREEN_DIM: C = [0, 78, 0];
const LABEL: C = [170, 172, 200];
const GOLD: C = [216, 184, 108];
const GOLD_DIM: C = [116, 102, 72];
const ORANGE: C = [232, 140, 20];

/// Text left out of the pixel art, to be drawn smoothly at `HIRES` size.
struct Label {
    x: f32,
    y: i32,
    text: String,
    color: C,
    /// Distance between letter centres in skin pixels (5 = the pixel font's grid).
    pitch: f32,
    /// Where to put the middle of the word (its ink across, its capitals' height down), for
    /// centred labels; `None` keeps the letters on the pixel font's grid from (`x`, `y`).
    centre: Option<(f32, f32)>,
}

thread_local! {
    /// While set, new painters record their text as labels instead of drawing it in pixels.
    static RECORD: Cell<bool> = const { Cell::new(false) };
}

struct P(RgbaImage, Option<Vec<Label>>);

impl P {
    fn new(w: u32, h: u32, c: C) -> Self {
        let labels = RECORD.with(Cell::get).then(Vec::new);
        P(RgbaImage::from_pixel(w, h, Rgba([c[0], c[1], c[2], 255])), labels)
    }
    fn px(&mut self, x: i32, y: i32, c: C) {
        if x >= 0 && y >= 0 && (x as u32) < self.0.width() && (y as u32) < self.0.height() {
            self.0.put_pixel(x as u32, y as u32, Rgba([c[0], c[1], c[2], 255]));
        }
    }
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: C) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.px(xx, yy, c);
            }
        }
    }
    /// One-pixel bevel: `tl` on top/left, `br` on bottom/right.
    fn bevel(&mut self, x: i32, y: i32, w: i32, h: i32, tl: C, br: C) {
        self.fill(x, y, w, 1, tl);
        self.fill(x, y, 1, h, tl);
        self.fill(x, y + h - 1, w, 1, br);
        self.fill(x + w - 1, y, 1, h, br);
    }
    fn sunken(&mut self, x: i32, y: i32, w: i32, h: i32, fill: C) {
        self.fill(x, y, w, h, fill);
        self.bevel(x - 1, y - 1, w + 2, h + 2, EDGE_LO, EDGE_HI);
    }
    fn button(&mut self, x: i32, y: i32, w: i32, h: i32, down: bool) {
        self.fill(x, y, w, h, if down { BTN_DOWN } else { BTN });
        let (a, b) = if down { (BTN_LO, BTN_HI) } else { (BTN_HI, BTN_LO) };
        self.bevel(x, y, w, h, a, b);
    }
    fn text(&mut self, x: i32, y: i32, s: &str, c: C) {
        self.text_pitch(x, y, s, c, 5.0);
    }
    /// Like `text`, with the smooth letters `pitch` pixels apart, for words that fill their space.
    fn text_pitch(&mut self, x: i32, y: i32, s: &str, c: C, pitch: f32) {
        if let Some(labels) = &mut self.1 {
            labels.push(Label {
                x: x as f32,
                y,
                text: s.to_string(),
                color: c,
                pitch,
                centre: None,
            });
            return;
        }
        self.pixel_text(x, y, s, c);
    }
    /// Text in the 5×6 pixel font, always (the TEXT.BMP sheet must stay pixel glyphs).
    fn pixel_text(&mut self, x: i32, y: i32, s: &str, c: C) {
        for (i, ch) in s.chars().enumerate() {
            let (base, mark) = font::deaccent(ch);
            let g = font::glyph(base);
            let ox = x + i as i32 * 5;
            for (row, bits) in g.iter().enumerate() {
                for col in 0..5 {
                    if bits & (0x10 >> col) != 0 {
                        self.px(ox + col, y + row as i32, c);
                    }
                }
            }
            if let Some(dy) = mark {
                self.px(ox + 2, y + dy, c);
            }
        }
    }
    /// Text centred in the `w` pixels from `x`, its 6-pixel-high capitals centred on `cy`.
    fn text_center(&mut self, x: i32, cy: f32, w: i32, s: &str, c: C) {
        let n = s.chars().count() as i32;
        let tw = n * 5 - 1;
        if let Some(labels) = &mut self.1 {
            // Smooth letters are wider than the pixel ones: a word that nearly fills its space
            // (MISC, LIST, OPTS on 22-pixel buttons) gets its letters closer together.
            let pitch = if n > 1 && tw + 4 > w {
                ((w - 4) as f32 / n as f32).min(5.0)
            } else {
                5.0
            };
            let centre = Some((x as f32 + w as f32 / 2.0, cy));
            labels.push(Label {
                x: x as f32,
                y: 0,
                text: s.to_string(),
                color: c,
                pitch,
                centre,
            });
            return;
        }
        self.text(x + (w - tw + 1) / 2, (cy - 3.0).floor() as i32, s, c);
    }
    /// Small picture from strings; `#` pixels get colour `c`.
    fn art(&mut self, x: i32, y: i32, rows: &[&str], c: C) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, ch) in row.chars().enumerate() {
                if ch == '#' {
                    self.px(x + dx as i32, y + dy as i32, c);
                }
            }
        }
    }
    /// Window background with a subtle vertical shading and an outer bevel.
    fn panel(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for yy in 0..h {
            let t = yy as f32 / h.max(1) as f32;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            let c = [mix(66, FACE_DARK[0]), mix(66, FACE_DARK[1]), mix(102, FACE_DARK[2])];
            self.fill(x, y + yy, w, 1, c);
        }
        self.bevel(x, y, w, h, EDGE_HI, EDGE_LO);
    }
    fn title_bar(&mut self, x: i32, y: i32, w: i32, title: &str, active: bool) {
        self.fill(x, y, w, 14, FACE_DARK);
        self.bevel(x, y, w, 14, FACE_LIGHT, EDGE_LO);
        let tw = title.len() as i32 * 5 + 8;
        let tx = x + (w - tw) / 2;
        let gold = if active { GOLD } else { GOLD_DIM };
        for (a, b) in [(x + 18, tx - 4), (tx + tw + 4, x + w - 34)] {
            for yy in [4, 7] {
                self.fill(a, y + yy, b - a, 1, gold);
                self.fill(a, y + yy + 1, b - a, 1, EDGE_LO);
            }
        }
        self.text_center(x, y as f32 + 7.0, w, title, if active { BTN_HI } else { LABEL });
    }
}

fn spectrum(f: f32) -> C {
    let f = f.clamp(0.0, 1.0);
    if f < 0.5 {
        [(f * 2.0 * 232.0) as u8, 200, 16]
    } else {
        [232, (200.0 * (1.0 - (f - 0.5) * 1.8)) as u8, 16]
    }
}

fn main_sheet() -> P {
    let mut p = P::new(275, 116, FACE);
    p.panel(0, 0, 275, 116);
    // Display area: status, time and visualizer.
    p.sunken(9, 22, 95, 43, BLACK);
    for y in (43..59).step_by(2) {
        for x in (24..100).step_by(2) {
            p.px(x, y, [24, 33, 41]);
        }
    }
    for y in [29, 34] {
        p.fill(73, y, 3, 2, GREEN);
    }
    // Clutterbar recess.
    p.fill(10, 22, 8, 43, FACE_DARK);
    // Track title.
    p.sunken(110, 24, 156, 12, BLACK);
    // Bitrate and sample rate.
    p.sunken(111, 43, 15, 6, BLACK);
    p.text(130, 43, "KBPS", LABEL);
    p.sunken(156, 43, 10, 6, BLACK);
    p.text(170, 43, "KHZ", LABEL);
    p.bevel(8, 70, 260, 14, EDGE_LO, EDGE_HI);
    p.text(254, 92, "RS", GOLD);
    p
}

fn titlebar_sheet() -> P {
    let mut p = P::new(344, 87, FACE);
    p.title_bar(27, 0, 275, "RUSTAMP", true);
    p.title_bar(27, 15, 275, "RUSTAMP", false);
    let icon = |p: &mut P, x: i32, y: i32, down: bool, art: &[&str]| {
        p.button(x, y, 9, 9, down);
        p.art(x + 2, y + 2, art, INK);
    };
    for down in [false, true] {
        let y = if down { 9 } else { 0 };
        icon(&mut p, 0, y, down, &["#####", "#####", "", "#####", "#####"]);
        icon(&mut p, 9, y, down, &["", "", "", "#####", "#####"]);
        icon(&mut p, 18, y, down, &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"]);
        icon(
            &mut p,
            if down { 9 } else { 0 },
            18,
            down,
            &["#####", "#####", "", "", ""],
        );
    }
    // Clutterbar letters.
    p.fill(304, 0, 8, 43, FACE_DARK);
    for (i, ch) in ["O", "A", "I", "D", "V"].iter().enumerate() {
        p.text(306, 3 + i as i32 * 8, ch, LABEL);
    }
    // Lit A, shown while the player stays on top.
    p.fill(312, 10, 8, 8, FACE_DARK);
    p.text(314, 11, "A", GREEN);
    p
}

fn cbuttons_sheet() -> P {
    let mut p = P::new(136, 36, FACE);
    let icons: [(i32, i32, &[&str]); 5] = [
        (
            0,
            23,
            &[
                "#....#...#",
                "#...##..##",
                "#..###.###",
                "#.########",
                "#..###.###",
                "#...##..##",
                "#....#...#",
            ],
        ),
        (
            23,
            23,
            &[
                "##......", "####....", "######..", "########", "######..", "####....", "##......",
            ],
        ),
        (
            46,
            23,
            &[
                "###..###", "###..###", "###..###", "###..###", "###..###", "###..###", "###..###",
            ],
        ),
        (
            69,
            23,
            &[
                "########", "########", "########", "########", "########", "########", "########",
            ],
        ),
        (
            92,
            22,
            &[
                "#...#....#",
                "##..##...#",
                "###.###..#",
                "########.#",
                "###.###..#",
                "##..##...#",
                "#...#....#",
            ],
        ),
    ];
    for down in [false, true] {
        let y = if down { 18 } else { 0 };
        let o = down as i32;
        for (x, w, art) in icons {
            p.button(x, y, w, 18, down);
            let aw = art[0].len() as i32;
            p.art(x + (w - aw) / 2 + o, y + 5 + o, art, INK);
        }
        let ey = if down { 16 } else { 0 };
        p.button(114, ey, 22, 16, down);
        p.art(
            114 + 7 + o,
            ey + 4 + o,
            &[
                "...##...", "..####..", ".######.", "########", "", "########", "########",
            ],
            INK,
        );
    }
    p
}

fn numbers_sheet() -> P {
    let mut p = P::new(99, 13, BLACK);
    // Seven-segment digits.
    const SEG: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];
    for (d, &m) in SEG.iter().enumerate() {
        let x = d as i32 * 9;
        let segs: [(i32, i32, i32, i32); 7] = [
            (1, 0, 7, 2),  // a
            (7, 1, 2, 5),  // b
            (7, 7, 2, 5),  // c
            (1, 11, 7, 2), // d
            (0, 7, 2, 5),  // e
            (0, 1, 2, 5),  // f
            (1, 5, 7, 2),  // g
        ];
        for (i, (sx, sy, w, h)) in segs.iter().enumerate() {
            if m & (1 << i) != 0 {
                p.fill(x + sx, *sy, *w, *h, GREEN);
            }
        }
    }
    // The classic minus sign is a slice of the "2" glyph at (20,6).
    p
}

fn playpaus_sheet() -> P {
    let mut p = P::new(42, 9, BLACK);
    p.art(
        2,
        1,
        &["#....", "##...", "###..", "####.", "###..", "##...", "#...."],
        GREEN,
    );
    p.art(
        11,
        1,
        &["##.##", "##.##", "##.##", "##.##", "##.##", "##.##", "##.##"],
        GREEN,
    );
    p.art(20, 2, &["#####", "#####", "#####", "#####", "#####"], GREEN);
    p.fill(39, 0, 3, 9, GREEN_DIM);
    p
}

/// TEXT.BMP layout: three rows of 5×6 cells.
pub const TEXT_ROWS: [&str; 3] = [
    "ABCDEFGHIJKLMNOPQRSTUVWXYZ\"@   ",
    "0123456789….:()-'!_+\\/[]^&%,=$#",
    "ÅÖÄ?*                          ",
];

fn text_sheet() -> P {
    let mut p = P::new(155, 18, BLACK);
    for (row, chars) in TEXT_ROWS.iter().enumerate() {
        for (i, ch) in chars.chars().enumerate() {
            p.pixel_text(i as i32 * 5, row as i32 * 6, &ch.to_string(), GREEN);
        }
    }
    p
}

/// Volume/balance: 28 background frames of 15 px, thumbs below.
fn slider_sheet(width: i32, x0: i32, balance: bool) -> P {
    let mut p = P::new(68, 433, FACE);
    for n in 0..28 {
        let y = n * 15;
        let f = n as f32 / 27.0;
        p.fill(0, y, 68, 15, [59, 59, 91]);
        p.sunken(
            x0 + 1,
            y + 4,
            width - 2,
            5,
            spectrum(if balance { f } else { f * 0.95 }),
        );
    }
    for (x, down) in [(15, false), (0, true)] {
        p.button(x, 422, 14, 11, down);
        p.fill(x + 5, 425, 1, 5, INK);
        p.fill(x + 8, 425, 1, 5, INK);
    }
    p
}

fn monoster_sheet() -> P {
    let mut p = P::new(56, 24, FACE);
    for (y, c) in [(0, GREEN), (12, GOLD_DIM)] {
        p.fill(0, y, 56, 12, [56, 56, 87]);
        // 29 pixels for six letters: the smooth "O" needs a slightly tighter fit.
        p.text_pitch(0, y + 3, "STEREO", c, 4.7);
        p.text(31, y + 3, "MONO", c);
    }
    p
}

fn posbar_sheet() -> P {
    let mut p = P::new(307, 10, FACE);
    p.sunken(1, 1, 246, 8, [20, 20, 34]);
    for (x, down) in [(248, false), (278, true)] {
        p.fill(x, 0, 29, 10, if down { ORANGE } else { GOLD });
        p.bevel(x, 0, 29, 10, BTN_HI, BTN_LO);
        for i in 0..3 {
            p.fill(x + 10 + i * 4, 3, 1, 4, INK);
        }
    }
    p
}

fn shufrep_sheet() -> P {
    let mut p = P::new(92, 85, FACE);
    let toggle = |p: &mut P, x: i32, y: i32, w: i32, h: i32, label: &str, on: bool, down: bool| {
        p.button(x, y, w, h, down);
        let o = down as i32;
        let led = if on { GREEN } else { BTN_LO };
        p.fill(x + 3 + o, y + h / 2 - 1 + o, 2, 3, led);
        p.text_center(x + 4 + o, (y + o) as f32 + h as f32 / 2.0, w - 4, label, INK);
    };
    for (i, (on, down)) in [(false, false), (false, true), (true, false), (true, true)]
        .iter()
        .enumerate()
    {
        let y = i as i32 * 15;
        toggle(&mut p, 0, y, 28, 15, "REP", *on, *down);
        toggle(&mut p, 28, y, 47, 15, "SHUFFLE", *on, *down);
    }
    for (label, x) in [("EQ", 0), ("PL", 23)] {
        toggle(&mut p, x, 61, 23, 12, label, false, false);
        toggle(&mut p, x, 73, 23, 12, label, true, false);
        toggle(&mut p, x + 46, 61, 23, 12, label, false, true);
        toggle(&mut p, x + 46, 73, 23, 12, label, true, true);
    }
    p
}

fn eqmain_sheet() -> P {
    let mut p = P::new(275, 315, FACE);
    p.panel(0, 0, 275, 116);
    p.sunken(86, 17, 113, 19, BLACK);
    p.text(45, 37, "", LABEL);
    p.text(42, 41, "+12", LABEL);
    p.text(47, 65, "0", LABEL);
    p.text(42, 93, "-12", LABEL);
    p.text_center(9, 108.0, 37, "PREAMP", LABEL);
    for (i, l) in crate::eq::LABELS.iter().enumerate() {
        // Centred under the 14-pixel slider, in the 18 pixels from column to column.
        p.text_center(76 + i as i32 * 18, 108.0, 18, l, LABEL);
    }
    // Close button.
    for (y, down) in [(116, false), (125, true)] {
        p.button(0, y, 9, 9, down);
        p.art(2, y + 2, &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"], INK);
    }
    p.title_bar(0, 134, 275, "RUSTAMP EQUALIZER", true);
    p.title_bar(0, 149, 275, "RUSTAMP EQUALIZER", false);
    // ON / AUTO: off, on, off-pressed, on-pressed.
    let states = [(false, false), (true, false), (false, true), (true, true)];
    for ((on, down), (ox, ax)) in states.iter().zip([(10, 36), (69, 95), (128, 154), (187, 213)]) {
        for (x, w, label) in [(ox, 26, "ON"), (ax, 32, "AUTO")] {
            p.button(x, 119, w, 12, *down);
            p.fill(x + 3, 124, 2, 3, if *on { GREEN } else { BTN_LO });
            p.text_center(x + 4, 125.0, w - 4, label, INK);
        }
    }
    // 28 slider backgrounds, 14 per row.
    for n in 0..28 {
        let x = 13 + 15 * (n % 14);
        let y = 164 + 65 * (n / 14);
        let f = n as f32 / 27.0;
        p.fill(x, y, 14, 63, [52, 52, 82]);
        p.sunken(x + 5, y + 1, 4, 61, BLACK);
        let zero = 31;
        let level = 61 - (f * 60.0) as i32;
        let (a, b) = (level.min(zero), level.max(zero));
        p.fill(x + 5, y + 1 + a, 4, b - a + 1, spectrum(f));
    }
    for (y, down) in [(164, false), (176, true)] {
        p.button(0, y, 11, 11, down);
        p.fill(2, y + 5, 7, 1, if down { ORANGE } else { INK });
    }
    for (y, down) in [(164, false), (176, true)] {
        p.button(224, y, 44, 12, down);
        p.text_center(224, y as f32 + 6.0, 44, "PRESETS", INK);
    }
    // Graph background, line colours and preamp line.
    p.fill(0, 294, 113, 19, BLACK);
    for x in (4..113).step_by(11) {
        p.fill(x, 294, 1, 19, [26, 30, 46]);
    }
    p.fill(0, 303, 113, 1, [40, 44, 66]);
    for y in 0..19 {
        p.px(115, 294 + y, spectrum(1.0 - y as f32 / 18.0));
    }
    p.fill(0, 314, 113, 1, GOLD);
    p
}

fn pledit_sheet() -> P {
    let mut p = P::new(280, 186, FACE);
    for (y, active) in [(0, true), (21, false)] {
        let gold = if active { GOLD } else { GOLD_DIM };
        // Left corner, title, tile, right corner.
        for (x, w) in [(0, 25), (26, 100), (127, 25), (153, 25)] {
            p.fill(x, y, w, 20, FACE_DARK);
            p.fill(x, y, w, 1, FACE_LIGHT);
            for yy in [7, 10] {
                p.fill(x, y + yy, w, 1, gold);
                p.fill(x, y + yy + 1, w, 1, EDGE_LO);
            }
        }
        p.fill(0, y, 1, 20, FACE_LIGHT);
        p.fill(177, y, 1, 20, EDGE_LO);
        p.fill(30, y + 5, 92, 11, FACE_DARK);
        p.text_center(
            26,
            y as f32 + 10.0,
            100,
            "RUSTAMP PLAYLIST",
            if active { BTN_HI } else { LABEL },
        );
        // Close button inside the right corner.
        p.fill(165, y + 3, 13, 10, FACE_DARK);
        p.button(167, y + 3, 9, 9, false);
        p.art(169, y + 5, &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"], INK);
    }
    // Side tiles.
    p.fill(0, 42, 12, 29, FACE);
    p.fill(0, 42, 1, 29, EDGE_HI);
    p.fill(11, 42, 1, 29, EDGE_LO);
    p.fill(31, 42, 20, 29, FACE);
    p.fill(31, 42, 1, 29, EDGE_HI);
    p.fill(31 + 19, 42, 1, 29, EDGE_LO);
    p.sunken(31 + 5, 41, 8, 31, FACE_DARK);
    // Bottom bar pieces: left (125), tile (25), visualizer (75), right (150).
    for (x, w) in [(0, 125), (126, 150), (179, 25), (205, 75)] {
        p.fill(x, 72, w, 38, FACE);
        p.fill(x, 72, w, 1, EDGE_LO);
        p.fill(x, 109, w, 1, EDGE_LO);
    }
    p.fill(0, 72, 1, 38, EDGE_HI);
    for (i, label) in ["ADD", "REM", "SEL", "MISC"].iter().enumerate() {
        let x = 14 + i as i32 * 29;
        p.button(x, 80, 22, 18, false);
        p.text_center(x, 89.0, 22, label, INK);
    }
    let rx = 126;
    p.sunken(rx + 7, 82, 88, 8, BLACK);
    p.sunken(rx + 66, 95, 28, 8, BLACK);
    // Mini transport: prev, play, pause, stop, next, eject.
    let mini: [&[&str]; 6] = [
        &["#..#", "#.##", "####", "#.##", "#..#"],
        &["#...", "##..", "###.", "##..", "#..."],
        &["#.#.", "#.#.", "#.#.", "#.#.", "#.#."],
        &["####", "####", "####", "####", "####"],
        &["#..#", "##.#", "####", "##.#", "#..#"],
        &[".##.", "####", "....", "####", "...."],
    ];
    for (i, art) in mini.iter().enumerate() {
        p.art(rx + 7 + i as i32 * 9, 97, art, BTN);
    }
    p.button(rx + 106, 80, 22, 18, false);
    p.text_center(rx + 106, 85.5, 22, "LIST", INK);
    p.text_center(rx + 106, 92.5, 22, "OPTS", INK);
    for i in 0..3 {
        for j in 0..=i {
            p.px(rx + 146 - j * 3, 106 - (i - j) * 3, BTN_HI);
        }
    }
    p.fill(rx + 149, 72, 1, 38, EDGE_LO);
    for (x, down) in [(52, false), (61, true)] {
        p.button(x, 53, 8, 18, down);
        p.fill(x + 2, 61, 4, 1, INK);
    }
    p
}

/// Draws `p` `HIRES` times larger, its recorded labels in a smooth font on the same 5×6 grid.
fn smooth(p: P) -> RgbaImage {
    let k = HIRES;
    let (w, h) = (p.0.width(), p.0.height());
    let mut big = image::imageops::resize(&p.0, w * k, h * k, image::imageops::FilterType::Nearest);
    let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).expect("bundled font");
    // Size the font so its capitals fill the 6-pixel cell height of the pixel font.
    let cap = font
        .outline(font.glyph_id('H'))
        .map(|o| (o.bounds.max.y - o.bounds.min.y).abs() / font.units_per_em().unwrap_or(2048.0))
        .unwrap_or(0.73);
    let scale = PxScale::from(6.0 * k as f32 * 0.96 / cap);
    let kf = k as f32;
    // Where a capital's ink really sits around the baseline, as drawn (anti-aliased edges included).
    let (cap_top, cap_bottom) = font
        .outline_glyph(font.glyph_id('H').with_scale_and_position(scale, point(0.0, 0.0)))
        .map(|o| (o.px_bounds().min.y, o.px_bounds().max.y))
        .unwrap_or((-cap * scale.y, 0.0));
    for l in p.1.unwrap_or_default() {
        // Lay the word out on its pitch, each letter's ink centred in its cell.
        let baseline = match l.centre {
            Some((_, cy)) => cy * kf - (cap_top + cap_bottom) / 2.0,
            None => (l.y as f32 + 6.0) * kf,
        };
        let mut glyphs = Vec::new();
        for (i, ch) in l.text.chars().enumerate() {
            let glyph = font.glyph_id(ch).with_scale_and_position(scale, point(0.0, baseline));
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let b = outline.px_bounds();
            let cell = (i as f32 * l.pitch + 2.5) * kf;
            let left = (cell - (b.min.x + b.max.x) / 2.0).round() as i32 + b.min.x as i32;
            glyphs.push((outline, left));
        }
        // Centred labels: shift the whole word so its ink is centred on the point.
        let shift = match l.centre {
            Some((cx, _)) if !glyphs.is_empty() => {
                let min = glyphs.iter().map(|(_, left)| *left).min().unwrap_or(0);
                let max = glyphs
                    .iter()
                    .map(|(o, left)| left + o.px_bounds().width() as i32 + 1)
                    .max()
                    .unwrap_or(0);
                (cx * kf - (min + max) as f32 / 2.0).round() as i32
            }
            _ => (l.x * kf).round() as i32,
        };
        for (outline, left) in glyphs {
            let top = outline.px_bounds().min.y as i32;
            // Two passes a hi-res pixel apart: a touch of weight, like the pixel font's strokes.
            for bold in 0..2 {
                outline.draw(|gx, gy, cov| {
                    let (x, y) = (shift + left + gx as i32 + bold, top + gy as i32);
                    if x < 0 || y < 0 || x as u32 >= big.width() || y as u32 >= big.height() {
                        return;
                    }
                    let px = big.get_pixel_mut(x as u32, y as u32);
                    for c in 0..3 {
                        px.0[c] = (px.0[c] as f32 + (l.color[c] as f32 - px.0[c] as f32) * cov) as u8;
                    }
                });
            }
        }
    }
    big
}

fn paint_all() -> Vec<P> {
    Sheet::ALL
        .iter()
        .map(|s| match s {
            Sheet::Main => main_sheet(),
            Sheet::Titlebar => titlebar_sheet(),
            Sheet::CButtons => cbuttons_sheet(),
            Sheet::Numbers => numbers_sheet(),
            Sheet::PlayPaus => playpaus_sheet(),
            Sheet::Text => text_sheet(),
            Sheet::Volume => slider_sheet(68, 0, false),
            Sheet::Balance => slider_sheet(38, 9, true),
            Sheet::MonoSter => monoster_sheet(),
            Sheet::PosBar => posbar_sheet(),
            Sheet::ShufRep => shufrep_sheet(),
            Sheet::EqMain => eqmain_sheet(),
            Sheet::PlEdit => pledit_sheet(),
        })
        .collect()
}

pub fn build() -> Skin {
    let sheets = paint_all().into_iter().map(|p| p.0).collect();
    RECORD.with(|r| r.set(true));
    let hires = paint_all().into_iter().map(|p| Some(smooth(p))).collect();
    RECORD.with(|r| r.set(false));
    let mut vis = [[0, 0, 0]; 24];
    vis[1] = [24, 33, 41];
    for i in 0..16 {
        vis[2 + i] = spectrum(1.0 - i as f32 / 15.0);
    }
    for (i, v) in [255u8, 214, 178, 144, 110].iter().enumerate() {
        vis[18 + i] = [*v, *v, *v];
    }
    vis[23] = [150, 150, 150];
    Skin {
        sheets,
        hires,
        vis,
        pl: PlColors {
            normal: GREEN,
            current: [255, 255, 255],
            normal_bg: BLACK,
            selected_bg: [0, 0, 198],
        },
    }
}

#[cfg(test)]
mod centring {
    use super::*;

    /// (sheet, x, y, w, h, label): areas where a label should sit in the middle, in skin pixels.
    /// For buttons with an LED the area is the space right of the LED.
    fn boxes() -> Vec<(Sheet, f32, f32, f32, f32, &'static str)> {
        let mut v = vec![
            (Sheet::Titlebar, 27.0, 0.0, 275.0, 14.0, "RUSTAMP title"),
            (Sheet::EqMain, 0.0, 134.0, 275.0, 14.0, "EQUALIZER title"),
            (Sheet::EqMain, 224.0, 164.0, 44.0, 12.0, "PRESETS"),
            (Sheet::EqMain, 15.0, 119.0, 20.0, 12.0, "ON"),
            (Sheet::EqMain, 41.0, 119.0, 26.0, 12.0, "AUTO"),
            (Sheet::ShufRep, 5.0, 0.0, 22.0, 15.0, "REP"),
            (Sheet::ShufRep, 33.0, 0.0, 41.0, 15.0, "SHUFFLE"),
            (Sheet::ShufRep, 5.0, 61.0, 17.0, 12.0, "EQ"),
            (Sheet::ShufRep, 28.0, 61.0, 17.0, 12.0, "PL"),
            (Sheet::PlEdit, 26.0, 0.0, 100.0, 20.0, "PLAYLIST title"),
            // LIST is the upper of two lines: its band is centred on 85.5.
            (Sheet::PlEdit, 232.0, 80.0, 22.0, 11.0, "LIST"),
        ];
        for (i, l) in ["ADD", "REM", "SEL", "MISC"].iter().enumerate() {
            v.push((Sheet::PlEdit, 14.0 + i as f32 * 29.0, 80.0, 22.0, 18.0, l));
        }
        v
    }

    /// Offset of the lettering's centre from the area's centre, in skin pixels.
    pub fn offsets() -> Vec<(&'static str, f32, f32)> {
        RECORD.with(|r| r.set(true));
        let plain: Vec<RgbaImage> = paint_all()
            .into_iter()
            .map(|p| {
                image::imageops::resize(
                    &p.0,
                    p.0.width() * HIRES,
                    p.0.height() * HIRES,
                    image::imageops::FilterType::Nearest,
                )
            })
            .collect();
        let lettered: Vec<RgbaImage> = paint_all().into_iter().map(smooth).collect();
        RECORD.with(|r| r.set(false));
        let k = HIRES as f32;
        // Height of capitals as drawn, from a word without descenders (the RUSTAMP title).
        let cap_ink = {
            let (a, b) = (&plain[Sheet::Titlebar as usize], &lettered[Sheet::Titlebar as usize]);
            let rows: Vec<u32> = (0..(14.0 * k) as u32)
                .filter(|&yy| {
                    ((27.0 * k) as u32..(302.0 * k) as u32).any(|xx| a.get_pixel(xx, yy) != b.get_pixel(xx, yy))
                })
                .collect();
            (rows.last().unwrap() + 1 - rows[0]) as f32 / k
        };
        boxes()
            .into_iter()
            .map(|(sheet, x, y, w, h, name)| {
                let (a, b) = (&plain[sheet as usize], &lettered[sheet as usize]);
                let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
                for yy in (y * k) as u32..((y + h) * k) as u32 {
                    for xx in (x * k) as u32..((x + w) * k) as u32 {
                        let (p, q) = (a.get_pixel(xx, yy).0, b.get_pixel(xx, yy).0);
                        if (0..3).any(|c| (p[c] as i32 - q[c] as i32).abs() > 40) {
                            (x0, y0, x1, y1) = (x0.min(xx), y0.min(yy), x1.max(xx + 1), y1.max(yy + 1));
                        }
                    }
                }
                let dx = (x0 + x1) as f32 / 2.0 / k - (x + w / 2.0);
                // Down: the capitals' top edge (a Q's tail does not count) against where it belongs.
                let dy = (y0 as f32 / k + cap_ink / 2.0) - (y + h / 2.0);
                (name, dx, dy)
            })
            .collect()
    }

    #[test]
    fn labels_are_centred() {
        let mut worst = 0.0f32;
        for (name, dx, dy) in offsets() {
            eprintln!("{name:16} dx {dx:+.2}  dy {dy:+.2}");
            worst = worst.max(dx.abs()).max(dy.abs());
        }
        assert!(worst <= 0.3, "a label is {worst:.2} skin pixels off centre");
    }
}
