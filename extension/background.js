importScripts('i18n.js', 'media.js');

const HOST = 'app.capyload.host';
const DEFAULTS = { on: true, tag: true, minKB: 512, skipExt: 'crx torrent', skipHosts: [] };
const KEEP = new Set(['cookie', 'referer', 'user-agent', 'authorization', 'origin', 'accept-language']);

const options = async () => ({ ...DEFAULTS, ...(await chrome.storage.local.get(Object.keys(DEFAULTS))) });
let newer = null; // a newer version the app has found
const send = async (msg) => {
  const r = await chrome.runtime.sendNativeMessage(HOST, msg);
  // The app and this extension are updated together: another version there means newer files here.
  if (r?.version && r.version !== chrome.runtime.getManifest().version) renew();
  if (r?.ok && (r.update ?? null) !== newer) {
    newer = r.update ?? null;
    const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true }).catch(() => []);
    if (tab) count(tab.id);
  }
  return r;
};

/** Loaded from a folder, the browser keeps the old files until told otherwise. */
let renewing = false;
async function renew() {
  if (renewing) return;
  renewing = true;
  const disk = await fetch(chrome.runtime.getURL('manifest.json'), { cache: 'no-store' }).then((r) => r.json(), () => null);
  // Only for files that really changed, or this would go round in circles.
  if (disk?.version && disk.version !== chrome.runtime.getManifest().version) setTimeout(() => chrome.runtime.reload(), 1500);
  else renewing = false;
}
chrome.runtime.onStartup.addListener(renew);
// Pages opened earlier get the new bar without being reloaded.
chrome.runtime.onInstalled.addListener(async () => {
  for (const t of await chrome.tabs.query({ url: ['http://*/*', 'https://*/*'] })) {
    if (t.discarded || t.incognito) continue;
    chrome.scripting.executeScript({ target: { tabId: t.id, allFrames: true }, files: ['facebook.js', 'tag.js'] }).catch(() => {});
  }
});
const isHttp = (u) => /^https?:/i.test(u ?? '');
const hostOf = (u) => {
  try { return new URL(u).hostname; } catch { return ''; }
};

// ---- Recent requests: method and headers, so the app can repeat exactly what the browser did.
const seen = new Map();
chrome.webRequest.onBeforeSendHeaders.addListener(
  (d) => {
    if (d.incognito) return;
    const headers = d.requestHeaders.filter((h) => h.value && KEEP.has(h.name.toLowerCase())).map((h) => [h.name, h.value]);
    seen.delete(d.url); // re-insert at the end: the map doubles as an age queue
    seen.set(d.url, { method: d.method, headers });
    if (seen.size > 400) seen.delete(seen.keys().next().value);
  },
  { urls: ['http://*/*', 'https://*/*'], types: ['main_frame', 'sub_frame', 'media', 'xmlhttprequest', 'other', 'object'] },
  ['requestHeaders', 'extraHeaders'],
);

// ---- Taking over downloads. Every failure path leaves the browser's own download running.
chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (item.byExtensionId || item.incognito || item.state !== 'in_progress' || !isHttp(url)) return;
  const o = await options();
  const req = seen.get(url);
  const page = hostOf(item.referrer) || hostOf(url);
  const ext = (item.filename || new URL(url).pathname).split('.').pop().toLowerCase();
  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize > 0 ? item.fileSize : null;
  if (!o.on || o.skipHosts.includes(page) || o.skipExt.toLowerCase().split(/[\s,.]+/).includes(ext)) return;
  if (size !== null && size < o.minKB * 1024) return;
  // A POST cannot be repeated safely, and without a record we do not know that it was not one.
  if (!req || req.method !== 'GET') return;

  try {
    await chrome.downloads.pause(item.id);
  } catch {
    return; // already finished
  }
  let ok = false;
  try {
    const name = item.filename ? item.filename.split(/[\\/]/).pop() : null;
    const r = await send({ cmd: 'add', url, headers: req.headers, name, size, html: /html/.test(item.mime ?? '') });
    ok = r?.ok === true;
    if (!ok) console.info('CapyLoad declined:', r?.error);
  } catch (e) {
    console.info('CapyLoad unreachable:', e.message);
  }
  if (ok) {
    await chrome.downloads.cancel(item.id).catch(() => {});
    await chrome.downloads.erase({ id: item.id }).catch(() => {});
    caught();
  } else {
    await chrome.downloads.resume(item.id).catch(() => {});
  }
});

// ---- What the toolbar button says: a tick for a moment after a catch, otherwise how many videos are here.
const ACCENT = '#b9650f';
chrome.action.setBadgeBackgroundColor({ color: ACCENT });
chrome.action.setBadgeTextColor({ color: '#ffffff' });
async function caught() {
  const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (!tab) return;
  await chrome.action.setBadgeText({ tabId: tab.id, text: '✓' }).catch(() => {});
  setTimeout(() => count(tab.id), 2500);
}
async function count(tabId) {
  const key = `tab${tabId}`;
  const n = ((await chrome.storage.session.get(key))[key] ?? []).filter(plan).length;
  chrome.action.setBadgeText({ tabId, text: newer ? '↑' : n ? String(n) : '' }).catch(() => {});
}

// ---- Media on the page.
async function remember(tabId, m) {
  const key = `tab${tabId}`;
  const next = merge((await chrome.storage.session.get(key))[key] ?? [], m);
  if (!next) return;
  await chrome.storage.session.set({ [key]: next });
  count(tabId);
}
/** What the first bytes of a file say it is, for tracks whose address does not (`probe`). Asked once per file. */
const tracks = new Map();
async function track(m) {
  if (!m.probe) return m;
  if (!tracks.has(m.url)) {
    const head = await fetch(m.url, { headers: { Range: 'bytes=0-4095' } }).then((r) => r.arrayBuffer(), () => null);
    tracks.set(m.url, head && trackInfo(new Uint8Array(head)));
    if (tracks.size > 200) tracks.delete(tracks.keys().next().value);
  }
  const t = tracks.get(m.url);
  return t && { ...m, ...t };
}
// Two quick writes must not overwrite each other.
let chain = Promise.resolve();
chrome.webRequest.onHeadersReceived.addListener(
  (d) => {
    if (d.tabId < 0 || d.incognito || d.statusCode >= 300) return;
    const h = Object.fromEntries(d.responseHeaders.map((x) => [x.name.toLowerCase(), x.value ?? '']));
    const m = identify(d.url, h['content-type'] ?? '', h['content-length'], h['content-range']);
    if (!m) return;
    chain = chain.then(() => track(m)).then((t) => t && remember(d.tabId, t)).catch(() => {});
  },
  { urls: ['http://*/*', 'https://*/*'], types: ['media', 'xmlhttprequest', 'other', 'object'] },
  ['responseHeaders'],
);
chrome.webRequest.onBeforeRequest.addListener(
  (d) => {
    if (d.tabId < 0) return;
    chain = chain.then(() => chrome.storage.session.remove(`tab${d.tabId}`)).catch(() => {});
    chrome.action.setBadgeText({ tabId: d.tabId, text: '' }).catch(() => {});
  },
  { urls: ['http://*/*', 'https://*/*'], types: ['main_frame'] },
);
chrome.tabs.onRemoved.addListener((id) => chrome.storage.session.remove(`tab${id}`));

/** An app too old to join sound must not save a silent video: it does not know `pair`, so it gets the page instead. */
async function media(m) {
  if (!m.audio) return send({ cmd: 'add', ...m });
  const r = await send({ cmd: 'pair', ...m });
  return !r.ok && r.error === 'unknown command' && m.page ? send({ cmd: 'add', url: m.page, kind: 'site', html: true }) : r;
}

/** Bilibili keeps its better sizes for accounts: there the app asks with this browser's sign-in. */
// Only the sign-in: the page rewrites its other cookies every few seconds, and the app keeps one reading per
// page and cookie, so the list offered stays the same from one look to the next.
const SIGN_IN = ['SESSDATA', 'bili_jct', 'DedeUserID', 'DedeUserID__ckMd5', 'buvid3', 'buvid4'];
async function signed(url, headers) {
  if (!/(^|\.)bilibili\.com$/.test(hostOf(url))) return headers;
  const jar = (await chrome.cookies.getAll({ url }).catch(() => [])).filter((c) => SIGN_IN.includes(c.name));
  jar.sort((a, b) => SIGN_IN.indexOf(a.name) - SIGN_IN.indexOf(b.name));
  const rest = headers.filter(([k]) => !/^cookie$/i.test(k));
  return jar.length ? [...rest, ['Cookie', jar.map((c) => `${c.name}=${c.value}`).join('; ')]] : rest;
}
const look = async (url) => send({ cmd: 'formats', url, headers: await signed(url, []) });

const origin = (sender) => [['Referer', sender.url ?? ''], ['User-Agent', navigator.userAgent]].filter(([, v]) => v);

// ---- The tag on the video.
async function tagConfig(tab) {
  const o = await options();
  await loadWords((await chrome.storage.local.get('lang')).lang);
  const keys = ['tagGet', 'tagHide', 'tagPip', 'pick', 'looking', 'sent', 'notSent', 'noVideo', 'noAppShort', 'secVideo', 'secAudio', 'secSubs', 'best', 'original', 'mobile', 'autoSub', 'back', 'oldApp', 'needLogin', 'needPremium', 'playFirst', 'playerOnly'];
  const words = Object.fromEntries(keys.map((k) => [k, tr(k)]));
  return { on: !tab.incognito && o.on && o.tag && !o.skipHosts.includes(hostOf(tab.url)), words };
}

/** YouTube's own player already knows every size: no need to wait for the app. Runs inside the page. */
function youtube(id) {
  for (const p of document.querySelectorAll('#movie_player, #shorts-player, #inline-preview-player')) {
    const r = p.getPlayerResponse?.();
    if (r?.videoDetails?.videoId !== id) continue;
    const list = (r.streamingData?.adaptiveFormats ?? []).map((f) => ({ mime: String(f.mimeType), w: f.width, h: f.height, fps: f.fps, size: Number(f.contentLength), kbps: f.averageBitrate / 1000, main: f.audioTrack?.audioIsDefault !== false }));
    const subs = (r.captions?.playerCaptionsTracklistRenderer?.captionTracks ?? []).map((c) => ({ lang: String(c.languageCode), name: String(c.name?.simpleText ?? c.name?.runs?.[0]?.text ?? c.languageCode), auto: c.kind === 'asr' }));
    return { title: String(r.videoDetails.title), list, subs };
  }
  return null;
}
async function ofPlayer(sender, page) {
  const u = new URL(page);
  if (!/(^|\.)youtube\.com$/.test(u.hostname)) return null;
  const id = u.searchParams.get('v') ?? u.pathname.match(/\/(?:shorts|embed|live)\/([\w-]+)/)?.[1];
  const run = { target: { tabId: sender.tab.id, frameIds: [sender.frameId ?? 0] }, world: 'MAIN', func: youtube, args: [id] };
  const r = id && (await chrome.scripting.executeScript(run).then((x) => x[0].result, () => null));
  const options = r ? fromYouTube(r, page) : [];
  return options.length ? { ok: true, title: r.title, options } : null;
}

/** Qualities for one video: from its page when the app can read it, otherwise from what the player fetched. */
async function offer(sender, m) {
  const tab = sender.tab;
  const key = `tab${tab.id}`;
  const x = match((await chrome.storage.session.get(key))[key] ?? [], m);
  let title = tab.title ?? '', old = false, need = null;
  // Pages that turn the app away (bilibili.tv): only what the player itself loads, and no waiting for the app.
  const shut = /(^|\.)bilibili\.tv$/.test(hostOf(m.page ?? tab.url));
  const own = (x) => choices(x, m.height, shut ? title.replace(/\s*-\s*BiliBili$/i, '') : null);
  const ofPage = async (url) => {
    const r = await look(url);
    const plain = { height: 0, send: { url, kind: 'site' } };
    old = r.error === 'unknown command';
    if (!r.ok) return old ? [plain] : [];
    title = r.title;
    need = r.need ?? need;
    const site = (format) => ({ url, kind: 'site', format });
    return [
      ...(r.formats.length ? r.formats.map((f) => ({ name: f.name, height: f.label, fps: f.fps, ext: f.ext, size: f.size, approx: f.approx, send: site(f.format) })) : [plain]),
      ...r.audio.map((a) => ({ group: 'audio', ext: a.ext, kbps: a.kbps, size: a.size, approx: a.approx, send: site(a.format) })),
      ...r.subs.map((x) => ({ group: 'subs', name: x.name, auto: x.auto, ext: 'srt', send: site(x.format) })),
    ];
  };
  const ofEntry = async () => {
    if (x?.kind !== 'hls') return x ? own(x) : [];
    const text = await fetch(x.url).then((r) => (r.ok ? r.text() : ''), () => '');
    const send = { url: x.url, kind: 'hls', name: (tab.title || '').slice(0, 120) || null };
    const list = variants(text).map((v) => ({ height: v.height, send: { ...send, format: v.format } }));
    return list.length ? list : [{ height: 0, send }];
  };
  try {
    const page = x?.page ?? m.page;
    // Pointing at the button: the app reads the page now, so the press and the download find it ready.
    if (m.warm) {
      if (isHttp(page) && !shut) look(page).catch(() => {});
      return { ok: true, page };
    }
    // First look: only what is known without waiting.
    if (m.quick) {
      const now = isHttp(page) && (await ofPlayer(sender, page));
      if (now) return { ...now, final: true };
      const seen = x?.meta ? own(x) : [];
      return { ok: seen.length > 0, title, options: seen, page, final: shut && seen.length > 0, hint: shut ? 'playerOnly' : null };
    }
    if (shut) return x ? { ok: true, title, options: await ofEntry(), hint: 'playerOnly' } : { ok: false, error: 'playFirst' };
    let options = isHttp(page) ? await ofPage(page) : [];
    const read = options.length > 0 && !old;
    if (!options.length) options = await ofEntry();
    if (!options.length && m.href !== page && isHttp(m.href)) options = await ofPage(m.href);
    return options.length ? { ok: true, title, options, old, page: read, need } : { ok: false, error: 'noVideo' };
  } catch {
    return { ok: false, error: 'noAppShort' };
  }
}

// ---- Popup and menus.
chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (sender.id !== chrome.runtime.id) return;
  const job =
    m.cmd === 'media'
      ? isHttp(m.url)
        ? signed(m.url, seen.get(m.url)?.headers ?? m.headers ?? origin(sender)).then((headers) => media({ media: true, url: m.url, audio: m.audio, page: m.page, kind: m.kind, name: m.name, format: m.format ?? '', headers, html: true }))
        : Promise.reject(new Error('not a web link'))
      : m.cmd === 'choices' && sender.tab
        ? offer(sender, m)
      : m.cmd === 'tag' && sender.tab
        ? tagConfig(sender.tab)
      : m.cmd === 'ping' || m.cmd === 'show' || (m.cmd === 'update' && !sender.tab)
        ? send({ cmd: m.cmd })
        : m.cmd === 'all'
          ? grab(m.tabId)
          : m.cmd === 'menus'
            ? menus()
            : Promise.reject(new Error('unknown'));
  job.then(reply, (e) => reply({ ok: false, error: e.message }));
  return true;
});

async function menus() {
  await loadWords((await chrome.storage.local.get('lang')).lang);
  await chrome.contextMenus.removeAll();
  chrome.contextMenus.create({ id: 'link', title: tr('menuLink'), contexts: ['link', 'video', 'audio', 'image'] });
  chrome.contextMenus.create({ id: 'all', title: tr('menuAll'), contexts: ['page'] });
  return { ok: true };
}
chrome.runtime.onInstalled.addListener(menus);

async function grab(tabId) {
  const [{ result }] = await chrome.scripting.executeScript({
    target: { tabId },
    func: () => [...new Set([...document.links].map((a) => a.href))].filter((u) => /^https?:/i.test(u) && /\.[a-z0-9]{2,5}$/i.test(new URL(u).pathname) && !/\.(html?|php|aspx?|jsp)$/i.test(new URL(u).pathname)),
  });
  return result.length ? send({ cmd: 'batch', urls: result }) : { ok: false, error: 'none' };
}
chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (tab?.incognito) return;
  try {
    if (info.menuItemId === 'link') {
      const url = info.linkUrl ?? info.srcUrl;
      if (!isHttp(url)) return;
      const r = await send({ cmd: 'add', url, html: true, headers: [['Referer', info.pageUrl], ['User-Agent', navigator.userAgent]] });
      if (!r?.ok) throw new Error(r?.error);
    } else {
      await grab(tab.id);
    }
  } catch {
    // The app could not take it, so let the browser do it.
    if (info.menuItemId === 'link') chrome.downloads.download({ url: info.linkUrl ?? info.srcUrl });
  }
});
