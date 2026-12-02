// Development stand-in for the Rust side.
import { mockIPC } from '@tauri-apps/api/mocks';

const GB = 1e9;
const item = (id, name, status, done, total, extra = {}) => ({
  id, name, status, done, total, url: `https://cdn.example.com/${name}`, mirrors: [], dir: 'D:\\Downloads',
  error: null, changed: false, created: 1796000000 + id, finished: status === 'done' ? 1796000900 + id : 0, ...extra,
});
let items = [
  item(0, 'Phim tài liệu', 'error', 0, 0, { kind: 'site', need: 'yt-dlp', error: 'x' }),
  item(1, 'ubuntu-26.04-desktop-amd64.iso', 'running', 2.1 * GB, 6.2 * GB),
  item(2, 'Bài giảng Giải tích 2 - buổi 14.mp4', 'running', 0.4 * GB, 0.9 * GB),
  item(3, 'blender-5.1-windows-x64.msi', 'paused', 0.12 * GB, 0.41 * GB),
  item(4, 'dataset-part-03.7z', 'error', 0.7 * GB, 1.3 * GB, { error: 'server answered HTTP 403' }),
  item(5, 'nightly-build.zip', 'error', 0.2 * GB, 0.5 * GB, { changed: true, error: 'changed' }),
  item(6, 'bao-cao-quy-3.pdf', 'done', 8e6, 8e6),
  item(7, 'lofi-mix.flac', 'done', 3.1e8, 3.1e8),
  item(8, 'photos-hoi-an.zip', 'queued', 0, 0),
];
const settings = {
  dir: 'D:\\Downloads', categorize: true, maxParallel: 4, maxConns: 128, limit: 0, proxy: '',
  seedRatio: 1, doh: false, localAddrs: '', autostart: false, clipboard: false, schedule: false, startAt: '01:00', stopAt: '06:00', whenDone: '', lang: 'vi', theme: 'system', notify: true,
};
const handlers = {
  tools_status: () => [{ name: 'yt-dlp', installed: false, source: 'github.com/yt-dlp/yt-dlp', approx_mb: 24 }, { name: 'ffmpeg', installed: true, source: 'gyan.dev/ffmpeg', approx_mb: 120 }],
  zip_list: () => [{ name: 'a/b.txt', size: 5 }],
  site_list: () => [{ url: 'https://y/1', title: 'Tập 1' }, { url: 'https://y/2', title: 'Tập 2' }],
  boot: () => ({ items, settings, version: '0.1.0' }),
  probe: ({ url }) =>
    new Promise((ok, no) =>
      setTimeout(() => (url.includes('bad') ? no('server answered HTTP 404') : ok(url.startsWith('magnet:') ? { kind: 'torrent', name: 'pack', total: 6e6, ranges: true, files: [{ index: 0, name: 'a.mkv', size: 5e6 }, { index: 1, name: 'b.srt', size: 1e6 }] } : url.includes('youtube') ? { kind: 'site', name: '', total: null } : { kind: 'http', html: url.includes('page'), name: url.split('/').pop() || 'download', total: 734003200, ranges: true })), 500),
    ),
};
const listeners = {};
mockIPC((cmd, args) => {
  if (cmd === 'plugin:event|listen') {
    (listeners[args.event] ??= []).push(args.handler);
    return args.handler;
  }
  return handlers[cmd]?.(args) ?? null;
});
const emit = (event, payload) =>
  (listeners[event] ?? []).forEach((id) => window.__TAURI_INTERNALS__.runCallback(id, { event, id, payload }));
let got = { 1: 0, 2: 0 };
setInterval(() => {
  const live = items.slice(1, 3).map((i) => {
    const d = (i.id === 1 ? 11e6 : 3e6) * (0.8 + Math.random() * 0.4);
    got[i.id] += d;
    i.done = Math.min(i.total, i.done + d);
    const n = i.id === 1 ? 32 : 16;
    const active = Array.from({ length: n }, (_, k) => {
      const s = (k / n) * i.total, w = i.total / n;
      return [s + w * Math.min(0.97, (i.done / i.total) * (0.6 + ((k * 37) % 50) / 60)), s + w];
    });
    return { id: i.id, total: i.total, done: i.done, received: got[i.id], conns: n, target: n, resumable: true, bottleneck: i.id === 1 ? 'network' : 'server', active, name: i.name };
  });
  emit('live', live);
}, 250);
