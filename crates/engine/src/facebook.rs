//! Public Facebook videos, read from the page itself: one request instead of starting yt-dlp.
//! Answers in yt-dlp's own shape. Anything unexpected is an error, and yt-dlp takes over.
use crate::http::{self, Request};
use crate::{Error, filename};
use quick_xml::events::Event;
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

pub fn is_ours(url: &str) -> bool {
    let host = |u: Url| u.host_str().map(str::to_string);
    Url::parse(url).ok().and_then(host).is_some_and(|h| {
        ["facebook.com", "fb.watch"].iter().any(|s| h == *s || h.ends_with(&format!(".{s}")))
    })
}

fn id_in(url: &Url) -> Option<String> {
    let digits = |s: &str| s.len() >= 6 && s.bytes().all(|b| b.is_ascii_digit());
    if let Some((_, v)) = url.query_pairs().find(|(k, v)| k == "v" && digits(v)) {
        return Some(v.into_owned());
    }
    let seg: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let at = seg.iter().position(|s| matches!(*s, "reel" | "reels" | "videos"))?;
    // /page/videos/123 and /page/videos/some-title/123
    seg[at + 1..].iter().rev().find(|s| digits(s)).map(|s| s.to_string())
}

pub async fn read(req: &Request) -> Result<Value, Error> {
    let mut r = Request::new(&req.urls[0], "");
    r.proxy = req.proxy.clone();
    r.headers = [
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36"),
        ("Accept", "text/html,application/xhtml+xml"),
        ("Accept-Language", "en-US,en;q=0.9"),
        ("Sec-Fetch-Mode", "navigate"),
        ("Sec-Fetch-Dest", "document"),
        ("Sec-Fetch-Site", "none"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into();
    let c = http::clients(&r)?.remove(0);
    let get = async {
        let resp = c.get(&r.urls[0]).send().await?;
        let end = resp.url().clone();
        if !is_ours(end.as_str()) {
            return Err(Error::Other("not a Facebook page".into()));
        }
        Ok::<_, Error>((end, resp.text().await?))
    };
    let (end, html) = tokio::time::timeout(Duration::from_secs(10), get).await.map_err(|_| Error::Stalled)??;
    let id = id_in(&end).or_else(|| Url::parse(&r.urls[0]).ok().and_then(|u| id_in(&u)));
    parse(&html, id.as_deref()).ok_or_else(|| Error::Other("no public video on this page".into()))
}

fn parse(html: &str, id: Option<&str>) -> Option<Value> {
    let mut found = Vec::new();
    for block in html.split("<script type=\"application/json\"").skip(1) {
        let Some((body, _)) = block.split_once('>').and_then(|(_, b)| b.split_once("</script>")) else { continue };
        if body.contains("videoDeliveryLegacyFields")
            && let Ok(v) = serde_json::from_str::<Value>(body)
        {
            collect(&v, &mut found);
        }
    }
    // The page suggests other videos too: never guess between them.
    let video = match id {
        Some(id) => found.iter().find(|v| v["id"] == id)?,
        None => {
            found.dedup_by(|a, b| a["id"] == b["id"]);
            found.first().filter(|_| found.len() == 1)?
        }
    };
    let d = &video["videoDeliveryLegacyFields"];
    let seconds = video["playable_duration_in_ms"].as_f64().unwrap_or(0.0) / 1000.0;
    let mut formats = Vec::new();
    for q in ["sd", "hd"] {
        if let Some(url) = d[format!("browser_native_{q}_url")].as_str().filter(|u| u.starts_with("https://")) {
            formats.push(json!({"format_id": q, "url": url, "protocol": "https", "ext": "mp4"}));
        }
    }
    if let Some(xml) = d["dash_manifest_xml_string"].as_str() {
        let mut tracks = tracks(xml);
        // As yt-dlp sorts them: size, then what every Windows player understands, then bitrate.
        tracks.sort_by_key(|t| {
            let n = |k: &str| t[k].as_u64().unwrap_or(0);
            let h264 = t["vcodec"].as_str().is_some_and(|c| c.starts_with("avc1"));
            (n("width").min(n("height")), h264, t["tbr"].as_f64().unwrap_or(0.0) as u64)
        });
        // Tracks without sound: the whole files have none either.
        if !tracks.is_empty() && tracks.iter().all(|t| t["acodec"] == "none") {
            formats.iter_mut().for_each(|f| f["acodec"] = "none".into());
        }
        formats.extend(tracks);
    }
    if formats.is_empty() {
        return None;
    }
    let between = |a: &str, b: &str| html.split_once(a).and_then(|(_, t)| t.split_once(b)).map_or("", |(t, _)| t);
    let title = match name(between("<title>", "</title>")) {
        Some(t) => Some(t),
        None => name(between("og:title\" content=\"", "\"")),
    };
    Some(json!({"title": title.unwrap_or_else(|| "Facebook".into()), "ext": "mp4", "duration": seconds, "formats": formats}))
}

fn collect(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(o) => {
            if o.get("videoDeliveryLegacyFields").is_some_and(Value::is_object) && v["id"].is_string() {
                out.push(v.clone());
            }
            o.values().for_each(|x| collect(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| collect(x, out)),
        _ => {}
    }
}

/// The tracks of a DASH manifest that are one file each.
fn tracks(xml: &str) -> Vec<Value> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let (mut out, mut now, mut in_url) = (Vec::new(), Value::Null, false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "Representation" => {
                now = json!({"protocol": "https", "url": ""});
                let mut audio = false;
                let mut codecs = String::new();
                for a in e.attributes().flatten() {
                    let v = a.value.to_string();
                    match a.key.as_ref() {
                        "id" => now["format_id"] = v.into(),
                        "width" => now["width"] = v.parse::<u64>().ok().into(),
                        "height" => now["height"] = v.parse::<u64>().ok().into(),
                        "bandwidth" => now["tbr"] = v.parse::<f64>().ok().map(|b| b / 1000.0).into(),
                        "codecs" => codecs = v,
                        "mimeType" => audio = v.starts_with("audio/"),
                        _ => {}
                    }
                }
                let (v, a) = if audio { ("none".into(), codecs) } else { (codecs, "none".to_string()) };
                now["vcodec"] = v.into();
                now["acodec"] = a.into();
                now["ext"] = if audio { "m4a" } else { "mp4" }.into();
            }
            Ok(Event::Start(e)) if e.local_name().as_ref() == "BaseURL" => in_url = true,
            Ok(Event::End(e)) if e.local_name().as_ref() == "BaseURL" => in_url = false,
            Ok(Event::Text(x)) if in_url && now.is_object() => {
                now["url"] = format!("{}{}", now["url"].as_str().unwrap_or(""), x.as_ref()).into();
            }
            // `&amp;` may arrive on its own.
            Ok(Event::GeneralRef(r)) if in_url && now.is_object() && r.as_ref() == "amp" => {
                now["url"] = format!("{}&", now["url"].as_str().unwrap_or("")).into();
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "Representation" => {
                let t = now.take();
                if t["url"].as_str().is_some_and(|u| u.starts_with("https://")) {
                    out.push(t);
                }
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// The page's title as a file name: one line, without the site's own words.
fn name(title: &str) -> Option<String> {
    let mut parts = title.split('&');
    let mut s = parts.next().unwrap_or("").to_string();
    for p in parts {
        let decoded = p.split_once(';').and_then(|(e, tail)| {
            let c = match e {
                "quot" => '"',
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                _ => {
                    let n = e.strip_prefix('#')?;
                    let n = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
                    char::from_u32(n?)?
                }
            };
            Some(format!("{c}{tail}"))
        });
        s += &decoded.unwrap_or_else(|| format!("&{p}"));
    }
    let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let counted = |p: &&str| p.starts_with(|c: char| c.is_ascii_digit()) && (p.contains(" views") || p.contains(" reactions"));
    let line = line.split(" | ").filter(|p| !counted(p) && *p != "Facebook").collect::<Vec<_>>().join(" | ");
    let line = line.trim_end_matches([' ', '|']);
    (!line.is_empty() && line != "Facebook").then(|| filename::sanitize(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_right_video() {
        let mpd = r#"<MPD><Period><AdaptationSet><Representation id="1v" bandwidth="658548" codecs="avc1.4d001e" mimeType="video/mp4" width="360" height="640"><BaseURL>https://v/s.mp4?a=1&amp;b=2</BaseURL><SegmentBase/></Representation><Representation id="2v" bandwidth="4003303" codecs="avc1.64001f" mimeType="video/mp4" width="720" height="1280"><BaseURL>https://v/b.mp4</BaseURL></Representation></AdaptationSet><AdaptationSet><Representation id="3a" bandwidth="64000" codecs="mp4a.40.5" mimeType="audio/mp4"><BaseURL>https://v/a.mp4</BaseURL></Representation><Representation id="x" mimeType="video/mp4"><BaseURL>http://plain/</BaseURL></Representation></AdaptationSet></Period></MPD>"#;
        let media = |id: &str, xml: Value| {
            let d = json!({"dash_manifest_xml_string": xml, "browser_native_hd_url": "https://v/hd", "browser_native_sd_url": null});
            json!({"id": id, "playable_duration_in_ms": 17100, "videoDeliveryLegacyFields": d})
        };
        let page = |v: Value| {
            let j = json!({"a": [{"media": v}]});
            format!("<title>One &amp; two\nmore | Page</title><script type=\"application/json\" data-sjs>{j}</script>")
        };
        let html = page(media("1501763377546051", mpd.into())) + &page(media("777777", Value::Null));
        let v = parse(&html, Some("1501763377546051")).unwrap();
        let f = v["formats"].as_array().unwrap();
        assert_eq!(f.iter().map(|f| f["format_id"].as_str().unwrap()).collect::<Vec<_>>(), ["hd", "3a", "1v", "2v"]);
        assert_eq!((v["title"].as_str(), v["duration"].as_f64()), (Some("One & two"), Some(17.1)));
        assert_eq!(f[2]["url"], "https://v/s.mp4?a=1&b=2");
        assert_eq!((&f[1]["vcodec"], &f[3]["acodec"], &f[3]["height"]), (&json!("none"), &json!("none"), &json!(1280)));
        assert_eq!(parse(&html, Some("777777")).unwrap()["formats"].as_array().unwrap().len(), 1);
        let quiet = mpd.replace("audio/mp4", "video/mp4");
        let v = parse(&page(media("777777", quiet.into())), Some("777777")).unwrap();
        assert!(v["formats"].as_array().unwrap().iter().all(|f| f["acodec"] == "none"));
        assert_eq!(name("9.9K views &#xb7; 339 reactions | Hello there | Page | Facebook").as_deref(), Some("Hello there _ Page"));
        assert_eq!((name("Facebook"), name("")), (None, None));
        assert_eq!(name("&#x201c;b&#233;&#039; R&B &#x110000; & c").as_deref(), Some("“bé' R&B &#x110000; & c"));
        // Two videos and no id, another id, or no video at all: no guessing.
        assert!(parse(&html, None).is_none() && parse(&html, Some("5")).is_none());
        assert!(parse("<title>Log in</title>", None).is_none());
    }

    #[test]
    fn ids() {
        let id = |s: &str| id_in(&Url::parse(s).unwrap());
        assert_eq!(id("https://www.facebook.com/watch/?v=1501763377546051").as_deref(), Some("1501763377546051"));
        assert_eq!(id("https://www.facebook.com/reel/1195289147628387?s=x").as_deref(), Some("1195289147628387"));
        assert_eq!(id("https://www.facebook.com/p/videos/a-title/10153231379946729/").as_deref(), Some("10153231379946729"));
        assert_eq!(id("https://www.facebook.com/share/v/abc/"), None);
        assert!(is_ours("https://fb.watch/x") && is_ours("https://m.facebook.com/x") && !is_ours("https://notfacebook.com/x"));
    }
}
