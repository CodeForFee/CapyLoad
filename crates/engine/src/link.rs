//! What kind of link is this, and what does it really point at?
use crate::Error;
use base64::Engine;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Http,
    Ftp,
    Sftp,
    Hls,
    Site,
    Torrent,
    Metalink,
}

pub struct Link {
    pub url: String,
    pub kind: Kind,
    /// Taken out of the link so it is never stored or shown in clear.
    pub login: Option<(String, String)>,
}

const SITES: [&str; 16] = [
    "youtube.com", "youtu.be", "vimeo.com", "dailymotion.com", "tiktok.com", "facebook.com", "fb.watch", "instagram.com",
    "twitter.com", "x.com", "twitch.tv", "bilibili.com", "b23.tv", "bilibili.tv", "soundcloud.com", "reddit.com",
];

fn is_site(host: &str) -> bool {
    SITES.iter().any(|s| host == *s || host.strip_suffix(s).is_some_and(|p| p.ends_with('.')))
}

pub fn parse(raw: &str) -> Result<Link, Error> {
    let raw = raw.trim();
    let bad = || Error::Other(format!("unsupported link: {}", raw.chars().take(200).collect::<String>()));
    if raw.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:")) {
        return Ok(Link { url: raw.into(), kind: Kind::Torrent, login: None });
    }
    // Schemes the url crate treats as opaque.
    let rewritten = [("webdavs://", "https://"), ("webdav://", "http://"), ("davs://", "https://"), ("dav://", "http://")]
        .iter()
        .find_map(|(a, b)| raw.strip_prefix(a).map(|r| format!("{b}{r}")))
        .or_else(|| raw.strip_prefix("ipfs://").map(|r| format!("https://dweb.link/ipfs/{}", r.trim_start_matches("ipfs/"))));
    let mut u = Url::parse(rewritten.as_deref().unwrap_or(raw)).map_err(|_| bad())?;
    if u.host_str().is_none_or(str::is_empty) {
        return Err(bad());
    }
    let mut login = None;
    if !u.username().is_empty() {
        let dec = |s: &str| percent_decode_str(s).decode_utf8_lossy().into_owned();
        login = Some((dec(u.username()), dec(u.password().unwrap_or(""))));
        let _ = u.set_username("");
        let _ = u.set_password(None);
    }
    let kind = match u.scheme() {
        "ftp" | "ftps" => Kind::Ftp,
        "sftp" => Kind::Sftp,
        "http" | "https" => {
            u = direct(u);
            let path = u.path().to_ascii_lowercase();
            let host = u.host_str().unwrap_or("").trim_start_matches("www.").to_string();
            match path.rsplit('.').next().unwrap_or("") {
                "m3u8" => Kind::Hls,
                "mpd" => Kind::Site,
                "torrent" => Kind::Torrent,
                "metalink" | "meta4" => Kind::Metalink,
                _ if is_site(&host) => Kind::Site,
                _ => Kind::Http,
            }
        }
        _ => return Err(bad()),
    };
    Ok(Link { url: u.into(), kind, login })
}

/// Public share pages -> the file itself.
fn direct(mut u: Url) -> Url {
    let host = u.host_str().unwrap_or("").to_string();
    let seg: Vec<String> = u.path_segments().map(|s| s.map(String::from).collect()).unwrap_or_default();
    let query = |k: &str| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned());
    let to = |s: String| Url::parse(&s).ok();
    let new = match host.as_str() {
        "drive.google.com" | "docs.google.com" if !seg.iter().any(|s| s == "folders") => {
            let id = match seg.iter().position(|s| s == "d") {
                Some(i) if seg[0] == "file" => seg.get(i + 1).cloned(),
                _ if seg.first().is_some_and(|s| s == "uc" || s == "open") => query("id"),
                _ => None,
            };
            let id = id.filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
            id.and_then(|i| to(format!("https://drive.usercontent.google.com/download?id={i}&export=download&confirm=t")))
        }
        "www.dropbox.com" | "dropbox.com" if !seg.is_empty() => {
            let keep: Vec<_> = u.query_pairs().filter(|(k, _)| k != "dl").map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
            u.query_pairs_mut().clear().extend_pairs(keep).append_pair("dl", "1");
            None
        }
        "1drv.ms" | "onedrive.live.com" => {
            let id = BASE64_URL_SAFE_NO_PAD.encode(u.as_str());
            to(format!("https://api.onedrive.com/v1.0/shares/u!{id}/root/content"))
        }
        // A page in another language: yt-dlp knows only the plain address.
        h if (h == "bilibili.com" || h.ends_with(".bilibili.com")) && seg.len() > 1 && is_locale(&seg[0]) => {
            to(format!("{}://{h}/{}{}", u.scheme(), seg[1..].join("/"), u.query().map_or(String::new(), |q| format!("?{q}"))))
        }
        "github.com" if seg.len() > 4 && seg[2] == "blob" => {
            to(format!("https://raw.githubusercontent.com/{}/{}/{}", seg[0], seg[1], seg[3..].join("/")))
        }
        _ => None,
    };
    new.unwrap_or(u)
}

/// `zh-Hans`, `en`.
fn is_locale(s: &str) -> bool {
    let (lang, script) = s.split_once('-').unwrap_or((s, ""));
    lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase()) && script.len() <= 4 && script.bytes().all(|b| b.is_ascii_alphabetic())
}

pub fn basic(login: &(String, String)) -> String {
    format!("Basic {}", BASE64_STANDARD.encode(format!("{}:{}", login.0, login.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_share_pages() {
        let k = |s: &str| parse(s).unwrap().kind;
        assert_eq!(k("magnet:?xt=urn:btih:abc"), Kind::Torrent);
        assert_eq!(k("https://h/a.torrent?x"), Kind::Torrent);
        assert_eq!(k("https://h/live/index.M3U8"), Kind::Hls);
        assert_eq!(k("https://www.youtube.com/watch?v=1"), Kind::Site);
        assert_eq!(k("https://music.youtube.com/watch?v=1"), Kind::Site);
        assert_eq!(k("https://notyoutube.com/a.zip"), Kind::Http);
        assert_eq!(k("sftp://h/a"), Kind::Sftp);
        for s in ["file:///c:/x", "javascript:alert(1)", "c:\\x", "http://", "data:text/plain,x", "x"] {
            assert!(parse(s).is_err(), "{s}");
        }
        let l = parse("ftp://me:p%40ss@h/f").unwrap();
        assert_eq!((l.url.as_str(), l.login), ("ftp://h/f", Some(("me".into(), "p@ss".into()))));
        let u = |s: &str| parse(s).unwrap().url;
        assert_eq!(u("https://drive.google.com/file/d/AB_c-1/view?usp=sharing"), "https://drive.usercontent.google.com/download?id=AB_c-1&export=download&confirm=t");
        assert_eq!(u("https://www.dropbox.com/scl/fi/x/a.zip?rlkey=k&dl=0"), "https://www.dropbox.com/scl/fi/x/a.zip?rlkey=k&dl=1");
        assert_eq!(u("https://github.com/o/r/blob/main/d/a.txt"), "https://raw.githubusercontent.com/o/r/main/d/a.txt");
        assert_eq!(u("webdavs://h/a.zip"), "https://h/a.zip");
        assert_eq!(u("ipfs://bafy/a"), "https://dweb.link/ipfs/bafy/a");
        // Bilibili: short links, episodes, parts, and pages in another language.
        for s in ["https://b23.tv/AbC12x", "https://www.bilibili.tv/en/play/1000677/10098299", "https://www.bilibili.tv/vi/video/4801837602576896", "https://www.bilibili.com/bangumi/play/ep21495", "https://m.bilibili.com/video/BV1uT1QzbEmM"] {
            assert_eq!(k(s), Kind::Site, "{s}");
        }
        assert_eq!(u("https://www.bilibili.com/zh-Hans/video/BV1uT1QzbEmM/?p=2"), "https://www.bilibili.com/video/BV1uT1QzbEmM/?p=2");
        assert_eq!(u("https://www.bilibili.com/video/BV1uT1QzbEmM?p=2"), "https://www.bilibili.com/video/BV1uT1QzbEmM?p=2");
        assert_eq!(u("https://www.bilibili.com/v/popular/all"), "https://www.bilibili.com/v/popular/all");
    }
}
