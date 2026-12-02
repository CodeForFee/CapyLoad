//! Metalink 3 (.metalink) and 4 (.meta4): one file, many mirrors, a checksum.
use crate::{Error, filename, http};
use quick_xml::events::Event;

#[derive(Debug, Default, PartialEq)]
pub struct File {
    pub name: String,
    pub sha256: Option<String>,
    pub urls: Vec<String>,
}

pub fn parse(xml: &str) -> Result<Vec<File>, Error> {
    let bad = |e: &dyn std::fmt::Display| Error::Other(format!("metalink: {e}"));
    let mut r = quick_xml::Reader::from_str(xml);
    let (mut files, mut cur) = (Vec::new(), None::<File>);
    let mut tag = String::new();
    let (mut kind, mut prio, mut text) = (String::new(), u32::MAX, String::new());
    let mut urls: Vec<(u32, String)> = Vec::new();
    loop {
        match r.read_event().map_err(|e| bad(&e))? {
            Event::Start(e) => {
                tag = e.local_name().as_ref().to_string();
                (kind, prio) = (String::new(), u32::MAX);
                text.clear();
                let mut name = String::new();
                for a in e.attributes().flatten() {
                    let v = a.value.to_string();
                    let v = quick_xml::escape::unescape(&v).map(|c| c.into_owned()).unwrap_or(v);
                    match a.key.local_name().as_ref() {
                        "name" => name = v,
                        "type" => kind = v.to_ascii_lowercase().replace('-', ""),
                        // Version 4: lower is better. Version 3 preference: higher is better.
                        "priority" => prio = v.parse().unwrap_or(u32::MAX),
                        "preference" => prio = 1000u32.saturating_sub(v.parse().unwrap_or(0)),
                        _ => {}
                    }
                }
                if tag == "file" {
                    cur = Some(File { name: filename::sanitize(&name), ..File::default() });
                }
            }
            Event::Text(t) => text.push_str(&t),
            Event::GeneralRef(g) => {
                let e = format!("&{};", &*g);
                text.push_str(&quick_xml::escape::unescape(&e).map_err(|e| bad(&e))?);
            }
            Event::End(e) => {
                if let Some(f) = &mut cur {
                    let t = text.trim();
                    match e.local_name().as_ref() {
                        "hash" if tag == "hash" && kind == "sha256" => f.sha256 = Some(t.into()),
                        "url" if t.starts_with("http://") || t.starts_with("https://") => urls.push((prio, t.into())),
                        "file" => {
                            urls.sort_by_key(|u| u.0);
                            f.urls = urls.drain(..).map(|u| u.1).collect();
                            if !f.urls.is_empty() {
                                files.extend(cur.take());
                            }
                        }
                        _ => {}
                    }
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if files.is_empty() { Err(Error::Other("metalink lists no web download".into())) } else { Ok(files) }
}

pub async fn fetch(req: &http::Request) -> Result<Vec<File>, Error> {
    let c = http::clients(req)?.remove(0);
    let r = c.get(&req.urls[0]).timeout(std::time::Duration::from_secs(60)).send().await?;
    if !r.status().is_success() {
        return Err(Error::Status(r.status().as_u16()));
    }
    if r.content_length().is_some_and(|n| n > 16 << 20) {
        return Err(Error::Other("metalink file too large".into()));
    }
    parse(&r.text().await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_versions() {
        let v4 = r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="../a.iso"><size>5</size>
            <hash type="sha-1">x</hash><hash type="sha-256">AB</hash>
            <url priority="2">https://b/a.iso</url><url priority="1">https://a/a.iso?x=1&amp;y=2</url><url>ftp://c/a</url></file></metalink>"#;
        let f = parse(v4).unwrap();
        assert_eq!(f[0].urls, ["https://a/a.iso?x=1&y=2", "https://b/a.iso"]);
        assert_eq!((f[0].name.as_str(), f[0].sha256.as_deref()), (".._a.iso", Some("AB")));
        let v3 = r#"<metalink version="3.0"><files><file name="b.zip"><verification><hash type="sha256">CD</hash></verification>
            <resources><url type="http" preference="10">http://low/b</url><url type="http" preference="90">http://high/b</url></resources></file></files></metalink>"#;
        let f = parse(v3).unwrap();
        assert_eq!(f[0].urls, ["http://high/b", "http://low/b"]);
        assert_eq!(f[0].sha256.as_deref(), Some("CD"));
        assert!(parse("<metalink></metalink>").is_err());
    }
}
