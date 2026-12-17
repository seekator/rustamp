//! Classic (2.x) skin format: a set of sprite sheets at fixed coordinates.
//!
//! The built-in skin is drawn by `skin_default.rs` into the same sheets, so the user interface
//! has a single rendering path and any classic `.wsz` skin drops in.

use std::io::{Cursor, Read};
use std::path::Path;

use anyhow::{Context, Result, bail};
use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sheet {
    Main,
    Titlebar,
    CButtons,
    Numbers,
    PlayPaus,
    Text,
    Volume,
    Balance,
    MonoSter,
    PosBar,
    ShufRep,
    EqMain,
    PlEdit,
}

impl Sheet {
    pub const ALL: [Sheet; 13] = [
        Sheet::Main,
        Sheet::Titlebar,
        Sheet::CButtons,
        Sheet::Numbers,
        Sheet::PlayPaus,
        Sheet::Text,
        Sheet::Volume,
        Sheet::Balance,
        Sheet::MonoSter,
        Sheet::PosBar,
        Sheet::ShufRep,
        Sheet::EqMain,
        Sheet::PlEdit,
    ];

    pub fn file_name(self) -> &'static str {
        match self {
            Sheet::Main => "main",
            Sheet::Titlebar => "titlebar",
            Sheet::CButtons => "cbuttons",
            Sheet::Numbers => "numbers",
            Sheet::PlayPaus => "playpaus",
            Sheet::Text => "text",
            Sheet::Volume => "volume",
            Sheet::Balance => "balance",
            Sheet::MonoSter => "monoster",
            Sheet::PosBar => "posbar",
            Sheet::ShufRep => "shufrep",
            Sheet::EqMain => "eqmain",
            Sheet::PlEdit => "pledit",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PlColors {
    pub normal: [u8; 3],
    pub current: [u8; 3],
    pub normal_bg: [u8; 3],
    pub selected_bg: [u8; 3],
}

/// Hi-res sheets are this many times larger than the skin's own pixels.
pub const HIRES: u32 = 4;

pub struct Skin {
    /// Indexed by `Sheet as usize`.
    pub sheets: Vec<RgbaImage>,
    /// `HIRES`-times larger versions of `sheets` with smooth lettering, where the built-in skin
    /// provides one; `None` for sheets that come from a loaded `.wsz`.
    pub hires: Vec<Option<RgbaImage>>,
    /// 0 background, 1 grid dots, 2..=17 spectrum (top to bottom), 18..=22 scope, 23 peaks.
    pub vis: [[u8; 3]; 24],
    pub pl: PlColors,
}

/// Skins are small; anything larger than this is not a skin.
const MAX_ENTRY: u64 = 8 * 1024 * 1024;

impl Skin {
    /// Loads a `.wsz` (zip) skin. Sheets the skin does not provide come from the built-in one.
    pub fn load(path: &Path) -> Result<Skin> {
        let file = std::fs::File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        let mut zip = zip::ZipArchive::new(file).context("not a .wsz (zip) file")?;
        let mut skin = crate::skin_default::build();
        let mut loaded = [false; Sheet::ALL.len()];
        let mut nums_ex = None;
        for i in 0..zip.len() {
            let entry = zip.by_index(i)?;
            let name = entry.name()?.replace('\\', "/").to_ascii_lowercase();
            let base = name.rsplit('/').next().unwrap_or("").to_string();
            if entry.size() > MAX_ENTRY {
                continue;
            }
            let mut data = Vec::new();
            entry.take(MAX_ENTRY).read_to_end(&mut data)?;
            let (stem, ext) = base.rsplit_once('.').unwrap_or((&base, ""));
            match ext {
                "bmp" | "png" => {
                    let Some(img) = decode(&data) else {
                        log::warn!("skin: cannot decode {base}");
                        continue;
                    };
                    if stem == "nums_ex" {
                        nums_ex = Some(img);
                    } else if let Some(s) = Sheet::ALL.iter().find(|s| s.file_name() == stem) {
                        skin.sheets[*s as usize] = img;
                        skin.hires[*s as usize] = None;
                        loaded[*s as usize] = true;
                    }
                }
                "txt" if stem == "viscolor" => parse_viscolor(&String::from_utf8_lossy(&data), &mut skin.vis),
                "txt" if stem == "pledit" => parse_pledit(&String::from_utf8_lossy(&data), &mut skin.pl),
                _ => {}
            }
        }
        if !loaded[Sheet::Main as usize] {
            bail!("skin has no main.bmp");
        }
        if let Some(img) = nums_ex {
            skin.sheets[Sheet::Numbers as usize] = img;
            skin.hires[Sheet::Numbers as usize] = None;
        }
        // Many old skins have only volume.bmp and reuse it for balance.
        if !loaded[Sheet::Balance as usize] && loaded[Sheet::Volume as usize] {
            let v = skin.sheets[Sheet::Volume as usize].clone();
            skin.sheets[Sheet::Balance as usize] = v;
            skin.hires[Sheet::Balance as usize] = None;
        }
        Ok(skin)
    }

    /// Writes the skin as a `.wsz`, a starting point for making your own.
    pub fn export(&self, path: &Path) -> Result<()> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path)?);
        let opts = zip::write::SimpleFileOptions::default();
        for s in Sheet::ALL {
            let mut bmp = Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(self.sheets[s as usize].clone())
                .to_rgb8()
                .write_to(&mut bmp, image::ImageFormat::Bmp)?;
            zip.start_file(format!("{}.bmp", s.file_name()), opts)?;
            zip.write_all(bmp.get_ref())?;
        }
        zip.start_file("viscolor.txt", opts)?;
        for c in self.vis {
            writeln!(zip, "{},{},{},", c[0], c[1], c[2])?;
        }
        zip.start_file("pledit.txt", opts)?;
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        write!(
            zip,
            "[Text]\r\nNormal={}\r\nCurrent={}\r\nNormalBG={}\r\nSelectedBG={}\r\nFont=Arial\r\n",
            hex(self.pl.normal),
            hex(self.pl.current),
            hex(self.pl.normal_bg),
            hex(self.pl.selected_bg)
        )?;
        zip.finish()?;
        Ok(())
    }
}

fn decode(data: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    reader.limits(limits);
    let mut img = reader.decode().ok()?.to_rgba8();
    // The format has no transparency for these sheets; some BMPs carry a zero alpha channel.
    for Rgba(p) in img.pixels_mut() {
        p[3] = 255;
    }
    Some(img)
}

fn parse_viscolor(text: &str, vis: &mut [[u8; 3]; 24]) {
    let rows = text.lines().filter_map(|l| {
        let mut it = l.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty());
        Some([
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
        ])
    });
    for (slot, c) in vis.iter_mut().zip(rows) {
        *slot = c;
    }
}

fn parse_pledit(text: &str, pl: &mut PlColors) {
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().trim_start_matches('#');
        let Some(rgb) = v.get(..6).and_then(|h| u32::from_str_radix(h, 16).ok()) else {
            continue;
        };
        let c = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
        match k.trim().to_ascii_lowercase().as_str() {
            "normal" => pl.normal = c,
            "current" => pl.current = c,
            "normalbg" => pl.normal_bg = c,
            "selectedbg" => pl.selected_bg = c,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_then_load_is_identical() {
        let path = std::env::temp_dir().join(format!("rustamp-skin-{}.wsz", std::process::id()));
        let a = crate::skin_default::build();
        a.export(&path).unwrap();
        let b = Skin::load(&path).unwrap();
        std::fs::remove_file(&path).ok();
        for s in Sheet::ALL {
            assert_eq!(
                a.sheets[s as usize].dimensions(),
                b.sheets[s as usize].dimensions(),
                "{s:?}"
            );
        }
        assert_eq!(a.vis, b.vis);
        assert_eq!(a.pl.selected_bg, b.pl.selected_bg);
    }

    #[test]
    fn rejects_garbage() {
        let path = std::env::temp_dir().join(format!("rustamp-bad-{}.wsz", std::process::id()));
        std::fs::write(&path, b"not a zip").unwrap();
        assert!(Skin::load(&path).is_err());
        std::fs::remove_file(&path).ok();
    }
}
