// A small bar in the top left corner of the video being watched: press it, choose a file, done.
// Lives in a closed shadow root in the top layer, so the page's styles and scripts cannot reach it.
(() => {
  // Put in again after an update: one living copy per page.
  if (globalThis.capyAlive?.()) return;
  globalThis.capyAlive = () => !!chrome.runtime?.id;
  const MIN_W = 220, MIN_H = 130, GAP = 10;
  const POST = /\/(reel|reels|videos|video|status|shorts|p|clip|clips|embed)\/[\w.-]+|\/watch\/?\?(.*&)?v=|\/bangumi\/play\/(ep|ss)\d+/;
  const gone = new WeakMap(); // video -> the address it was hidden with
  // Bilibili's own decoder draws into <bwp-video>, run by the page's script: from here it shows no source.
  const VIDEO = 'video, bwp-video';
  const source = (v) => v.currentSrc || v.srcObject || (v.localName === 'bwp-video' ? location.href : '');
  const shown = new Map(); // post or stream -> what its panel offered, oldest first
  // These keep controls of their own in the corner; there the bar goes to the middle.
  const MID = /(^|\.)(facebook|youtube|tiktok|bilibili)\.com$/.test(location.hostname);
  let conf, stale = false, host, root, tag, menu, pip, target, warmed = null, asked = 0, open = false, queued = false, mouse = [-1, -1], moved = 0, listed = 0, closing = 0;
  const still = matchMedia('(prefers-reduced-motion: reduce)');

  /** The link of the post a video belongs to; on a feed the address bar does not say. */
  function post(v) {
    const tiktok = /(^|\.)tiktok\.com$/.test(location.hostname) && v.closest('[id^="xgwrapper-"]')?.id.match(/-(\d{10,})$/);
    if (tiktok) return `https://www.tiktok.com/@_/video/${tiktok[1]}`;
    // Here the address bar is right, and the links around the player lead to other videos.
    // bilibili.tv names the series in the address; the episode playing is the one marked in the list.
    if (/(^|\.)bilibili\.tv$/.test(location.hostname)) return document.querySelector('a.ep-item--active[href]')?.href ?? location.href;
    const main = /(^|\.)youtube\.com$/.test(location.hostname) ? !v.closest('#inline-preview-player, ytd-video-preview') : /(^|\.)bilibili\.com$/.test(location.hostname) && !!v.closest('#bilibili-player');
    if (main && POST.test(location.href)) return location.href;
    for (let el = v, n = 0; el && n < 30; el = el.parentElement, n++) {
      // Shared with other videos: a link in here may be another one's.
      if (el.querySelectorAll(VIDEO).length > 1) break;
      const a = [...el.querySelectorAll('a[href]')].find((a) => POST.test(a.href) && a.hostname === location.hostname);
      if (a) return a.href;
    }
    return POST.test(location.href) ? location.href : null;
  }

  function seenArea(v) {
    const r = v.getBoundingClientRect();
    const w = Math.min(innerWidth, r.right) - Math.max(0, r.left), h = Math.min(innerHeight, r.bottom) - Math.max(0, r.top);
    return w < MIN_W || h < MIN_H ? 0 : w * h;
  }
  const under = (v) => {
    const r = v.getBoundingClientRect();
    return mouse[0] >= r.left && mouse[0] <= r.right && mouse[1] >= r.top && mouse[1] <= r.bottom;
  };
  /** Is the bar's place in the video really on screen, and not under the page's own header or a dialog? */
  function corner(v) {
    const r = v.getBoundingClientRect(), x = MID ? r.left + r.width / 2 - 19 : r.left + GAP, y = r.top + GAP;
    if (x < 0 || y < 0 || x + 38 > innerWidth || y + 36 > innerHeight) return false;
    const top = document.elementsFromPoint(x + 19, y + 18).find((e) => e !== host);
    for (let e = top; e && !e.contains(v); e = e.parentElement) if (/fixed|sticky/.test(getComputedStyle(e).position)) return false;
    return true;
  }
  // ponytail: videos inside a page's own shadow roots are not seen; walk open roots if a site needs it.
  function best() {
    const all = [];
    for (const v of document.querySelectorAll(VIDEO)) {
      if (v.mediaKeys || !source(v) || gone.get(v) === source(v)) continue; // protected, nothing loaded, hidden
      const s = seenArea(v) * (under(v) ? 100 : v.paused ? 0.01 : 1);
      if (s) all.push([s, v]);
    }
    return all.sort((a, b) => b[0] - a[0]).find(([, v]) => corner(v))?.[1] ?? null;
  }

  chrome.runtime.onMessage.addListener((m, sender, reply) => {
    if (sender.id !== chrome.runtime.id || m.cmd !== 'post') return;
    const v = best() ?? document.querySelector(VIDEO);
    reply((v && post(v)) || location.href);
  });

  const el = (name, cls, text) => {
    const e = document.createElement(name);
    if (cls) e.className = cls;
    if (text) e.textContent = text;
    return e;
  };
  function drawing(d, cls) {
    const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg'), p = document.createElementNS(ns, 'path');
    s.setAttribute('viewBox', '0 0 16 16');
    s.setAttribute('class', cls);
    s.setAttribute('aria-hidden', 'true');
    p.setAttribute('d', d);
    p.setAttribute('pathLength', '1');
    s.append(p);
    return s;
  }

  const CSS = `
    * { box-sizing: border-box; }
    .wrap {
      --bg: #fbfbfa; --text: #191815; --dim: #6d6b65; --line: rgb(25 24 21 / .1); --hover: rgb(25 24 21 / .05); --accent: #b9650f; --on: #fff; --glass: rgb(251 251 250 / .62); --rim: rgb(255 255 255 / .7);
      font: 13px/1.3 'Segoe UI Variable Text', 'Segoe UI', system-ui, sans-serif; color: var(--text); font-variant-numeric: tabular-nums; user-select: none; text-align: left;
    }
    @media (prefers-color-scheme: dark) { .wrap { --bg: #1c1b18; --text: #f3f1ec; --dim: #a09c93; --line: rgb(243 241 236 / .1); --hover: rgb(243 241 236 / .07); --accent: #eba44a; --on: #171614; --glass: rgb(28 27 24 / .58); --rim: rgb(255 255 255 / .16); } }
    button { font: inherit; color: inherit; border: 0; background: none; padding: 0; margin: 0; cursor: pointer; }
    button:focus { outline: none; }
    button:focus-visible { outline: 2px solid #eba44a; outline-offset: -2px; }
    svg { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; flex: none; display: block; }

    /* Liquid glass: the video shows through, bent a little brighter at the top edge. At rest it all but
       disappears; the pointer over the video (or on the bar) brings it back. */
    .bar {
      display: inline-flex; align-items: stretch; height: 36px; border-radius: 13px; overflow: hidden; color: #f6f4ef;
      background: linear-gradient(180deg, rgb(255 255 255 / .2), rgb(255 255 255 / .04) 55%, rgb(255 255 255 / .06)), rgb(18 17 15 / .22);
      box-shadow: 0 6px 22px rgb(0 0 0 / .26), inset 0 1px .5px rgb(255 255 255 / .38), inset 0 -1px .5px rgb(255 255 255 / .1), inset 0 0 0 1px rgb(255 255 255 / .14);
      backdrop-filter: blur(14px) saturate(1.8) brightness(.92); -webkit-backdrop-filter: blur(14px) saturate(1.8) brightness(.92);
      text-shadow: 0 1px 2px rgb(0 0 0 / .35);
      opacity: .16; scale: .92; transform-origin: 50% 0;
      transition: opacity .45s ease, scale .5s cubic-bezier(.3, 1.3, .4, 1), background .3s, box-shadow .3s;
      animation: in .42s cubic-bezier(.2, 1.1, .35, 1);
    }
    .near .bar, .open .bar, .bar:hover, .bar:focus-within { opacity: 1; scale: 1; transition-duration: .2s, .38s, .3s, .3s; }
    .bar:hover { background: linear-gradient(180deg, rgb(255 255 255 / .24), rgb(255 255 255 / .06) 55%, rgb(255 255 255 / .1)), rgb(18 17 15 / .5); }
    .bar button { display: flex; align-items: center; justify-content: center; gap: 7px; height: 36px; transition: background .18s, color .18s; }
    .bar button:hover { background: rgb(255 255 255 / .14); }
    .bar button svg { transition: scale .2s cubic-bezier(.3, 1.4, .5, 1); }
    .bar button:active svg { scale: .84; }
    .more { display: grid; grid-template-columns: 0fr; transition: grid-template-columns .34s cubic-bezier(.25, 1, .3, 1); }
    .more > * { overflow: hidden; min-width: 0; white-space: nowrap; }
    .more button { width: 38px; }
    .more span.t { padding-right: 13px; font-weight: 600; }
    .open .more { grid-template-columns: 1fr; }
    .bar .get { min-width: 38px; padding-left: 11px; }
    .bar .get > svg { color: #eba44a; margin-right: 4px; transition: margin .26s cubic-bezier(.3, .9, .3, 1); }
    .open .get > svg { margin-right: 0; }
    .open .bar .get { background: #eba44a; color: #171614; }
    .open .bar .get > svg { color: inherit; }

    .panel { position: relative; width: 300px; margin-top: 8px; border-radius: 18px; overflow: hidden; display: flex; flex-direction: column; transform-origin: 56px 0;
      background: linear-gradient(160deg, rgb(255 255 255 / .14), transparent 40%), var(--glass);
      backdrop-filter: blur(22px) saturate(1.9); -webkit-backdrop-filter: blur(22px) saturate(1.9);
      box-shadow: 0 18px 48px rgb(0 0 0 / .3), inset 0 1px .5px var(--rim), inset 0 0 0 1px rgb(255 255 255 / .12), 0 0 0 .5px rgb(0 0 0 / .18);
      animation: drop .34s cubic-bezier(.2, 1.15, .35, 1); }
    .panel.out { animation: lift .16s cubic-bezier(.4, 0, 1, 1) forwards; pointer-events: none; }
    .panel[hidden] { display: none; }
    .mid { display: grid; justify-items: center; }
    .mid .panel { transform-origin: 50% 0; }
    .head { display: flex; align-items: center; gap: 10px; padding: 12px 10px 10px 14px; border-bottom: 1px solid var(--line); flex: none; background: linear-gradient(180deg, rgb(255 255 255 / .1), transparent); }
    .head > div { flex: 1; min-width: 0; display: grid; gap: 1px; }
    .head b { font-size: 14px; font-weight: 650; }
    .head small { color: var(--dim); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .head button { width: 28px; height: 28px; border-radius: 9px; display: grid; place-items: center; color: var(--dim); }
    .head button:hover { background: var(--hover); color: var(--text); }
    .capy { width: 34px; height: 24px; stroke-width: 9; }
    .capy .y { fill: var(--accent); stroke: none; }
    .capy .s { stroke: var(--accent); }
    .body.again { animation: fade .2s ease-out; }
    .body.again .row { animation: none; }
    .body { overflow-y: auto; padding: 4px 8px 8px; scrollbar-width: thin; scrollbar-color: var(--line) transparent; overscroll-behavior: contain; }
    h3 { display: flex; align-items: center; gap: 7px; margin: 0; padding: 10px 8px 5px; font-size: 11.5px; font-weight: 600; color: var(--dim); }
    h3 svg { width: 14px; height: 14px; }
    .row { position: relative; display: grid; grid-template-columns: 1fr 44px 104px; align-items: center; width: 100%; height: 36px; padding: 0 10px; border-radius: 10px; text-align: left; transition: background .14s, color .14s; animation: up .34s cubic-bezier(.2, 1, .35, 1) both; animation-delay: calc(var(--n) * 24ms); }
    .row b { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .row i { font-style: normal; font-size: 10.5px; font-weight: 600; color: var(--accent); margin-left: 6px; }
    .row span { color: var(--dim); font-size: 12px; }
    .row span:last-child { text-align: right; }
    .row:hover { background: color-mix(in srgb, var(--accent) 88%, transparent); color: var(--on); box-shadow: inset 0 1px .5px rgb(255 255 255 / .3); }
    .row:hover :is(span, i) { color: inherit; }
    .busy .bar, .ok .bar, .bad .bar { opacity: 1; }
    .ok .get { background: #eba44a; color: #171614; }
    .ok .get > svg { color: inherit; }
    .bad .bar { animation: shake .3s; }
    .spin { width: 16px; height: 16px; border-radius: 8px; color: #eba44a; border: 2px solid currentColor; border-top-color: transparent; animation: spin .7s linear infinite; }
    .tick path { stroke-dasharray: 1; stroke-width: 2; animation: draw .3s ease-out both; }
    .wait { height: 36px; border-radius: 10px; margin-top: 4px; background: linear-gradient(90deg, var(--hover) 25%, var(--line) 50%, var(--hover) 75%) 0 / 300% 100%; animation: wave 1.2s linear infinite; }
    .note { margin: 0; padding: 18px 12px 20px; text-align: center; color: var(--dim); text-wrap: balance; }
    @keyframes in { from { opacity: 0; scale: .86; filter: blur(4px); } }
    @keyframes drop { from { opacity: 0; scale: .92; translate: 0 -6px; filter: blur(6px); } }
    @keyframes lift { to { opacity: 0; scale: .96; translate: 0 -4px; } }
    @keyframes fade { from { opacity: .4; } }
    @keyframes up { from { opacity: 0; translate: 0 8px; } }
    @keyframes spin { to { rotate: 1turn; } }
    @keyframes wave { from { background-position: 100% 0; } to { background-position: -50% 0; } }
    @keyframes draw { from { stroke-dashoffset: 1; } to { stroke-dashoffset: 0; } }
    @keyframes shake { 25% { translate: -4px 0; } 75% { translate: 4px 0; } }
    @media (prefers-reduced-motion: reduce) { *, .row { animation: none !important; transition: none !important; } }`;

  const X = 'm4.2 4.2 7.6 7.6m0-7.6-7.6 7.6';
  const named = (b, text) => {
    b.title = text;
    b.setAttribute('aria-label', text);
    return b;
  };
  const size = (n) => (n >= 1073741824 ? `${(n / 1073741824).toFixed(1)} GB` : n >= 104857 ? `${(n / 1048576).toFixed(n < 10485760 ? 1 : 0)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);
  const called = (h, w) => ({ 4320: '8K', 2160: '4K', 1440: '2K', 1080: 'Full HD', 720: 'HD', 480: 'SD' })[h] ?? (h === 360 ? w.mobile : h ? `${h}p` : w.best);

  function build() {
    const w = conf.words;
    host = el('div');
    host.popover = 'manual';
    // Placed in the page, not the window: it scrolls with the video by itself.
    host.style.cssText = 'all:initial;position:absolute;inset:auto;margin:0;padding:0;border:0;background:none;overflow:visible;width:max-content;height:max-content;z-index:2147483647';
    const shadow = host.attachShadow({ mode: 'closed' });
    if (MID) host.style.translate = '-50%';
    root = el('div', MID ? 'wrap mid' : 'wrap');
    const bar = el('div', 'bar');
    const fold = (...inside) => {
      const a = el('span', 'more'), b = el('span');
      b.append(...inside);
      a.append(b);
      return a;
    };
    const away = named(el('button'), w.tagHide);
    away.append(drawing(X, ''));
    tag = named(el('button', 'get'), w.pick);
    tag.setAttribute('aria-expanded', 'false');
    tag.append(drawing(DOWN, ''), fold(el('span', 't', w.tagGet)));
    pip = named(el('button'), w.tagPip);
    pip.append(drawing('M14 7V3.5H2v9h4.5M8.5 8.5H14v4.2H8.5z', ''));
    bar.append(fold(away), tag, fold(pip));
    menu = el('div', 'panel');
    menu.hidden = true;
    root.append(bar, menu);
    shadow.append(el('style', '', CSS), root);
    // A press here must not also pause the video or open the post.
    for (const t of ['click', 'dblclick', 'contextmenu', 'pointerdown', 'pointerup', 'mousedown', 'mouseup', 'touchstart', 'touchend', 'keydown', 'keyup', 'wheel']) host.addEventListener(t, (e) => e.stopPropagation(), { passive: true });
    shadow.addEventListener('keydown', (e) => e.key === 'Escape' && close());
    tag.onclick = (e) => e.isTrusted && (open ? close() : show());
    // A short stay means it: have the app start reading before the press.
    let stay;
    tag.onpointerenter = () => {
      stay = setTimeout(() => target && warm(target), 120);
    };
    tag.onpointerleave = () => clearTimeout(stay);
    away.onclick = () => {
      if (target) gone.set(target, source(target));
      hide();
      soon();
    };
    pip.onclick = () => {
      target?.removeAttribute('disablepictureinpicture');
      (document.pictureInPictureElement ? document.exitPictureInPicture() : target?.requestPictureInPicture?.())?.catch(() => {});
    };
    document.documentElement.append(host);
  }

  function close() {
    const was = open;
    open = false;
    asked++;
    // A short way out, then gone; a timer, not animationend, so a hidden host cannot leave it showing.
    clearTimeout(closing);
    if (was && !menu.hidden && !still.matches) {
      menu.classList.add('out');
      closing = setTimeout(() => {
        menu.classList.remove('out');
        if (!open) menu.hidden = true;
      }, 160);
    } else menu.hidden = true;
    tag.blur();
    root.classList.remove('open');
    tag.setAttribute('aria-expanded', 'false');
  }

  function capy() {
    const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg');
    s.setAttribute('viewBox', '0 10 200 120');
    s.setAttribute('class', 'capy');
    for (const [cls, d] of [['', 'M40 100c-4-36 18-58 52-58 12 0 21 2 30 6 5-7 13-8 15-3 1 4-1 7-3 9 12 4 22 11 24 22 2 12-6 20-18 21h-14'], ['y', 'M93 29a11 11 0 1 0 22 0 11 11 0 1 0-22 0Z'], ['s', 'M8 103c10-5 18-5 28 0s18 5 28 0 18-5 28 0 18 5 28 0 18-5 28 0 18 5 28 0 10-4 16-4']]) {
      const p = document.createElementNS(ns, 'path');
      p.setAttribute('class', cls);
      p.setAttribute('d', d);
      s.append(p);
    }
    return s;
  }

  function frame(title, ...inside) {
    const w = conf.words, head = el('div', 'head'), text = el('div'), x = named(el('button'), w.back), body = el('div', 'body');
    text.append(el('b', '', w.pick));
    if (title) text.append(el('small', '', title));
    x.append(drawing(X, ''));
    x.onclick = close;
    head.append(capy(), text, x);
    body.append(...inside);
    // A longer list replacing a shorter one: no second entrance, and the reader stays where they were.
    const old = menu.querySelector('.body');
    if (old?.querySelector('.row')) {
      body.classList.add('again');
      queueMicrotask(() => (body.scrollTop = old.scrollTop));
    }
    menu.replaceChildren(head, body);
  }

  async function show() {
    if (!target || !conf || !chrome.runtime?.id) return;
    const v = target, w = conf.words, mine = ++asked;
    open = true;
    state('', w.pick);
    clearTimeout(closing);
    menu.classList.remove('out');
    menu.hidden = false;
    root.classList.add('open');
    tag.setAttribute('aria-expanded', 'true');
    const ask = question(v), send = (more) => chrome.runtime.sendMessage({ ...ask, ...more }).catch(() => null);
    // Every reading adds what it found: the player's, the page's own and the app's, so the list ends up
    // with every size any of them knows. Rows appear as they arrive; the wait bar stays until the last.
    // The app's reading of a bare stream (not the page) only counts when nothing better is known.
    // Opened again, the video starts from what was offered before: rows can be added, never lost or swapped.
    const id = ask.page ?? ask.src;
    let have = shown.get(id) ?? null;
    if (have) list(have, true);
    else frame(w.looking, ...[0, 1, 2, 3].map(() => el('div', 'wait')));
    place();
    const add = (r, waiting) => {
      if (mine !== asked || !r?.ok || !r.options?.length) return;
      have = have ? { ...have, ...r, title: r.title || have.title, old: r.old || have.old, options: joined(have.options, r.options) } : r;
      shown.delete(id);
      shown.set(id, have);
      if (shown.size > 30) shown.delete(shown.keys().next().value);
      list(have, waiting);
    };
    const first = await send({ quick: true });
    if (mine !== asked) return; // closed or asked again meanwhile
    add(first, !first?.final);
    if (first?.final) return warm(v); // the app gets ready for the download
    const [, r] = await Promise.all([Promise.resolve(own(first?.page)).then((x) => add(x, true)), send({}).then((x) => (add(x?.page || !have ? x : null, true), x))]);
    if (mine !== asked) return;
    if (have) list(have);
    else frame('', el('p', 'note', w[r?.error] ?? w.noVideo));
  }

  /** One row per size (and frame rate), the app's reading winning a tie; largest first, then sound, then subtitles. */
  function joined(a, b) {
    const key = (o) => (o.group === 'audio' ? `a:${o.ext}` : o.group === 'subs' ? `s:${o.name}` : `v:${o.height || o.name || ''}:${o.fps > 40 ? o.fps : ''}`);
    const by = new Map(a.map((o) => [key(o), o]));
    for (const o of b) {
      // A size shown stays, unless a stated one comes for a worked-out one: the list must not flicker.
      const old = by.get(key(o)), keep = old?.size && (!o.size || o.approx || !old.approx);
      by.set(key(o), keep ? { ...o, size: old.size, approx: old.approx } : o);
    }
    const order = { video: 0, audio: 1, subs: 2 };
    return [...by.values()].sort((x, y) => order[x.group ?? 'video'] - order[y.group ?? 'video'] || (x.group ? 0 : (y.height || 0) - (x.height || 0) || (y.fps || 0) - (x.fps || 0)));
  }

  const own = (page) => (page && typeof facebookVideo === 'function' ? facebookVideo(page) : null);
  const question = (v) => ({ cmd: 'choices', src: v.currentSrc || '', seconds: Number.isFinite(v.duration) ? v.duration : 0, page: post(v), href: location.href, height: Math.min(v.videoWidth, v.videoHeight) || 0 });
  function warm(v) {
    if (!chrome.runtime?.id) return;
    const q = question(v), id = q.page ?? q.src;
    if (warmed === id) return;
    warmed = id;
    chrome.runtime.sendMessage({ ...q, warm: true }).then((r) => own(r?.page), () => {});
  }

  function list(r, waiting) {
    const w = conf.words, parts = [];
    let n = 0;
    for (const [group, name, d] of [['video', w.secVideo, 'M2 4.5h8.5v7H2zM10.5 7l3.5-2v6l-3.5-2'], ['audio', w.secAudio, 'M6 12V3.5l7-1.2v8.2M6 12a2 1.6 0 1 1-4 0 2 1.6 0 0 1 4 0ZM13 10.5a2 1.6 0 1 1-4 0 2 1.6 0 0 1 4 0Z'], ['subs', w.secSubs, 'M2 4h12M2 8h8M2 12h10']]) {
      const rows = r.options.filter((o) => (o.group ?? 'video') === group);
      if (!rows.length) continue;
      const h = el('h3');
      h.append(drawing(d, ''), el('span', '', name));
      parts.push(h, ...rows.map((o) => row(o, group, n++)));
    }
    if (waiting) parts.push(el('div', 'wait'));
    if (r.need) parts.push(el('p', 'note', (r.need.premium ? w.needPremium : w.needLogin).replace('$1', r.need.names)));
    if (r.hint) parts.push(el('p', 'note', w[r.hint]));
    if (r.old) parts.push(el('p', 'note', w.oldApp));
    frame(r.title, ...parts);
    listed = performance.now();
    place();
  }

  const DOWN = 'M8 2.8v8.4M4.2 7.6 8 11.4l3.8-3.8M3 13.6h10';
  function state(kind, text) {
    root.classList.remove('busy', 'ok', 'bad');
    if (kind) root.classList.add(kind);
    const d = { ok: 'm3.6 8.4 2.9 2.9 5.8-6.2', bad: 'M8 3v6M8 12.4v.1' }[kind] ?? DOWN;
    tag.firstChild.replaceWith(kind === 'busy' ? el('i', 'spin') : drawing(d, kind === 'ok' ? 'tick' : ''));
    named(tag, text);
  }

  function row(o, group, n) {
    const w = conf.words, b = el('button', 'row'), name = el('b');
    b.style.setProperty('--n', Math.min(n, 12));
    name.textContent = group === 'subs' ? o.name : group === 'audio' ? (o.ext === 'mp3' ? 'MP3' : w.original) : o.name || called(o.height, w);
    const extra = o.fps > 40 ? `${o.fps}fps` : o.auto ? w.autoSub : '';
    if (extra) name.append(el('i', '', extra));
    const detail = [o.size ? `${o.approx ? '≈ ' : ''}${size(o.size)}` : '', group === 'video' ? (o.height ? `${o.height}p` : '') : o.kbps ? `${o.kbps}kbps` : ''].filter(Boolean).join(' · ');
    b.append(name, el('span', '', o.ext ? `.${o.ext}` : ''), el('span', '', detail));
    b.onclick = async (e) => {
      // A row that just moved into place under the pointer is not what the press was aimed at.
      if (!e.isTrusted || performance.now() - listed < 350) return;
      // Out of the way at once; the small icon tells the rest.
      close();
      state('busy', w.tagGet);
      const r = await chrome.runtime.sendMessage({ cmd: 'media', ...o.send }).catch(() => null);
      state(r?.ok ? 'ok' : 'bad', r?.ok ? w.sent : w.notSent);
      setTimeout(() => state('', w.pick), r?.ok ? 1600 : 4000);
    };
    return b;
  }

  function hide() {
    if (!host) return;
    close();
    if (host.matches(':popover-open')) host.hidePopover();
    // The inline styles that keep the page's out also undo the browser's own hiding.
    host.style.display = 'none';
  }

  /** Inside the video, at its top; only the panel may reach out of it. */
  function place() {
    if (!target) return;
    const r = target.getBoundingClientRect();
    const left = MID ? r.left + r.width / 2 : r.left + GAP, top = r.top + GAP;
    if (open) {
      const at = MID ? left - 150 : left;
      menu.style.translate = `${Math.round(Math.max(GAP, Math.min(at, innerWidth - 300 - GAP)) - at)}px`;
      menu.style.maxHeight = `${Math.round(Math.max(200, Math.min(380, innerHeight - top - 44 - GAP)))}px`;
    }
    host.style.left = `${Math.round(left + scrollX)}px`;
    host.style.top = `${Math.round(top + scrollY)}px`;
  }

  async function update() {
    queued = false;
    if (!chrome.runtime?.id) return stop(); // the extension was reloaded
    if (document.hidden) return;
    const v = open && target?.isConnected ? target : best();
    if (!v || !seenArea(v) || !corner(v)) {
      target = null;
      return hide();
    }
    if (!conf || stale) {
      stale = false;
      conf = (await chrome.runtime.sendMessage({ cmd: 'tag' }).catch(() => null)) ?? conf;
      if (!conf) return;
    }
    if (!conf.on) return hide();
    if (!host) build();
    if (!host.isConnected) document.documentElement.append(host);
    target = v;
    host.style.display = 'block';
    if (!host.matches(':popover-open')) host.showPopover();
    pip.hidden = !document.pictureInPictureEnabled || v.localName !== 'video';
    root.classList.toggle('near', under(v) && performance.now() - moved < 2600);
    place();
  }
  const soon = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(update);
  };
  const move = (e) => {
    mouse = [e.clientX, e.clientY];
    moved = performance.now();
    soon();
  };
  const outside = (e) => open && e.target !== host && close();
  // Whatever entered the top layer last is on top.
  const full = () => {
    if (host?.matches(':popover-open')) host.hidePopover();
    soon();
  };
  const timer = setInterval(soon, 500);
  addEventListener('pointermove', move, { passive: true, capture: true });
  addEventListener('scroll', soon, { passive: true, capture: true });
  addEventListener('resize', soon, { passive: true });
  addEventListener('pointerdown', outside, { passive: true, capture: true });
  document.addEventListener('fullscreenchange', full);
  chrome.storage.onChanged.addListener(() => (stale = true));

  function stop() {
    clearInterval(timer);
    removeEventListener('pointermove', move, { capture: true });
    removeEventListener('scroll', soon, { capture: true });
    removeEventListener('resize', soon);
    removeEventListener('pointerdown', outside, { capture: true });
    document.removeEventListener('fullscreenchange', full);
    host?.remove();
  }
})();
