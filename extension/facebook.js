// A Facebook post read the way the user sees it: private and group posts too, because the browser is signed in.
// Everything stays in this browser; only the addresses of the chosen files go to the app, never a cookie.

/** The video's own entry in a page's embedded data. */
function facebookFind(html, id) {
  const walk = (o) => {
    if (!o || typeof o !== 'object') return null;
    if (!Array.isArray(o) && o.videoDeliveryLegacyFields && String(o.id) === id) return o;
    for (const v of Object.values(o)) {
      const hit = walk(v);
      if (hit) return hit;
    }
    return null;
  };
  for (const part of html.split('<script type="application/json"').slice(1)) {
    const body = part.slice(part.indexOf('>') + 1, part.indexOf('</script>'));
    if (!body.includes('videoDeliveryLegacyFields') || !body.includes(id)) continue;
    try {
      const hit = walk(JSON.parse(body));
      if (hit) return hit;
    } catch {}
  }
  return null;
}

/** Rows for the panel: one per size, largest first, then the sound. `tracks` come from the DASH manifest. */
function facebookRows(video, tracks, name) {
  const d = video.videoDeliveryLegacyFields, seconds = (video.playable_duration_in_ms ?? 0) / 1000;
  const https = (u) => typeof u === 'string' && u.startsWith('https://');
  const size = (t) => Math.round((t.bandwidth / 8) * seconds) || 0;
  const good = tracks.filter((t) => https(t.url));
  const sound = good.filter((t) => t.audio).sort((a, b) => b.bandwidth - a.bandwidth)[0];
  const by = new Map();
  for (const t of good) {
    const label = Math.min(t.width, t.height);
    if (t.audio || !label) continue;
    // What every player understands first, then the better picture.
    const better = (a, b) => (/^avc1/.test(a.codecs) - /^avc1/.test(b.codecs) || a.bandwidth - b.bandwidth) > 0;
    if (!by.has(label) || better(t, by.get(label))) by.set(label, t);
  }
  const rows = [...by].sort((a, b) => b[0] - a[0]).map(([height, t]) => ({
    height, ext: 'mp4', size: size(t) + (sound ? size(sound) : 0), send: { url: t.url, audio: sound?.url, kind: 'http', name: `${name}.mp4` },
  }));
  if (!rows.length) {
    for (const q of ['hd', 'sd']) if (https(d[`browser_native_${q}_url`])) rows.push({ name: q.toUpperCase(), height: 0, ext: 'mp4', send: { url: d[`browser_native_${q}_url`], kind: 'http', name: `${name}.mp4` } });
  }
  if (rows.length && sound) rows.push({ group: 'audio', ext: 'm4a', kbps: Math.round(sound.bandwidth / 1000), size: size(sound), send: { url: sound.url, kind: 'http', name: `${name}.m4a` } });
  return rows;
}

const facebookSeen = new Map(); // post -> the reading, so pointing and pressing share one
function facebookVideo(page) {
  let u;
  try {
    u = new URL(page, location.href);
  } catch {
    return null;
  }
  const id = u.searchParams.get('v') ?? u.pathname.match(/\/(?:reel|reels|videos)\/(?:[^/]+\/)?(\d{6,})/)?.[1];
  // Same site only: the request carries the user's own session and must not go anywhere else.
  if (!/(^|\.)facebook\.com$/.test(location.hostname) || !/^\d{6,}$/.test(id ?? '')) return null;
  const old = facebookSeen.get(id);
  if (old && Date.now() - old.at < 300e3) return old.job;
  const job = (async () => {
    const r = await fetch(`${location.origin}/watch/?v=${id}`, { credentials: 'same-origin', headers: { accept: 'text/html' } });
    if (!r.ok) return null;
    const html = await r.text(), video = facebookFind(html, id);
    if (!video) return null;
    const xml = new DOMParser().parseFromString(video.videoDeliveryLegacyFields.dash_manifest_xml_string ?? '<x/>', 'text/xml');
    const tracks = [...xml.getElementsByTagName('Representation')].map((e) => ({
      url: e.getElementsByTagName('BaseURL')[0]?.textContent.trim(), audio: /^audio/.test(e.getAttribute('mimeType') ?? ''), codecs: e.getAttribute('codecs') ?? '',
      width: +e.getAttribute('width') || 0, height: +e.getAttribute('height') || 0, bandwidth: +e.getAttribute('bandwidth') || 0,
    }));
    const options = facebookRows(video, tracks, `Facebook ${id.slice(-6)}`);
    return options.length ? { ok: true, title: document.title.replace(/^\(\d+\+?\)\s*/, ''), options } : null;
  })().catch(() => null);
  facebookSeen.set(id, { at: Date.now(), job });
  job.then((r) => r ?? facebookSeen.delete(id));
  return job;
}
