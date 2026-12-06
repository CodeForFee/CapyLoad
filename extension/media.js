// Turning what a page requests into whole videos. No browser APIs here, so it can be tested on its own.

const STREAM = /mpegurl|dash\+xml/i;
// Delivered in ways a plain request cannot repeat; the "this page" button handles these sites.
const PAGE_ONLY = /(^|\.)(googlevideo\.com|youtube\.com)$/;
const META_CDN = /(^|\.)(fbcdn\.net|cdninstagram\.com)$/;
// bilibili.tv's files: its pages turn apps away, but the picture and sound the player reads can be fetched.
const BSTAR = /^upos-[\w-]*bstar[\w-]*\.(akamaized\.net|bilivideo\.com)$/;

/** Facebook and Instagram describe every track in the `efg` parameter. */
function efg(u) {
  try {
    return JSON.parse(atob(u.searchParams.get('efg').replace(/-/g, '+').replace(/_/g, '/')));
  } catch {
    return null;
  }
}

/** One response header set -> `{ key, ... }`, or null when it is not a video or audio worth offering. */
function identify(url, type, length, range) {
  const u = new URL(url);
  const path = u.pathname;
  type = type.split(';')[0].trim();
  if (PAGE_ONLY.test(u.hostname)) return null;
  if (STREAM.test(type) || /\.(m3u8|mpd)$/i.test(path)) {
    const dash = /dash/i.test(type) || /\.mpd$/i.test(path);
    return { key: url, url, type, stream: true, dash, kind: dash ? 'site' : 'hls', name: path.split('/').pop(), total: 0 };
  }
  if (!/^(video|audio)\//i.test(type) || /mp2t/i.test(type)) return null;

  if (META_CDN.test(u.hostname)) {
    const d = efg(u);
    const tag = d?.vencode_tag;
    const id = d?.xpv_asset_id ?? d?.video_id;
    if (!tag || !id) return null;
    // The player asks for pieces; without these two the same address is the whole track.
    u.searchParams.delete('bytestart');
    u.searchParams.delete('byteend');
    const part = /progressive/.test(tag) ? 'full' : /audio/.test(tag) ? 'audio' : 'video';
    // Facebook also names the post's video: its page offers the best quality, for public posts.
    const page = /fbcdn\.net$/.test(u.hostname) && /^\d+$/.test(d.video_id ?? '') ? `https://www.facebook.com/watch/?v=${d.video_id}` : null;
    const height = Number(tag.match(/(\d{3,4})p(?:_|$)/)?.[1] ?? 0);
    return { key: `meta:${id}`, meta: true, part, page, url: u.href, height, seconds: d.duration_s ?? 0, type, kind: 'http', site: /instagram/i.test(tag + u.hostname) ? 'Instagram' : 'Facebook', id: String(id) };
  }

  // bilibili.tv reads whole picture and sound files a piece at a time. The address names the episode; which
  // track it is, and its size, the file's first bytes say (`trackInfo`), so `probe` asks for them first.
  const bstar = BSTAR.test(u.hostname) && path.match(/\/([^/]+)-\d+-\w+\.m4s$/);
  if (bstar && /^(video|audio)\//i.test(type)) {
    return { key: `bstar:${bstar[1]}`, meta: true, probe: true, part: 'video', page: null, url, height: 0, seconds: 0, type, kind: 'http', site: 'Bilibili', id: bstar[1] };
  }
  // Pieces of a stream are useless one by one.
  if (/\.(ts|m4s|cmfv|cmfa|aac)$/i.test(path)) return null;
  const total = Number(range?.split('/')[1] || length || 0);
  if (!(total > 1e6)) return null;
  return { key: u.origin + path, url, type, stream: false, kind: 'http', name: path.split('/').pop(), total };
}

/** Add to a tab's list (newest first), joining the tracks of one video. Returns the new list, or null if nothing changed. */
function merge(list, m) {
  const old = list.find((x) => x.key === m.key);
  if (!m.meta) return old ? null : [m, ...list].slice(0, 30);
  const x = old ?? { key: m.key, meta: true, kind: 'http', type: 'video/mp4', site: m.site, id: m.id, seconds: m.seconds, page: m.page };
  const have = x[m.part];
  // The player climbs to better quality while it plays; every size seen can be chosen, the largest by default.
  if (have?.all[m.height]) return null;
  const all = { ...have?.all, [m.height]: m.url }, height = Math.max(...Object.keys(all));
  const next = { ...x, page: x.page ?? m.page, [m.part]: { url: all[height], height, all } };
  return [next, ...list.filter((y) => y !== old)].slice(0, 30);
}

/**
 * What to send for one entry: its page (tried first), and a file with sound or picture and sound to be joined.
 * Null while only half is known and there is no page.
 */
function plan(x) {
  if (!x.meta) return { url: x.url, kind: x.kind };
  const { full, video, audio, page } = x;
  if (video && audio && !(full && full.height >= video.height)) return { url: video.url, audio: audio.url, page, kind: 'http', height: video.height };
  if (full) return { url: full.url, page, kind: 'http', height: full.height };
  return page ? { url: page, kind: 'site' } : null;
}

/** Which of the tab's entries is this video element playing? Null when that cannot be told. */
function match(list, { src, seconds, page }) {
  // On bilibili.tv the tracks name no page: the newest is the episode that started playing last.
  if (/^https?:\/\/([\w-]+\.)?bilibili\.tv\//.test(page ?? '')) return list.find((x) => x.key.startsWith('bstar:')) ?? null;
  const direct = list.find((x) => !x.meta && !x.stream && (x.url === src || x.key === src.split('?')[0]));
  if (direct) return direct;
  const post = page?.match(/\/(?:reel|reels|videos)\/(?:[^/?]+\/)?(\d{6,})|[?&]v=(\d{6,})/);
  const named = post && list.find((x) => x.page?.endsWith(`?v=${post[1] ?? post[2]}`));
  if (named) return named;
  // The site rounds down.
  for (const near of [(x) => x.seconds === Math.floor(seconds), (x) => Math.abs(x.seconds - seconds) <= 1]) {
    const same = list.filter((x) => x.meta && x.seconds && near(x));
    if (same.length) return same.length === 1 ? same[0] : null;
  }
  // A player fed by script (blob:) does not say which stream it plays: only when there is no other to choose.
  const streams = list.filter((x) => x.stream);
  return streams.find((x) => x.url === src) ?? (src.startsWith('blob:') && streams.length === 1 ? streams[0] : null);
}

/** Sizes in an HLS master playlist, largest first. `format` is the height limit the app understands. */
function variants(text) {
  const by = new Map();
  for (const [, w, h] of text.matchAll(/RESOLUTION=(\d+)x(\d+)/g)) by.set(Math.min(w, h), h);
  return [...by].sort((a, b) => b[0] - a[0]).map(([height, h]) => ({ height, format: h }));
}

/** What can be downloaded from a captured entry without asking its page. `playing`: the size on screen, for tracks that do not name theirs. */
function choices(x, playing = 0, title = null) {
  if (!x.meta) return [{ height: 0, size: x.total, send: { url: x.url, kind: x.kind } }];
  const name = title ? `${title.slice(0, 120)}.mp4` : `${x.site} ${x.id.slice(-6)}.mp4`;
  const out = [];
  if (x.audio) for (const [h, url] of Object.entries(x.video?.all ?? {})) out.push({ height: +h || playing, send: { url, audio: x.audio.url, kind: 'http', name } });
  if (x.full) out.push({ height: x.full.height || playing, send: { url: x.full.url, kind: 'http', name } });
  return out.sort((a, b) => b.height - a.height);
}

/** Rows from what YouTube's player reports. Everything in it comes from the page: numbers and plain text only. */
function fromYouTube({ list, subs }, url) {
  const site = (format) => ({ url, kind: 'site', format });
  const n = (x) => (x > 0 ? Math.round(x) : 0);
  const kind = (f) => (/^audio/.test(f.mime) ? 'audio' : 'video');
  const isMp4 = (f) => f.mime.startsWith(`${kind(f)}/mp4`), isH264 = (f) => /avc1/.test(f.mime);
  // The app takes AAC sound when there is any.
  const sound = list.filter((f) => kind(f) === 'audio' && f.main).sort((a, b) => isMp4(b) - isMp4(a) || n(b.kbps) - n(a.kbps))[0];
  const by = new Map();
  for (const f of list) {
    const label = Math.min(n(f.w), n(f.h));
    if (kind(f) !== 'video' || !label) continue;
    const old = by.get(label);
    // Same order as the app: frame rate, then what every player understands.
    if (!old || n(f.fps) > n(old.fps) || (n(f.fps) === n(old.fps) && isH264(f) && !isH264(old))) by.set(label, f);
  }
  const out = [...by].sort((a, b) => b[0] - a[0]).map(([height, f]) => ({
    height, fps: n(f.fps), ext: !sound ? (isMp4(f) ? 'mp4' : 'webm') : isMp4(f) && isMp4(sound) ? 'mp4' : !isMp4(f) && !isMp4(sound) ? 'webm' : 'mkv',
    size: n(f.size) && n(f.size) + n(sound?.size), send: site(String(n(f.h))),
  }));
  if (!out.length) return out;
  if (sound) {
    out.push({ group: 'audio', ext: isMp4(sound) ? 'm4a' : 'webm', kbps: n(sound.kbps), size: n(sound.size), send: site('audio') });
    out.push({ group: 'audio', ext: 'mp3', size: 0, send: site('mp3') });
  }
  for (const s of subs.filter((s) => /^[A-Za-z0-9-]{1,24}$/.test(s.lang)).slice(0, 30)) out.push({ group: 'subs', name: s.name, auto: s.auto, ext: 'srt', send: site(`sub:${s.lang}`) });
  return out;
}

/** Picture (with its short side) or sound, from the start of an MP4 file; null when its header is not there. */
function trackInfo(b) {
  const at = (tag) => {
    for (let i = 0; i + 4 <= b.length; i++) if (b[i] === tag.charCodeAt(0) && b[i + 1] === tag.charCodeAt(1) && b[i + 2] === tag.charCodeAt(2) && b[i + 3] === tag.charCodeAt(3)) return i;
    return -1;
  };
  const u32 = (i) => (i + 4 <= b.length ? ((b[i] << 24) | (b[i + 1] << 16) | (b[i + 2] << 8) | b[i + 3]) >>> 0 : 0);
  const h = at('hdlr');
  const kind = h < 0 ? '' : String.fromCharCode(...b.slice(h + 12, h + 16));
  if (kind === 'soun') return { part: 'audio', height: 0 };
  if (kind !== 'vide') return null;
  // tkhd ends with the width and height, 16.16 fixed point; version 1 has longer times before them.
  const t = at('tkhd'), w = t < 0 ? 0 : t + (b[t + 4] === 1 ? 92 : 80);
  return { part: 'video', height: t < 0 ? 0 : Math.min(u32(w) >>> 16, u32(w + 4) >>> 16) };
}
