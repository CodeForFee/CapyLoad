//! Look before downloading: what is inside a remote ZIP, which files does a page link to.
use crate::http::{self, Request};
use crate::{Error, filename};
use reqwest::{Client, header};
use serde::Serialize;
use std::time::Duration;
use url::Url;

#[derive(Serialize, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
}

fn bad(m: &str) -> Error {
    Error::Other(m.into())
}

async fn range(c: &Client, url: &str, start: u64, end: u64) -> Result<Vec<u8>, Error> {
    let r = c.get(url).header(header::RANGE, format!("bytes={start}-{}", end - 1)).timeout(Duration::from_secs(30));
    let r = r.send().await?;
    if r.status().as_u16() != 206 || r.content_length() != Some(end - start) {
        return Err(Error::BadRange);
    }
    Ok(r.bytes().await?.to_vec())
}

fn u16at(b: &[u8], i: usize) -> Option<u64> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as u64)
}
fn u32at(b: &[u8], i: usize) -> Option<u64> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as u64)
}
fn u64at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

/// `(offset, size)` of the central directory; `tail` is the last part of a file of `len` bytes.
fn directory(tail: &[u8], len: u64) -> Option<(u64, u64)> {
    let at = (0..=tail.len().checked_sub(22)?).rev().find(|&i| tail[i..].starts_with(b"PK\x05\x06"))?;
    let (mut size, mut off) = (u32at(tail, at + 12)?, u32at(tail, at + 16)?);
    if size == 0xFFFF_FFFF || off == 0xFFFF_FFFF {
        let z = (0..at).rev().find(|&i| tail[i..].starts_with(b"PK\x06\x06"))?;
        (size, off) = (u64at(tail, z + 40)?, u64at(tail, z + 48)?);
    }
    (off.checked_add(size)? <= len).then_some((off, size))
}

fn entries(dir: &[u8]) -> Vec<Entry> {
    let (mut out, mut i) = (Vec::new(), 0);
    while dir.get(i..i + 4) == Some(b"PK\x01\x02") {
        let Some((n, x, c)) = u16at(dir, i + 28).zip(u16at(dir, i + 30)).zip(u16at(dir, i + 32)).map(|((a, b), c)| (a, b, c)) else { break };
        let (n, x, c) = (n as usize, x as usize, c as usize);
        let Some(name) = dir.get(i + 46..i + 46 + n) else { break };
        let mut size = u32at(dir, i + 24).unwrap_or(0);
        if size == 0xFFFF_FFFF
            && let Some(extra) = dir.get(i + 46 + n..i + 46 + n + x)
        {
            let mut k = 0;
            while let (Some(id), Some(l)) = (u16at(extra, k), u16at(extra, k + 2)) {
                if id == 1 {
                    size = u64at(extra, k + 4).unwrap_or(size);
                    break;
                }
                k += 4 + l as usize;
            }
        }
        out.push(Entry { name: String::from_utf8_lossy(name).into_owned(), size });
        i += 46 + n + x + c;
    }
    out
}

pub async fn zip(req: &Request) -> Result<Vec<Entry>, Error> {
    let c = http::clients(req)?.remove(0);
    let url = &req.urls[0];
    let p = http::probe(&c, url).await?;
    let len = p.remote.total.filter(|_| p.remote.ranges).ok_or(Error::BadRange)?;
    drop(p);
    // The end record sits within the last 64 KB plus its own size.
    let start = len.saturating_sub((64 << 10) + 1024);
    if len == 0 {
        return Err(bad("not a ZIP file"));
    }
    let tail = range(&c, url, start, len).await?;
    let (off, size) = directory(&tail, len).ok_or_else(|| bad("not a ZIP file"))?;
    if size > 64 << 20 {
        return Err(bad("ZIP directory too large to preview"));
    }
    let dir = if size == 0 {
        vec![]
    } else if off >= start {
        tail[(off - start) as usize..(off - start + size) as usize].to_vec()
    } else {
        range(&c, url, off, off + size).await?
    };
    Ok(entries(&dir))
}

/// Links on a page that look like files, in page order, without repeats.
pub async fn page(req: &Request) -> Result<Vec<String>, Error> {
    let c = http::clients(req)?.remove(0);
    let mut r = c.get(&req.urls[0]).timeout(Duration::from_secs(30)).send().await?;
    if !r.status().is_success() {
        return Err(Error::Status(r.status().as_u16()));
    }
    let base = r.url().clone();
    let mut html = Vec::new();
    while let Some(b) = r.chunk().await? {
        html.extend_from_slice(&b);
        if html.len() > 16 << 20 {
            return Err(bad("page too large"));
        }
    }
    Ok(links(&base, &String::from_utf8_lossy(&html)))
}

fn links(base: &Url, html: &str) -> Vec<String> {
    let mut out = Vec::new();
    // ponytail: attribute scan instead of an HTML parser; links built by scripts need the extension.
    for key in ["href=", "src="] {
        for (i, _) in html.match_indices(key) {
            let v = &html[i + key.len()..];
            let v = match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
                _ => v.split([' ', '>', '\n', '\t']).next().unwrap_or(""),
            };
            let Ok(u) = base.join(v.trim().replace("&amp;", "&").as_str()) else { continue };
            let name = u.path().rsplit('/').next().unwrap_or("");
            let page = ["html", "htm", "php", "asp", "aspx", "jsp", "css", "js"];
            let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
            let file = ext.is_some_and(|e| filename::category(name) != "Other" || ((2..=5).contains(&e.len()) && !page.contains(&e.as_str())));
            let s = u.to_string();
            if matches!(u.scheme(), "http" | "https") && file && !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_directory() {
        let mut dir = Vec::new();
        for (name, size) in [("a/b.txt", 5u32), ("c.bin", 900)] {
            let mut h = vec![0u8; 46];
            h[..4].copy_from_slice(b"PK\x01\x02");
            h[24..28].copy_from_slice(&size.to_le_bytes());
            h[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            dir.extend(h);
            dir.extend(name.bytes());
        }
        let mut file = vec![9u8; 100];
        file.extend(&dir);
        let mut end = vec![0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        end[12..16].copy_from_slice(&(dir.len() as u32).to_le_bytes());
        end[16..20].copy_from_slice(&100u32.to_le_bytes());
        file.extend(&end);
        let (off, size) = directory(&file, file.len() as u64).unwrap();
        assert_eq!((off, size), (100, dir.len() as u64));
        let e = entries(&dir);
        assert_eq!(e[1], Entry { name: "c.bin".into(), size: 900 });
        assert_eq!(e.len(), 2);
        // Damaged or hostile input: no panic, no lies.
        assert_eq!(entries(&dir[..60]).len(), 1);
        assert!(directory(&end, 22).is_none());
        assert!(directory(b"", 0).is_none());
    }

    #[test]
    fn page_links() {
        let base = Url::parse("https://h/d/").unwrap();
        let html = r#"<a href="a.zip">x</a><a href='/b.pdf?x=1&amp;y=2'>y</a><a href=c.mp4 >z</a><a href="a.zip">again</a>
            <a href="page.html">n</a><a href="javascript:x.zip">n</a><a href="file:///c.zip">n</a><a href="dir/">n</a>"#;
        assert_eq!(links(&base, html), ["https://h/d/a.zip", "https://h/b.pdf?x=1&y=2", "https://h/d/c.mp4"]);
    }
}
