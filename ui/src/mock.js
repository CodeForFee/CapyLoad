// Stand-in for the Rust side: `pnpm dev` in a browser, and the app visitors can try on the website.
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';

const GB = 1e9, MB = 1e6;
const query = new URLSearchParams(location.search);
const demo = import.meta.env.MODE === 'demo';
const start = ['vi', 'en'].includes(query.get('lang')) ? query.get('lang') : 'vi';
const NAMES = {
  vi: { 2: 'Bài giảng Giải tích 2.mp4', 6: 'bao-cao-quy-3.pdf', 7: 'Bản nhạc mưa.flac', 8: 'Ảnh cưới Hội An.zip' },
  en: { 2: 'Calculus II, lecture 14.mp4', 6: 'report-q3.pdf', 7: 'Rainy afternoon.flac', 8: 'Wedding photos Hoi An.zip' },
};
const SAY = {
  vi: { none: 'Bản thử trên web: ở đây không có tệp thật.', pick: 'Bản thử trên web: không mở được thư mục máy bạn.' },
  en: { none: 'Web demo: there is no real file here.', pick: 'Web demo: your folders cannot be opened.' },
};
const now = () => Math.floor(Date.now() / 1000);
const make = (id, name, status, done, total, extra = {}) => ({
  id, name, status, done, total, kind: 'http', format: '', url: `https://cdn.example.com/${encodeURIComponent(name)}`, mirrors: [], dir: 'D:\\Downloads',
  error: null, changed: false, created: now() - 900 + id, finished: status === 'done' ? now() - 4000 + id * 60 : 0, rate: 14 * MB, ...extra,
});
let items = [
  make(1, 'ubuntu-26.04-desktop-amd64.iso', 'running', 2.1 * GB, 6.2 * GB, { rate: 46 * MB }),
  make(2, NAMES[start][2], 'running', 0.24 * GB, 0.9 * GB, { rate: 12 * MB }),
  make(3, 'blender-5.1-windows-x64.msi', 'paused', 0.12 * GB, 0.41 * GB, { rate: 24 * MB }),
  make(4, 'dataset-part-03.7z', 'error', 0.7 * GB, 1.3 * GB, { error: 'server answered HTTP 403' }),
  make(5, 'nightly-build.zip', 'error', 0.2 * GB, 0.5 * GB, { changed: true, error: 'changed' }),
  make(6, NAMES[start][6], 'done', 8 * MB, 8 * MB),
  make(7, NAMES[start][7], 'done', 310 * MB, 310 * MB),
  make(8, NAMES[start][8], 'queued', 0, 1.4 * GB, { rate: 30 * MB }),
  // One of each other kind of source, so the demo shows them.
  make(9, 'debian-13.2.0-amd64-DVD-1.iso', 'done', 3.9 * GB, 3.9 * GB, { kind: 'torrent', url: 'magnet:?xt=urn:btih:capy&dn=debian-13.2.0-amd64-DVD-1.iso' }),
  make(10, 'firmware-2026-11.bin', 'done', 64 * MB, 64 * MB, { kind: 'ftp', url: 'ftp://ftp.example.com/pub/firmware-2026-11.bin' }),
  make(11, 'Big Buck Bunny.mp4', 'done', 276 * MB, 276 * MB, { kind: 'hls', url: 'https://stream.example.com/bunny/master.m3u8' }),
];
if (query.has('empty')) items = [];
const settings = {
  dir: 'D:\\Downloads', categorize: true, maxParallel: query.has('own') ? 2 : 0, maxConns: 128, limit: 0, proxy: '',
  seedRatio: 1, doh: query.has('own'), onNew: 'both', localAddrs: '', autostart: false, clipboard: false, schedule: false, startAt: '01:00', stopAt: '06:00', whenDone: '', lang: start, theme: 'system', notify: true,
};
let lang = start, next = 100;

const listeners = {};
const emit = (event, payload) => (listeners[event] ?? []).forEach((id) => window.__TAURI_INTERNALS__.runCallback(id, { event, id, payload }));
const changed = (i) => emit('item', { type: 'changed', item: { ...i } });
const each = (ids, f) => items.filter((i) => ids.includes(i.id)).forEach((i) => (f(i), changed(i)));
const last = (url) => {
  try {
    return decodeURIComponent(new URL(url).pathname.split('/').filter(Boolean).pop() ?? '');
  } catch {
    return '';
  }
};
const isPage = (url) => /youtu|facebook|tiktok|instagram|vimeo/.test(url);
const none = () => {
  throw SAY[lang].none;
};

function add({ url, name, format = '', dir, size }) {
  const page = isPage(url), torrent = url.startsWith('magnet:');
  const i = make(next++, name || (page ? 'Big Buck Bunny.mp4' : torrent ? new URLSearchParams(url.slice(8)).get('dn') || 'torrent' : last(url) || 'download.bin'), 'queued', 0, size || 420 * MB, {
    url, format, dir: dir || settings.dir, kind: page ? 'site' : torrent ? 'torrent' : 'http', rate: (22 + Math.random() * 26) * MB,
  });
  items.push(i);
  changed(i);
  return i.id;
}

const handlers = {
  boot: () => ({ items: items.map((i) => ({ ...i })), settings: { ...settings }, version: __VERSION__ }),
  // `?pop`: the small window; `?new`: the app; both with one download that just arrived.
  take_new: () => (query.has('pop') || query.has('new') ? [2] : []),
  net_check: () => (query.has('slow') ? 'Disabled' : null),
  update_check: () => (query.has('update') ? { version: '0.3.0', notes: '' } : null),
  update_download: async () => {
    for (let k = 0; k <= 20; k++) {
      emit('update', [k, 20]);
      await new Promise((r) => setTimeout(r, 70));
    }
  },
  update_install: none,
  zip_list: () => [{ name: 'photos/01.jpg', size: 4 * MB }, { name: 'photos/02.jpg', size: 5 * MB }, { name: 'readme.txt', size: 1200 }],
  site_list: () => [{ url: 'https://www.youtube.com/watch?v=1', title: 'Big Buck Bunny 1' }, { url: 'https://www.youtube.com/watch?v=2', title: 'Big Buck Bunny 2' }],
  scan_page: () => ['https://cdn.example.com/a.zip', 'https://cdn.example.com/b.zip'],
  probe: ({ url }) =>
    new Promise((ok, no) =>
      setTimeout(() => {
        if (url.includes('bad')) no('server answered HTTP 404');
        else if (url.startsWith('magnet:')) ok({ kind: 'torrent', name: 'pack', total: 6 * MB, ranges: true, files: [{ index: 0, name: 'a.mkv', size: 5 * MB }, { index: 1, name: 'b.srt', size: MB }] });
        else if (isPage(url)) ok({ kind: 'site', name: '', total: null });
        else ok({ kind: 'http', html: url.includes('page'), name: last(url) || 'download.bin', total: 734003200, ranges: true });
      }, 450),
    ),
  add: ({ req }) => add(req),
  pause: ({ ids }) => each(ids, (i) => /running|queued/.test(i.status) && (i.status = 'paused')),
  resume: ({ ids, restart }) => each(ids, (i) => {
    if (i.status === 'done') return;
    if (restart) i.done = 0;
    Object.assign(i, { status: 'queued', error: null, changed: false });
  }),
  remove: ({ ids }) => {
    items = items.filter((i) => !ids.includes(i.id));
    ids.forEach((id) => emit('item', { type: 'removed', id }));
  },
  set_url: ({ id, url }) => each([id], (i) => Object.assign(i, { url, status: 'queued', error: null, changed: false })),
  set_settings: ({ settings: s }) => {
    Object.assign(settings, s);
    speak(s.lang);
    window.parent !== window && window.parent.postMessage({ capy: 'lang', lang: s.lang }, location.origin);
  },
  open_item: none,
  open_extension: none,
  'plugin:dialog|open': () => {
    throw SAY[lang].pick;
  },
};
mockWindows(query.has('pop') ? 'pop' : 'main');
mockIPC((cmd, args) => {
  if (cmd === 'plugin:event|listen') {
    (listeners[args.event] ??= []).push(args.handler);
    return args.handler;
  }
  return handlers[cmd]?.(args) ?? null;
});

/** The engine's own rule: a lane that is done takes half of the longest one left. `done` is exactly what the lanes have. */
function swim(i, n, bytes) {
  const left = i.total - i.done;
  if (!i.lanes || Math.abs(i.lanes.reduce((s, l) => s + l.end - l.pos, 0) - left) > 1) {
    const w = i.total / n, part = left / i.total;
    // Uneven, yet together exactly what is left.
    i.lanes = Array.from({ length: n }, (_, k) => {
      const d = (k % 2 ? 1 : -1) * Math.min(part, 1 - part) * (0.2 + ((Math.floor(k / 2) * 37) % 50) / 80);
      return { pos: (k + 1) * w - w * (part + d), end: (k + 1) * w, v: 0.6 + ((k * 29) % 40) / 50 };
    });
  }
  const sum = i.lanes.reduce((s, l) => s + l.v, 0);
  for (const l of i.lanes) l.pos = Math.min(l.end, l.pos + (bytes * l.v) / sum);
  i.lanes = i.lanes.filter((l) => l.end - l.pos > 1);
  while (i.lanes.length && i.lanes.length < n) {
    const big = i.lanes.reduce((a, l) => (l.end - l.pos > a.end - a.pos ? l : a));
    if (big.end - big.pos < MB / 2) break;
    const mid = (big.pos + big.end) / 2;
    i.lanes.push({ pos: mid, end: big.end, v: 0.6 + Math.random() * 0.8 });
    big.end = mid;
  }
  const now = i.total - i.lanes.reduce((s, l) => s + l.end - l.pos, 0);
  i.got = (i.got ?? 0) + now - i.done;
  i.done = now;
}

setInterval(() => {
  const busy = items.filter((i) => i.status === 'running');
  for (const i of items.filter((i) => i.status === 'queued').slice(0, Math.max(0, (settings.maxParallel || 3) - busy.length))) {
    i.status = 'running';
    changed(i);
  }
  const live = [];
  for (const i of items.filter((i) => i.status === 'running')) {
    const n = i.rate > 30 * MB ? 32 : 16;
    swim(i, n, (i.rate / 4) * (0.82 + Math.random() * 0.36));
    if (i.done >= i.total) {
      Object.assign(i, { status: 'done', finished: now() });
      changed(i);
      // The shop window never runs empty.
      if (demo && i.id === 2) setTimeout(() => items.includes(i) && (Object.assign(i, { status: 'queued', done: 0 }), changed(i)), 9000);
      continue;
    }
    live.push({ id: i.id, total: i.total, done: i.done, received: i.got, conns: n, target: n, resumable: true, bottleneck: i.rate > 30 * MB ? 'network' : 'server', active: i.lanes.map((l) => [l.pos, l.end]), heads: i.lanes.map((l) => l.pos), name: i.name });
  }
  emit('live', live);
}, 250);

function speak(l) {
  if (!NAMES[l] || l === lang) return;
  for (const i of items) {
    if (NAMES[lang][i.id] === i.name) {
      i.name = NAMES[l][i.id];
      changed(i);
    }
  }
  lang = settings.lang = l;
}

// The website around the demo: same origin only.
addEventListener('message', async (e) => {
  if (e.origin !== location.origin || !e.data?.capy) return;
  const { app } = await import('./state.svelte.js');
  const m = e.data, wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const row = (id) => document.getElementById(`row-${id}`);
  if (m.capy === 'lang') {
    speak(m.lang);
    app.settings.lang = m.lang;
  } else if (m.capy === 'add') {
    app.dialog = null;
    app.filter = 'all';
    const id = add(m);
    app.selected = [id];
    await wait(350);
    row(id)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  } else if (m.capy === 'show') {
    const busy = app.dialog;
    app.dialog = null;
    app.query = '';
    app.filter = 'all';
    await wait(busy ? 400 : 60); // a closing dialog would be reused with its old contents
    const first = items.find((i) => i.status === 'running') ?? items[0];
    if (m.what === 'add') app.dialog = { kind: 'add', text: 'https://cdn.example.com/film-2026-1080p.mkv' };
    else if (m.what === 'video') app.dialog = { kind: 'add', text: 'https://www.youtube.com/watch?v=aqz-KE-bpKQ' };
    else if (m.what === 'settings') app.dialog = { kind: 'settings' };
    else if (m.what === 'info') first && row(first.id)?.click();
    else if (m.what === 'theme') app.settings.theme = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
    else if (m.what === 'menu' && first) {
      const r = row(first.id).getBoundingClientRect();
      row(first.id).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + 130, clientY: r.top + 30 }));
    } else if (m.what === 'fix') {
      const bad = items.find((i) => i.status === 'error' && !i.changed);
      if (bad) app.dialog = { kind: 'link', item: bad };
    }
  }
});
