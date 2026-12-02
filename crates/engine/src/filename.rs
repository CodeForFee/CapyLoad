//! Server-controlled names are hostile input: never let one leave the target folder.
use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A single safe Windows path component.
pub fn sanitize(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        // Bidi overrides make "exe.jpg" out of "gpj.exe".
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    // Superscript digits are reserved device suffixes too (COM¹).
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase().replace('¹', "1").replace('²', "2").replace('³', "3");
    if RESERVED.contains(&stem.as_str()) {
        s.insert(0, '_');
    }
    if s.is_empty() {
        return "download".into();
    }
    // Keep room for " (99)" and ".capy.json" inside NTFS's 255 UTF-16 units.
    if s.encode_utf16().count() > 200 {
        let ext = s.rfind('.').map(|i| s[i..].to_string()).filter(|e| e.len() <= 16).unwrap_or_default();
        let mut stem = String::new();
        let mut units = ext.encode_utf16().count();
        for c in s.chars() {
            units += c.len_utf16();
            if units > 200 {
                break;
            }
            stem.push(c);
        }
        s = stem.trim_end_matches(['.', ' ']).to_string() + &ext;
    }
    s
}

/// RFC 6266: `filename*` wins over `filename`.
pub fn from_disposition(h: &str) -> Option<String> {
    let mut plain = None;
    for part in split_params(h) {
        let Some((k, v)) = part.split_once('=') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "filename*" => {
                let mut it = v.trim_matches('"').splitn(3, '\'');
                let (cs, _, val) = (it.next()?, it.next(), it.next());
                if let Some(val) = val {
                    let raw: Vec<u8> = percent_decode_str(val).collect();
                    let s = if cs.eq_ignore_ascii_case("iso-8859-1") {
                        raw.iter().map(|&b| b as char).collect()
                    } else {
                        String::from_utf8_lossy(&raw).into_owned()
                    };
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
            "filename" => {
                let s = match v.strip_prefix('"') {
                    Some(q) => q.trim_end_matches('"').replace("\\\"", "\""),
                    None => v.to_string(),
                };
                // Many servers percent-encode here although the RFC says not to.
                let s = if s.contains('%') { percent_decode_str(&s).decode_utf8().map(|c| c.into_owned()).unwrap_or(s) } else { s };
                if !s.is_empty() {
                    plain = Some(s);
                }
            }
            _ => {}
        }
    }
    plain
}

fn split_params(h: &str) -> Vec<&str> {
    let (mut out, mut start, mut quoted, mut esc) = (Vec::new(), 0, false, false);
    for (i, c) in h.char_indices() {
        match c {
            _ if esc => esc = false,
            '\\' if quoted => esc = true,
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&h[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&h[start..]);
    out
}

pub fn from_url(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let seg = u.path_segments()?.rfind(|s| !s.is_empty())?;
    Some(percent_decode_str(seg).decode_utf8_lossy().into_owned())
}

fn ext_for(mime: &str) -> Option<&'static str> {
    Some(match mime.split(';').next()?.trim().to_ascii_lowercase().as_str() {
        "application/zip" => "zip",
        "application/pdf" => "pdf",
        "application/x-7z-compressed" => "7z",
        "application/vnd.rar" | "application/x-rar-compressed" => "rar",
        "application/json" => "json",
        "application/x-bittorrent" => "torrent",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "text/html" => "html",
        "text/plain" => "txt",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        _ => return None,
    })
}

pub fn choose(disposition: Option<&str>, url: &str, mime: Option<&str>) -> String {
    let mut n = sanitize(&disposition.and_then(from_disposition).or_else(|| from_url(url)).unwrap_or_default());
    if Path::new(&n).extension().is_none()
        && let Some(e) = mime.and_then(ext_for)
    {
        n = format!("{n}.{e}");
    }
    n
}

pub fn category(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref().unwrap_or("") {
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" | "wmv" | "m4v" | "ts" | "mpg" | "mpeg" | "3gp" => "Video",
        "mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "aac" | "wma" => "Music",
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "zst" | "iso" | "img" => "Archives",
        "exe" | "msi" | "msix" | "apk" | "appx" | "bat" | "cmd" | "ps1" | "jar" => "Programs",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "csv" | "odt" | "rtf" => "Documents",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "bmp" | "avif" | "heic" | "psd" => "Images",
        _ => "Other",
    }
}

pub fn part_path(p: &Path) -> PathBuf {
    append(p, ".capy")
}

pub fn journal_path(p: &Path) -> PathBuf {
    append(p, ".capy.json")
}

fn append(p: &Path, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_owned();
    o.push(s);
    o.into()
}

/// First free `name (n).ext`, also avoiding unfinished downloads.
pub fn unique(p: &Path) -> PathBuf {
    let free = |p: &Path| !p.exists() && !part_path(p).exists();
    if free(p) {
        return p.into();
    }
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..).map(|i| p.with_file_name(format!("{stem} ({i}){ext}"))).find(|c| free(c)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_names_stay_single_components() {
        for (i, o) in [
            ("../../evil.exe", ".._.._evil.exe"),
            ("C:\\x\\y.txt", "C__x_y.txt"),
            ("a.txt:ads", "a.txt_ads"),
            ("con.txt", "_con.txt"),
            ("COM¹", "_COM¹"),
            ("..", "download"),
            ("  name. . ", "name"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            ("a\0b\n", "a_b_"),
        ] {
            assert_eq!(sanitize(i), o, "{i:?}");
        }
        let long = sanitize(&("đ".repeat(400) + ".zip"));
        assert!(long.encode_utf16().count() <= 200 && long.ends_with(".zip"));
    }

    #[test]
    fn disposition_forms() {
        for (h, want) in [
            ("attachment; filename=a.zip", "a.zip"),
            (r#"attachment; filename="a; b.zip""#, "a; b.zip"),
            ("attachment; filename=x.bin; filename*=UTF-8''t%E1%BA%A3i%20v%E1%BB%81.zip", "tải về.zip"),
            (r#"attachment; filename="a%20b.zip""#, "a b.zip"),
        ] {
            assert_eq!(from_disposition(h).as_deref(), Some(want), "{h}");
        }
        assert_eq!(from_disposition("inline"), None);
        assert_eq!(choose(None, "https://h/a/b%20c?x=1", Some("video/mp4")), "b c.mp4");
        assert_eq!(choose(None, "https://h/", None), "download");
    }
}
