# Rustamp

**English** · [Polski](README.pl.md)

A Linux audio and video player with the classic Winamp 2.x layout — main window, equalizer and
playlist — written in Rust.

![Rustamp](docs/screenshot.png)

## Features

- The three classic panes at their original size. Hide the equalizer or playlist and the window
  shrinks with them; in a tiling compositor the proportions hold and unused space stays transparent.
- Loads classic `.wsz` skins. The built-in skin is original pixel art.
- **Audio:** MP3, MP2, FLAC, Ogg Vorbis, Opus, WAV, AIFF, M4A (AAC, ALAC), AAC, MKA, CAF built in;
  WMA, APE, WavPack, Musepack, AC3, DTS, AMR, TTA, DSD and others through FFmpeg.
- **Video:** MP4, MKV, WebM, AVI, MOV, WMV, FLV, MPEG, TS, 3GP, OGV in a separate window (`F` or
  double click for fullscreen, `W` to hide or show it). Sound from video goes through the equalizer.
- 10-band equalizer with presets, spectrum analyzer and oscilloscope. **AUTO** loads the setting
  saved for the current track (PRESETS → "Zapisz dla tego utworu"); other tracks keep your own.
- Playlists: M3U, M3U8, PLS, XSPF.

Video and the less common audio formats need **FFmpeg** (the installer adds it).

> **Status:** early. Tested on Omarchy (Hyprland) and in an Ubuntu 24.04 container. Video is decoded
> in software, without subtitles or a choice of audio track. Bug reports are welcome.

The interface language is currently Polish.

On Omarchy the window floats by default and **Super+T** switches it to a tile and back. The
options menu (top-left corner or right click) also has "Pływające okno" to float it again.

## Install

Once a [release](https://github.com/seekator/rustamp/releases) is published (prebuilt, x86_64,
glibc 2.31+):

```sh
tar xzf rustamp-*-x86_64-linux.tar.gz
cd rustamp-*-x86_64-linux
./install.sh
```

From source (Omarchy/Arch and Ubuntu/Debian):

```sh
git clone https://github.com/seekator/rustamp.git
cd rustamp
./install.sh
```

The installer asks before installing system packages or Rust (via rustup). Options: `--system`,
`--tiled` (do not float the window on Hyprland), `--no-hypr`, `--no-deps`, `--build`, `--uninstall`,
`-y`. On Omarchy it adds window rules in `~/.config/hypr/rustamp.lua`.

To build by hand you need Rust 1.92+ and the ALSA headers: `cargo build --release --locked`.

## Using it

| Key | Action | Key | Action |
|---|---|---|---|
| Z / X / C / V / B | previous / play / pause / stop / next | ← → ↑ ↓ | seek, volume |
| S / R | shuffle / repeat | J | jump to track |
| L / Shift+L | add files / folder | Ctrl+L / Ctrl+S | load / save playlist |
| Alt+G / Alt+E | equalizer / playlist | Ctrl +/−, Ctrl+D | size |
| W / F | video window / fullscreen | Alt+S | load skin |

Right-click the player for the menu. `rustamp --help` lists the command line options;
`rustamp --export-skin template.wsz` writes the built-in skin as a starting point for your own.

Not supported: windowshade mode, "modern" `.wal` skins, internet radio, media keys (MPRIS).

## License

[MIT](LICENSE). Third-party crates keep their own licenses (for example Symphonia is MPL-2.0).
Rustamp is not affiliated with the owners of the Winamp trademark and ships none of their artwork.
