const $ = (id) => document.getElementById(id);
const msg = (k) => chrome.i18n.getMessage(k);
for (const el of document.querySelectorAll('[data-i18n]')) el.textContent = msg(el.dataset.i18n);

const DEFAULTS = { on: true, minKB: 512, skipExt: 'crx torrent', skipHosts: [] };
const size = (n) => (n ? `${(n / 1048576).toFixed(1)} MB` : '');

(async () => {
  const o = { ...DEFAULTS, ...(await chrome.storage.local.get(Object.keys(DEFAULTS))) };
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  let host = '';
  try { host = new URL(tab.url).hostname; } catch {}

  $('on').checked = o.on;
  $('on').onchange = () => chrome.storage.local.set({ on: $('on').checked });
  $('site').checked = !o.skipHosts.includes(host);
  $('site').disabled = !host;
  $('site').onchange = () => {
    const skipHosts = o.skipHosts.filter((h) => h !== host);
    if (!$('site').checked) skipHosts.push(host);
    o.skipHosts = skipHosts;
    chrome.storage.local.set({ skipHosts });
  };
  $('minKB').value = o.minKB;
  $('minKB').onchange = () => chrome.storage.local.set({ minKB: Math.max(0, Number($('minKB').value) || 0) });
  $('skipExt').value = o.skipExt;
  $('skipExt').onchange = () => chrome.storage.local.set({ skipExt: $('skipExt').value });
  $('open').onclick = () => chrome.runtime.sendMessage({ cmd: 'show' });

  const key = `tab${tab.id}`;
  const list = (await chrome.storage.session.get(key))[key] ?? [];
  $('none').hidden = list.length > 0;
  for (const m of list) {
    // Page-controlled text: only ever as textContent.
    const li = document.createElement('li');
    const name = document.createElement('span');
    name.textContent = m.name || m.type;
    name.title = m.url;
    const info = document.createElement('span');
    info.className = 'dim';
    info.textContent = m.stream ? 'HLS/DASH' : size(m.total);
    const b = document.createElement('button');
    b.textContent = msg('get');
    b.onclick = async () => {
      b.disabled = true;
      const headers = [['Referer', tab.url], ['User-Agent', navigator.userAgent]];
      const r = await chrome.runtime.sendMessage({ cmd: 'media', url: m.url, kind: m.kind, name: m.stream ? (tab.title || '').slice(0, 120) || null : null, headers });
      b.textContent = r?.ok ? msg('sent') : msg('get');
      b.disabled = !!r?.ok;
      if (!r?.ok) b.title = r?.error ?? '';
    };
    li.append(name, info, b);
    $('media').append(li);
  }
  const r = await chrome.runtime.sendMessage({ cmd: 'ping' });
  $('warn').hidden = r?.ok === true;
})();
