//! Playlist model plus import/export of M3U/M3U8, PLS and XSPF playlists.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use lofty::prelude::*;
use serde::{Deserialize, Serialize};

/// Formats the built-in decoders play without any external program.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "mp2", "mp1", "flac", "ogg", "oga", "opus", "wav", "wave", "aif", "aiff", "aifc", "m4a", "m4b", "aac",
    "alac", "caf", "mka",
];

/// Everything that can be put on the playlist.
pub fn media_extensions() -> Vec<&'static str> {
    [
        AUDIO_EXTENSIONS,
        crate::media::FFMPEG_AUDIO_EXTENSIONS,
        crate::media::VIDEO_EXTENSIONS,
    ]
    .concat()
}

pub const PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8", "pls", "xspf"];

pub fn is_audio(path: &Path) -> bool {
    has_ext(path, &media_extensions())
}

pub fn is_playlist(path: &Path) -> bool {
    has_ext(path, PLAYLIST_EXTENSIONS)
}

fn has_ext(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| list.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Track {
    pub path: PathBuf,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    #[serde(default)]
    pub meta_loaded: bool,
}

impl Track {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            ..Default::default()
        }
    }

    pub fn display_name(&self) -> String {
        match (&self.artist, &self.title) {
            (Some(a), Some(t)) => format!("{a} - {t}"),
            (None, Some(t)) => t.clone(),
            _ => self
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.path.display().to_string()),
        }
    }
}

/// Metadata read from a file's tags.
#[derive(Debug, Default)]
pub struct Meta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
}

pub fn read_meta(path: &Path) -> Meta {
    let meta = read_tags(path);
    if meta.duration.is_some() {
        return meta;
    }
    // Video files and the rarer formats: ask ffprobe.
    match crate::media::probe(path) {
        Ok(i) => Meta {
            title: meta.title.or(i.title),
            artist: meta.artist.or(i.artist),
            album: meta.album.or(i.album),
            duration: i.duration,
        },
        Err(_) => meta,
    }
}

fn read_tags(path: &Path) -> Meta {
    let Ok(file) = lofty::read_from_path(path) else {
        return Meta::default();
    };
    let dur = file.properties().duration().as_secs_f64();
    let mut meta = Meta {
        duration: (dur > 0.0).then_some(dur),
        ..Default::default()
    };
    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        let clean = |s: Option<std::borrow::Cow<'_, str>>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        meta.title = clean(tag.title());
        meta.artist = clean(tag.artist());
        meta.album = clean(tag.album());
    }
    meta
}

/// Recursively collects audio files from a directory, sorted by path.
pub fn scan_dir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if is_audio(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Expands a dropped/opened path into audio file entries (directories and playlists included).
pub fn expand_path(path: &Path) -> Vec<Track> {
    if path.is_dir() {
        scan_dir(path).into_iter().map(Track::new).collect()
    } else if is_playlist(path) {
        import(path).unwrap_or_else(|e| {
            log::warn!("{e:#}");
            Vec::new()
        })
    } else if is_audio(path) {
        vec![Track::new(path.to_path_buf())]
    } else {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------------------------

pub fn import(path: &Path) -> Result<Vec<Track>> {
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let text = String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect()); // Latin-1 fallback for old .m3u
    let text = text.trim_start_matches('\u{feff}');
    let base = path.parent().unwrap_or(Path::new("."));
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let tracks = match ext.as_str() {
        "pls" => parse_pls(text, base),
        "xspf" => parse_xspf(text, base),
        _ if text.trim_start().starts_with("[playlist]") => parse_pls(text, base),
        _ if text.trim_start().starts_with("<?xml") => parse_xspf(text, base),
        _ => parse_m3u(text, base),
    };
    if tracks.is_empty() {
        bail!("no playable entries in {}", path.display());
    }
    Ok(tracks)
}

fn resolve(entry: &str, base: &Path) -> Option<PathBuf> {
    let entry = entry.trim();
    if entry.is_empty() {
        return None;
    }
    if entry.starts_with("spotify:") {
        return None;
    }
    let local = if let Some(rest) = entry.strip_prefix("file://") {
        // file:///home/... or file://localhost/home/...
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        percent_decode(rest)
    } else if entry.contains("://") {
        log::info!("skipping stream URL {entry}");
        return None;
    } else {
        entry.replace('\\', "/")
    };
    let p = PathBuf::from(local);
    Some(if p.is_absolute() { p } else { base.join(p) })
}

fn parse_m3u(text: &str, base: &Path) -> Vec<Track> {
    let mut out = Vec::new();
    let mut pending: Option<(Option<f64>, String)> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (dur, title) = info.split_once(',').unwrap_or((info, ""));
            let dur = dur
                .split_whitespace()
                .next()
                .and_then(|d| d.parse::<f64>().ok())
                .filter(|d| *d > 0.0);
            pending = Some((dur, title.trim().to_string()));
        } else if line.is_empty() || line.starts_with('#') {
            continue;
        } else if let Some(path) = resolve(line, base) {
            let mut t = Track::new(path);
            if let Some((dur, title)) = pending.take() {
                t.duration = dur;
                apply_display_title(&mut t, &title);
            }
            out.push(t);
        }
    }
    out
}

/// Splits an "Artist - Title" string from playlist metadata.
fn apply_display_title(t: &mut Track, s: &str) {
    if s.is_empty() {
        return;
    }
    match s.split_once(" - ") {
        Some((a, b)) => {
            t.artist = Some(a.trim().to_string());
            t.title = Some(b.trim().to_string());
        }
        None => t.title = Some(s.to_string()),
    }
}

fn parse_pls(text: &str, base: &Path) -> Vec<Track> {
    use std::collections::BTreeMap;
    let mut entries: BTreeMap<u32, Track> = BTreeMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let (field, idx) = match key.find(|c: char| c.is_ascii_digit()) {
            Some(i) => (&key[..i], key[i..].parse::<u32>().ok()),
            None => continue,
        };
        let Some(idx) = idx else { continue };
        let t = entries.entry(idx).or_default();
        match field {
            "file" => {
                if let Some(p) = resolve(value, base) {
                    t.path = p;
                }
            }
            "title" => apply_display_title(t, value.trim()),
            "length" => t.duration = value.trim().parse::<f64>().ok().filter(|d| *d > 0.0),
            _ => {}
        }
    }
    entries
        .into_values()
        .filter(|t| !t.path.as_os_str().is_empty())
        .collect()
}

fn parse_xspf(text: &str, base: &Path) -> Vec<Track> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<track") {
        let after = &rest[start..];
        let end = after
            .find("</track>")
            .map(|e| e + "</track>".len())
            .unwrap_or(after.len());
        let block = &after[..end];
        rest = &after[end..];
        let Some(loc) = xml_tag(block, "location") else {
            continue;
        };
        let Some(path) = resolve(&xml_unescape(&loc), base) else {
            continue;
        };
        let mut t = Track::new(path);
        t.title = xml_tag(block, "title").map(|s| xml_unescape(&s));
        t.artist = xml_tag(block, "creator").map(|s| xml_unescape(&s));
        t.album = xml_tag(block, "album").map(|s| xml_unescape(&s));
        t.duration = xml_tag(block, "duration")
            .and_then(|d| d.trim().parse::<f64>().ok())
            .map(|ms| ms / 1000.0);
        out.push(t);
    }
    out
}

fn xml_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = block.find(&open)? + open.len();
    let e = block[s..].find(&close)? + s;
    Some(block[s..e].trim().to_string()).filter(|v| !v.is_empty())
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_path(p: &Path) -> String {
    let mut out = String::new();
    for &b in p.to_string_lossy().as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------------------------

/// Writes the playlist; the format follows the file extension (defaults to M3U8).
pub fn export(path: &Path, tracks: &[Track]) -> Result<PathBuf> {
    let mut path = path.to_path_buf();
    if !is_playlist(&path) {
        path.set_extension("m3u8");
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let text = match ext.as_str() {
        "pls" => write_pls(tracks),
        "xspf" => write_xspf(tracks),
        _ => write_m3u(tracks),
    };
    fs::write(&path, text).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

fn secs(t: &Track) -> i64 {
    t.duration.map(|d| d.round() as i64).unwrap_or(-1)
}

fn write_m3u(tracks: &[Track]) -> String {
    let mut s = String::from("#EXTM3U\n");
    for t in tracks {
        s.push_str(&format!(
            "#EXTINF:{},{}\n{}\n",
            secs(t),
            t.display_name(),
            t.path.display()
        ));
    }
    s
}

fn write_pls(tracks: &[Track]) -> String {
    let mut s = String::from("[playlist]\n");
    for (i, t) in tracks.iter().enumerate() {
        let n = i + 1;
        s.push_str(&format!(
            "File{n}={}\nTitle{n}={}\nLength{n}={}\n",
            t.path.display(),
            t.display_name(),
            secs(t)
        ));
    }
    s.push_str(&format!("NumberOfEntries={}\nVersion=2\n", tracks.len()));
    s
}

fn write_xspf(tracks: &[Track]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n  <trackList>\n",
    );
    for t in tracks {
        s.push_str("    <track>\n");
        let location = format!("file://{}", percent_encode_path(&t.path));
        s.push_str(&format!("      <location>{}</location>\n", xml_escape(&location)));
        let title = t.title.clone().unwrap_or_else(|| t.display_name());
        s.push_str(&format!("      <title>{}</title>\n", xml_escape(&title)));
        if let Some(a) = &t.artist {
            s.push_str(&format!("      <creator>{}</creator>\n", xml_escape(a)));
        }
        if let Some(a) = &t.album {
            s.push_str(&format!("      <album>{}</album>\n", xml_escape(a)));
        }
        if let Some(d) = t.duration {
            s.push_str(&format!("      <duration>{}</duration>\n", (d * 1000.0) as u64));
        }
        s.push_str("    </track>\n");
    }
    s.push_str("  </trackList>\n</playlist>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Track> {
        vec![
            Track {
                path: "/music/Ąę & co/01 song.flac".into(),
                title: Some("Song <1>".into()),
                artist: Some("Band".into()),
                album: Some("LP".into()),
                duration: Some(183.4),
                meta_loaded: true,
            },
            Track::new("/music/other.mp3".into()),
        ]
    }

    #[test]
    fn roundtrip_all_formats() {
        let dir = std::env::temp_dir().join(format!("rustamp-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for ext in ["m3u", "m3u8", "pls", "xspf"] {
            let p = export(&dir.join(format!("list.{ext}")), &sample()).unwrap();
            let back = import(&p).unwrap();
            assert_eq!(back.len(), 2, "{ext}");
            assert_eq!(back[0].path, PathBuf::from("/music/Ąę & co/01 song.flac"), "{ext}");
            assert_eq!(back[0].title.as_deref(), Some("Song <1>"), "{ext}");
            assert_eq!(back[0].artist.as_deref(), Some("Band"), "{ext}");
            assert_eq!(back[0].duration.map(|d| d.round()), Some(183.0), "{ext}");
            assert_eq!(back[1].path, PathBuf::from("/music/other.mp3"), "{ext}");
        }
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn relative_and_windows_paths() {
        let t = parse_m3u("#EXTM3U\nsub\\a.mp3\nhttp://radio/stream\nb.ogg\n", Path::new("/base"));
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].path, PathBuf::from("/base/sub/a.mp3"));
        assert_eq!(t[1].path, PathBuf::from("/base/b.ogg"));
    }
}
