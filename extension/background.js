importScripts('i18n.js');

const HOST = 'app.capyload.host';
const DEFAULTS = { on: true, minKB: 512, skipExt: 'crx torrent', skipHosts: [] };
const KEEP = new Set(['cookie', 'referer', 'user-agent', 'authorization', 'origin', 'accept-language']);

const options = async () => ({ ...DEFAULTS, ...(await chrome.storage.local.get(Object.keys(DEFAULTS))) });
const send = (msg) => chrome.runtime.sendNativeMessage(HOST, msg);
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
  const n = ((await chrome.storage.session.get(key))[key] ?? []).length;
  chrome.action.setBadgeText({ tabId, text: n ? String(n) : '' }).catch(() => {});
}

// ---- Media on the page.
const STREAM = /mpegurl|dash\+xml/i;
async function remember(tabId, m) {
  const key = `tab${tabId}`;
  const list = (await chrome.storage.session.get(key))[key] ?? [];
  if (list.some((x) => x.url === m.url)) return;
  list.push(m);
  await chrome.storage.session.set({ [key]: list.slice(-30) });
  count(tabId);
}
// Two quick writes must not overwrite each other.
let chain = Promise.resolve();
chrome.webRequest.onHeadersReceived.addListener(
  (d) => {
    if (d.tabId < 0 || d.incognito || d.statusCode >= 300) return;
    const h = Object.fromEntries(d.responseHeaders.map((x) => [x.name.toLowerCase(), x.value ?? '']));
    const type = h['content-type'] ?? '';
    const path = new URL(d.url).pathname;
    const stream = STREAM.test(type) || /\.(m3u8|mpd)$/i.test(path);
    const total = Number(h['content-range']?.split('/')[1] || h['content-length'] || 0);
    // Segments of a stream are useless one by one.
    const file = /^(video|audio)\//i.test(type) && !/\.(ts|m4s|cmfv|cmfa|aac)$/i.test(path) && !/mp2t/i.test(type) && total > 1e6;
    if (!stream && !file) return;
    const m = { url: d.url, type: type.split(';')[0], total: stream ? 0 : total, stream, name: path.split('/').pop(), kind: stream ? (/dash/i.test(type) || /\.mpd$/i.test(path) ? 'site' : 'hls') : 'http' };
    chain = chain.then(() => remember(d.tabId, m)).catch(() => {});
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

// ---- Popup and menus.
chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (sender.id !== chrome.runtime.id) return;
  const job =
    m.cmd === 'media'
      ? send({ cmd: 'add', url: m.url, kind: m.kind, name: m.name, headers: seen.get(m.url)?.headers ?? m.headers ?? [], html: true })
      : m.cmd === 'ping' || m.cmd === 'show'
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
