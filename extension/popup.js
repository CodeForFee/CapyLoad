const $ = (id) => document.getElementById(id);
const DEFAULTS = { on: true, tag: true, minKB: 512, skipExt: 'crx torrent', skipHosts: [], lang: null };
const SITE = 'https://codeforfee.github.io/CapyLoad/download.html';
const ask = (m) => chrome.runtime.sendMessage(m).catch((e) => ({ ok: false, error: e.message }));
const size = (n) => (n >= 1073741824 ? `${(n / 1073741824).toFixed(1)} GB` : `${Math.max(0.1, n / 1048576).toFixed(n < 104857600 ? 1 : 0)} MB`);
const clock = (s) => `${Math.floor(s / 60)}:${String(Math.round(s) % 60).padStart(2, '0')}`;
const save = (o) => chrome.storage.local.set(o);
const NS = 'http://www.w3.org/2000/svg';

let o, tab, host = '', connected = null, newer = null;

function icon(id, cls) {
  const s = document.createElementNS(NS, 'svg'), u = document.createElementNS(NS, 'use');
  u.setAttribute('href', `#i-${id}`);
  if (cls) s.classList.add(cls);
  s.append(u);
  return s;
}

function label(el, text) {
  el.title = text;
  el.setAttribute('aria-label', text);
}

function speak() {
  document.documentElement.lang = $('lang').value;
  for (const el of document.querySelectorAll('[data-t]')) el.textContent = tr(el.dataset.t);
  label($('gear'), tr('settings'));
  label($('back'), tr('back'));
  $('siteName').textContent = host ? tr('onSite').replace('{0}', host) : tr('noSite');
  $('title').textContent = document.body.classList.contains('set') ? tr('settings') : 'CapyLoad';
  status();
  offerUpdate();
  drawHosts();
}

function status() {
  const s = $('state');
  s.className = connected === null ? 'wait' : connected ? 'on' : '';
  s.lastElementChild.textContent = tr(connected === null ? 'connecting' : connected ? 'connected' : 'lostTitle');
  $('lost').hidden = connected !== false;
}

async function connect() {
  connected = null;
  status();
  const r = await ask({ cmd: 'ping' });
  connected = r?.ok === true;
  newer = r?.update ?? null;
  status();
  offerUpdate();
}

function offerUpdate() {
  $('up').hidden = !newer;
  if (newer) $('up').querySelector('span').textContent = tr('update').replace('{0}', newer);
}

/** Busy, then a tick or a shake; the server side decides. */
async function act(b, job) {
  if (b.disabled) return;
  b.disabled = true;
  b.classList.add('busy');
  const r = await job();
  b.classList.remove('busy');
  if (r?.ok) {
    b.classList.add('ok');
    return true;
  }
  b.classList.add('bad');
  b.title = r?.error ?? '';
  setTimeout(() => b.classList.remove('bad'), 350);
  b.disabled = false;
  return false;
}

const media = (m) => ask({ cmd: 'media', headers: [['Referer', tab.url], ['User-Agent', navigator.userAgent]], ...m });

/** The post whose video is being watched; the tag on the page knows. */
async function playing() {
  const u = await chrome.tabs.sendMessage(tab.id, { cmd: 'post' }, { frameId: 0 }).catch(() => null);
  return /^https?:/.test(u ?? '') ? u : tab.url;
}

function row(m, n) {
  // Everything here comes from web pages: textContent only.
  const audio = /^audio/i.test(m.type ?? '');
  const el = document.createElement('div');
  el.className = 'item';
  el.style.setProperty('--n', Math.min(n, 8));
  const ic = document.createElement('span');
  ic.className = 'ic';
  ic.append(icon(audio ? 'Music' : 'Video'));
  const mid = document.createElement('div'), name = document.createElement('b'), info = document.createElement('small');
  const todo = plan(m);
  const title = m.meta ? `${m.site} ${m.id.slice(-6)}` : m.stream ? tab.title || m.name : m.name || m.type;
  name.className = 'clip';
  name.textContent = m.meta ? `${tr('video')} ${m.site}${m.seconds ? ` · ${clock(m.seconds)}` : ''}` : title;
  name.title = todo.url;
  info.textContent = m.meta ? todo.page || todo.kind === 'site' ? [tr('best')] : [todo.height ? `${todo.height}p` : '', tr(todo.audio ? 'joined' : 'withSound')].filter(Boolean).join(' · ') : m.stream ? tr('stream') : size(m.total);
  mid.append(name, info);
  const b = document.createElement('button');
  b.className = 'get';
  label(b, `${tr('get')}: ${name.textContent}`);
  const tick = document.createElementNS(NS, 'svg'), p = document.createElementNS(NS, 'path');
  tick.setAttribute('viewBox', '0 0 16 16');
  tick.classList.add('tick');
  p.setAttribute('pathLength', '1');
  p.setAttribute('d', 'm4.2 8.4 2.6 2.6 5-5.6');
  tick.append(p);
  b.append(icon('down'), tick);
  // Names the app can use as they are; a plain file keeps its own.
  const file = m.meta ? `${title}.mp4` : m.stream ? (tab.title || '').slice(0, 120) || null : null;
  b.onclick = () => act(b, () => media({ url: todo.url, audio: todo.audio, page: todo.page, kind: todo.kind, name: file }));
  el.append(ic, mid, b);
  return el;
}

async function drawMedia() {
  const key = `tab${tab.id}`;
  const list = ((await chrome.storage.session.get(key))[key] ?? []).filter(plan);
  $('more').hidden = !list.length;
  $('more').textContent = tr('more').replace('{0}', list.length);
  $('media').replaceChildren(...list.map(row));
}

function drawHosts() {
  $('hosts').replaceChildren(
    ...o.skipHosts.map((h) => {
      const b = document.createElement('button');
      b.append(h, icon('x'));
      label(b, `${tr('remove')}: ${h}`);
      b.onclick = () => setHosts(o.skipHosts.filter((x) => x !== h));
      return b;
    }),
  );
  $('hostsTitle').hidden = !o.skipHosts.length;
}

function setHosts(list) {
  o.skipHosts = list;
  save({ skipHosts: list });
  $('site').checked = !list.includes(host);
  drawHosts();
}

/** Automatic unless an older popup stored something else: only then is there a row. */
function drawCustom() {
  $('minMB').value = +(o.minKB / 1024).toFixed(2);
  $('skipExt').value = o.skipExt;
  $('minRow').hidden = o.minKB === DEFAULTS.minKB;
  $('extRow').hidden = o.skipExt === DEFAULTS.skipExt;
  $('custom').hidden = $('minRow').hidden && $('extRow').hidden;
}

function custom(key, value) {
  o[key] = value;
  if (value === DEFAULTS[key]) chrome.storage.local.remove(key);
  else save({ [key]: value });
  drawCustom();
}

function pane(settings) {
  document.body.classList.toggle('set', settings);
  $('home').inert = settings;
  $('settings').inert = !settings;
  $('back').hidden = !settings;
  $('logo').hidden = $('gear').hidden = settings;
  $('title').textContent = settings ? tr('settings') : 'CapyLoad';
}

function dimSite() {
  $('siteRow').classList.toggle('off', !o.on);
  $('site').disabled = !host || !o.on;
  $('tag').disabled = !o.on;
}

(async () => {
  o = { ...DEFAULTS, ...(await chrome.storage.local.get(Object.keys(DEFAULTS))) };
  $('lang').value = await loadWords(o.lang);
  [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  try {
    const u = new URL(tab.url);
    if (/^https?:$/.test(u.protocol)) host = u.hostname;
  } catch {}

  $('on').checked = o.on;
  $('tag').checked = o.tag;
  $('site').checked = !o.skipHosts.includes(host);
  drawCustom();
  $('page').disabled = $('all').disabled = !host;
  dimSite();
  speak();

  $('on').onchange = () => {
    o.on = $('on').checked;
    save({ on: o.on });
    dimSite();
  };
  $('tag').onchange = () => save({ tag: $('tag').checked });
  $('more').onclick = () => document.body.classList.add('streams');
  $('site').onchange = () => setHosts($('site').checked ? o.skipHosts.filter((h) => h !== host) : [...o.skipHosts, host]);
  $('minMB').onchange = () => custom('minKB', Math.max(0, Math.round((Number($('minMB').value) || 0) * 1024)));
  $('skipExt').onchange = () => custom('skipExt', $('skipExt').value);
  $('minAuto').onclick = () => custom('minKB', DEFAULTS.minKB);
  $('extAuto').onclick = () => custom('skipExt', DEFAULTS.skipExt);
  $('lang').onchange = async () => {
    await save({ lang: $('lang').value });
    await loadWords($('lang').value);
    speak();
    drawMedia();
    ask({ cmd: 'menus' });
  };
  $('gear').onclick = () => pane(true);
  $('back').onclick = () => pane(false);
  $('open').onclick = async () => (await act($('open'), () => ask({ cmd: 'show' }))) && window.close();
  $('page').onclick = async () => {
    const b = $('page'), ok = await act(b, async () => media({ url: await playing(), kind: 'site', name: null }));
    b.querySelector('span').textContent = tr(ok ? 'sent' : 'getPage');
  };
  // The app downloads, checks the signature, installs and starts again; this extension follows by itself.
  $('up').onclick = async () => {
    const ok = await act($('up'), () => ask({ cmd: 'update' }));
    $('up').querySelector('span').textContent = tr(ok ? 'updating' : 'updateFailed');
  };
  $('all').onclick = async () => {
    const b = $('all');
    let r;
    const ok = await act(b, async () => (r = await ask({ cmd: 'all', tabId: tab.id })));
    b.querySelector('span').textContent = tr(ok ? 'sent' : r?.error === 'none' ? 'noLinks' : 'notSent');
  };
  $('install').onclick = () => chrome.tabs.create({ url: SITE });
  $('retry').onclick = connect;
  // Media keeps arriving while the popup is open.
  chrome.storage.session.onChanged.addListener((c) => c[`tab${tab.id}`] && drawMedia());

  await drawMedia();
  connect();
})();
