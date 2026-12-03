import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { langs } from './i18n.js';

export const app = $state({
  ready: false, items: [], settings: {}, version: '', live: {}, hist: {},
  filter: 'all', area: 'all', query: '', selected: [], dialog: null, toast: '', update: null,
});

export const t = (k, ...a) => {
  const s = (langs[app.settings.lang] ?? langs.vi)[k] ?? k;
  return a.reduce((s, v, i) => s.replace(`{${i}}`, v), s);
};

export const call = async (cmd, args) => {
  try {
    return await invoke(cmd, args);
  } catch (e) {
    toast(e === 'missing' ? t('missing') : String(e));
    throw e;
  }
};
// Errors are already on screen; this keeps event handlers free of unhandled rejections.
export const run = (cmd, args) => call(cmd, args).catch(() => {});

let timer;
export function toast(m) {
  app.toast = m;
  clearTimeout(timer);
  timer = setTimeout(() => (app.toast = ''), 5000);
}

const TYPES = {
  Video: 'mp4 mkv webm avi mov flv wmv m4v ts mpg mpeg 3gp',
  Music: 'mp3 m4a flac wav ogg opus aac wma',
  Archives: 'zip rar 7z tar gz xz bz2 zst iso img',
  Programs: 'exe msi msix apk appx bat cmd ps1 jar',
  Documents: 'pdf doc docx xls xlsx ppt pptx txt epub csv odt rtf',
  Images: 'jpg jpeg png gif webp svg bmp avif heic psd',
};
const byExt = new Map(Object.entries(TYPES).flatMap(([k, v]) => v.split(' ').map((e) => [e, k])));
export const typeNames = [...Object.keys(TYPES), 'Other'];
const guess = (url) => {
  try {
    return url.startsWith('magnet:') ? (new URLSearchParams(url.slice(8)).get('dn') ?? 'magnet') : decodeURIComponent(url.split(/[?#]/)[0].split('/').filter(Boolean).pop());
  } catch {
    return url;
  }
};
export const nameOf = (i) => i.name ?? guess(i.url);
/** Engine errors are English; explain the common ones in the user's language. */
export function errorOf(i) {
  const e = i.error ?? '';
  const http = e.match(/HTTP (\d{3})/)?.[1];
  if (i.changed) return t('changedMsg');
  if (http === '401' || http === '403') return t('eDenied', http);
  if (http === '404' || http === '410') return t('eGone', http);
  if (http === '429' || http === '503') return t('eBusy', http);
  if (http) return t('eHttp', http);
  if (/^(network|connection)/.test(e)) return t('eNet');
  if (e.startsWith('not enough disk')) return t('eSpace');
  if (e.startsWith('checksum')) return t('eSum');
  if (/DRM/.test(e)) return t('eDrm');
  return e;
}
export const typeOf = (i) => (i.kind === 'site' || i.kind === 'hls') && !/\.\w{2,4}$/.test(nameOf(i)) ? (i.format === 'audio' ? 'Music' : 'Video') : byExt.get(nameOf(i).split('.').pop().toLowerCase()) ?? 'Other';

/** What people look for, wider than the types: everything that is not media is a file. */
export const AREAS = { video: 'Video', music: 'Music', image: 'Images', file: 'Archives' };
export const areaOf = (i) => ({ Video: 'video', Music: 'music', Images: 'image' })[typeOf(i)] ?? 'file';

/** Follows the setting, and Windows when the setting says so. */
export function theme() {
  const dark = matchMedia('(prefers-color-scheme: dark)');
  const apply = () => {
    const th = app.settings.theme;
    document.documentElement.dataset.theme = th === 'light' || th === 'dark' ? th : dark.matches ? 'dark' : 'light';
  };
  apply();
  document.documentElement.lang = app.settings.lang ?? 'vi';
  dark.addEventListener('change', apply);
  return () => dark.removeEventListener('change', apply);
}

/** Downloads that came from the browser and that this window has not shown yet. */
let arrived = () => {};
export const onNew = (f) => (arrived = f);
async function pull() {
  const ids = await invoke('take_new');
  if (ids.length) arrived(ids);
}

export function bytes(n) {
  if (!n) return '0 B';
  const u = Math.min(4, Math.floor(Math.log(n) / Math.log(1024)));
  const v = n / 1024 ** u;
  return `${v.toFixed(u && v < 100 ? 1 : 0)} ${['B', 'KB', 'MB', 'GB', 'TB'][u]}`;
}
export function duration(s) {
  if (!isFinite(s)) return '∞';
  s = Math.ceil(s);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), p = (n) => String(n).padStart(2, '0');
  return h ? `${h}:${p(m)}:${p(s % 60)}` : `${m}:${p(s % 60)}`;
}

const last = new Map();
function onLive(list) {
  const now = performance.now();
  const next = {};
  for (const l of list) {
    const p = last.get(l.id);
    let speed = 0;
    if (p) {
      const inst = Math.max(0, (l.received - p.received) / ((now - p.at) / 1000));
      speed = p.speed * 0.75 + inst * 0.25;
    }
    last.set(l.id, { received: l.received, at: now, speed });
    next[l.id] = { ...l, speed };
    const h = (app.hist[l.id] ??= []);
    h.push(speed);
    if (h.length > 240) h.shift();
  }
  for (const id of last.keys()) {
    if (!next[id]) {
      last.delete(id);
      delete app.hist[id];
    }
  }
  app.live = next;
}

export async function boot() {
  // Listen first: nothing that changes while the list loads may get lost.
  await listen('live', (e) => onLive(e.payload));
  await listen('item', ({ payload: e }) => {
    if (e.type === 'idle') return void (app.settings.whenDone = '');
    if (e.type === 'removed') {
      app.items = app.items.filter((i) => i.id !== e.id);
      app.selected = app.selected.filter((id) => id !== e.id);
      return;
    }
    const k = app.items.findIndex((i) => i.id === e.item.id);
    if (k < 0) app.items.push(e.item);
    else app.items[k] = e.item;
  });
  await listen('clip', (e) => !app.dialog && (app.dialog = { kind: 'add', text: e.payload }));
  // The event only says that there is something to fetch, so none is lost while a window is still opening.
  await listen('new', () => app.ready && pull());
  const b = await invoke('boot');
  Object.assign(app, { items: b.items, settings: b.settings, version: b.version, ready: true });
  await pull();
}

export async function saveSettings(s) {
  await call('set_settings', { settings: s });
  app.settings = s;
}

/** `file[01-20].zip` -> 20 links. */
export function expand(text) {
  return text.split(/\s*\n\s*/).filter(Boolean).flatMap((line) => {
    const m = line.match(/\[(\d+)-(\d+)\]/);
    if (!m) return [line];
    const [a, b] = [Number(m[1]), Number(m[2])];
    if (b < a || b - a >= 10000) return [line];
    return Array.from({ length: b - a + 1 }, (_, i) => line.replace(m[0], String(a + i).padStart(m[1].length, '0')));
  });
}
export const isLink = (s) => /^((https?|ftps?|sftp|webdavs?|davs?|ipfs):\/\/[^\s/]+|magnet:\?\S+)/i.test(s);
