//! Rustamp — a Winamp-style music player for Linux.

mod app;
mod audio;
mod config;
mod decoder;
mod eq;
mod ffmpeg;
mod font;
mod hypr;
mod media;
mod playlist;
mod skin;
mod skin_default;
mod video;
mod vis;

use std::path::PathBuf;

const HELP: &str = "\
Rustamp — Winamp-style music player

Usage: rustamp [OPTIONS] [FILES/FOLDERS/PLAYLISTS...]

Options:
  -e, --enqueue   add the given files to the playlist instead of replacing it
      --skin FILE      use a classic .wsz skin
      --export-skin FILE   write the built-in skin as .wsz (a template for your own)
  -h, --help      show this help
  -V, --version   show version

Keys: Z prev · X play · C pause · V stop · B next · ←/→ seek · ↑/↓ volume
      L add files · Shift+L add folder · Ctrl+L load playlist · Ctrl+S save playlist
      S shuffle · R repeat · Del remove · Ctrl+↑/↓ move selection · Enter play selected
      J jump to track · W video window · F fullscreen · Alt+G equalizer · Alt+E playlist · Ctrl+D double size
      Ctrl +/- resize · Alt+S load skin · Ctrl+T always on top
";

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let mut enqueue = false;
    let mut files = Vec::new();
    let mut skin = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                print!("{HELP}");
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("rustamp {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("-e" | "--enqueue") => enqueue = true,
            Some("--skin") => {
                skin = args
                    .next()
                    .map(|p| std::fs::canonicalize(&p).unwrap_or_else(|_| p.into()))
            }
            Some("--export-skin") => {
                let Some(out) = args.next() else {
                    eprintln!("--export-skin needs a file name");
                    std::process::exit(2);
                };
                if let Err(e) = skin_default::build().export(std::path::Path::new(&out)) {
                    eprintln!("{e:#}");
                    std::process::exit(1);
                }
                return Ok(());
            }
            Some("--probe") => {
                let paths: Vec<PathBuf> = std::env::args_os().skip(2).map(PathBuf::from).collect();
                std::process::exit(probe(&paths));
            }
            _ => files.push(std::fs::canonicalize(&arg).unwrap_or_else(|_| PathBuf::from(arg))),
        }
    }

    let mut cfg = config::Config::load();
    if skin.is_some() {
        cfg.skin = skin;
    }
    if !cfg.scale.is_finite() || !(0.5..=8.0).contains(&cfg.scale) {
        cfg.scale = 1.25;
    }
    let level = if cfg.always_on_top {
        eframe::egui::WindowLevel::AlwaysOnTop
    } else {
        eframe::egui::WindowLevel::Normal
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_window_level(level)
            .with_title("Rustamp")
            .with_app_id("rustamp")
            .with_decorations(false)
            .with_transparent(true)
            .with_inner_size(app::window_size(&cfg, cfg.scale))
            .with_min_inner_size([app::WIDTH, app::PANE])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Rustamp",
        options,
        Box::new(move |cc| Ok(Box::new(app::RustampApp::new(cc, cfg, files, enqueue)))),
    )
}

/// `--probe`: fully decodes each file without opening a window and reports what was found.
fn probe(paths: &[PathBuf]) -> i32 {
    let mut failures = 0;
    for path in paths {
        let started = std::time::Instant::now();
        let result = decoder::open(path).and_then(|mut src| {
            let mut buf = Vec::new();
            let mut frames = 0usize;
            let mut peak = 0f32;
            while src.decode_next(&mut buf)? {
                frames += buf.len() / 2;
                peak = buf.iter().fold(peak, |m, s| m.max(s.abs()));
                buf.clear();
            }
            let decoded = frames as f64 / src.sample_rate() as f64;
            let seek = src.seek(decoded / 2.0)?;
            Ok((src.info(), src.duration(), decoded, peak, seek))
        });
        let meta = playlist::read_meta(path);
        match result {
            Ok((info, dur, decoded, peak, seek)) => println!(
                "OK   {} | {info} | header {:.2}s, decoded {decoded:.2}s, peak {peak:.2}, seek→{seek:.2}s | {:?} - {:?} | {:.0} ms",
                path.display(),
                dur.unwrap_or(-1.0),
                meta.artist,
                meta.title,
                started.elapsed().as_secs_f64() * 1000.0,
            ),
            Err(e) => {
                failures += 1;
                println!("FAIL {} | {e:#}", path.display());
            }
        }
    }
    failures
}
