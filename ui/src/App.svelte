<script>
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { tick } from 'svelte';
  import { flip } from 'svelte/animate';
  import { fade, slide } from 'svelte/transition';
  import { AREAS, app, areaOf, boot, isLink, nameOf, onNew, run, t, theme, toast, typeOf } from './state.svelte.js';
  import { dockIn, ms, pop, unfold } from './motion.js';
  import Icon from './Icon.svelte';
  import Row from './Row.svelte';
  import Capy from './Capy.svelte';
  import Dock from './Dock.svelte';
  import Update from './Update.svelte';
  import Detail from './Detail.svelte';
  import AddDialog from './AddDialog.svelte';
  import SettingsDialog from './SettingsDialog.svelte';
  import RemoveDialog from './RemoveDialog.svelte';
  import LinkDialog from './LinkDialog.svelte';
  import ZipDialog from './ZipDialog.svelte';

  onNew((ids) => {
    const list = app.items.filter((i) => ids.includes(i.id));
    if (!list.length) return;
    if (!list.every((i) => matches(i, app.filter))) app.filter = 'all';
    if (!list.every((i) => app.area === 'all' || areaOf(i) === app.area)) app.area = 'all';
    app.query = '';
    app.selected = list.map((i) => i.id);
    tick().then(() => document.getElementById(`row-${app.selected[0]}`)?.scrollIntoView({ block: 'nearest' }));
  });
  boot();

  const win = getCurrentWindow();
  const TABS = { all: null, running: ['running', 'queued'], paused: ['paused', 'error'], done: ['done'] };
  const matches = (i, f) => !TABS[f] || TABS[f].includes(i.status);
  // The type is searchable too: "video", "nhạc".
  const found = (i, q) => !q || `${nameOf(i)} ${t(typeOf(i))}`.toLowerCase().includes(q);
  // Only areas that have something; a single one needs no choice.
  const areas = $derived(Object.keys(AREAS).filter((a) => app.items.some((i) => areaOf(i) === a)));
  const here = $derived(app.items.filter((i) => matches(i, app.filter)));
  const shown = $derived(
    here
      .filter((i) => (app.area === 'all' || areaOf(i) === app.area) && found(i, app.query.trim().toLowerCase()))
      .sort((a, b) => (b.status === 'running') - (a.status === 'running') || b.id - a.id),
  );
  const picked = $derived(app.items.filter((i) => app.selected.includes(i.id)));
  const one = $derived(picked.length === 1 ? picked[0] : null);
  // Toolbar buttons act on the selection, or on everything when nothing is selected.
  const scope = $derived(picked.length ? picked : app.items);
  const canPause = $derived(scope.some((i) => i.status === 'running' || i.status === 'queued'));
  const canResume = $derived(scope.some((i) => i.status === 'paused' || (i.status === 'error' && !i.changed)));
  const runLabel = $derived(t(canPause ? (picked.length ? 'pause' : 'pauseAll') : picked.length ? 'resume' : 'resumeAll'));
  let inspector = $state(false);
  let menu = $state(null);
  let tabs = $state({});
  let pill = $state({ x: 0, w: 0 });

  $effect(() => {
    // Re-measure when the choice, the language or a count changes.
    void [app.filter, app.settings.lang, app.items.length, ...app.items.map((i) => i.status)];
    const el = tabs[app.filter];
    if (el) pill = { x: el.offsetLeft, w: el.offsetWidth };
  });
  $effect(theme);
  $effect(() => {
    // The last one of its kind was removed.
    if (app.area !== 'all' && (areas.length < 2 || !areas.includes(app.area))) app.area = 'all';
  });

  function select(i, e) {
    if (e.shiftKey && app.selected.length) {
      const a = shown.findIndex((x) => x.id === app.selected[0]);
      const b = shown.findIndex((x) => x.id === i.id);
      if (a >= 0) {
        const part = shown.slice(Math.min(a, b), Math.max(a, b) + 1).map((x) => x.id);
        app.selected = [app.selected[0], ...part.filter((id) => id !== app.selected[0])];
        return;
      }
    }
    if (e.ctrlKey) {
      app.selected = app.selected.includes(i.id) ? app.selected.filter((x) => x !== i.id) : [...app.selected, i.id];
    } else app.selected = [i.id];
  }

  // A plain click shows the details at once; picking several does not.
  function click(i, e) {
    select(i, e);
    if (!e.shiftKey && !e.ctrlKey) inspector = true;
  }
  function clear() {
    app.selected = [];
    inspector = false;
  }

  const openAdd = (text = '') => (app.dialog = { kind: 'add', text });
  const pause = (list) => run('pause', { ids: list.map((i) => i.id) });
  const resume = (list) => run('resume', { ids: list.filter((i) => !i.changed).map((i) => i.id), restart: false });
  const restart = (i) => run('resume', { ids: [i.id], restart: true });
  const reveal = (i) => run('open_item', { id: i.id, reveal: true });
  const open = (i) => run('open_item', { id: i.id, reveal: false });
  const toggle = (i) => (i.status === 'running' || i.status === 'queued' ? pause([i]) : i.changed ? restart(i) : resume([i]));
  const activate = (i) => (i.status === 'done' ? open(i) : toggle(i));
  const askRemove = () => picked.length && (app.dialog = { kind: 'remove', items: picked });
  const copy = (i) => navigator.clipboard.writeText(i.url).catch((e) => toast(String(e)));

  function context(i, e) {
    if (!app.selected.includes(i.id)) app.selected = [i.id];
    const on = i.status === 'running' || i.status === 'queued';
    const stopped = i.status === 'paused' || i.status === 'error';
    const items = [
      i.status === 'done' && [t('open'), () => open(i)],
      [t('folder'), () => reveal(i)],
      [t('copy'), () => copy(i)],
      null,
      on && [t('pause'), () => pause(picked)],
      stopped && !i.changed && [t('resume'), () => resume(picked)],
      stopped && [t('restart'), () => restart(i)],
      stopped && [t('newLink'), () => (app.dialog = { kind: 'link', item: i })],
      i.kind === 'http' && i.status !== 'done' && /\.zip$/i.test(nameOf(i)) && [t('zip'), () => (app.dialog = { kind: 'zip', item: i })],
      i.status !== 'done' && null,
      [t('remove') + '…', askRemove],
    ].filter((x) => x !== false);
    menu = { x: Math.min(e.clientX, innerWidth - 220), y: Math.min(e.clientY, innerHeight - items.length * 32 - 16), items };
  }

  function keys(e) {
    if (menu) {
      if (e.key === 'Escape') menu = null;
      return;
    }
    if (app.dialog || /INPUT|TEXTAREA|SELECT/.test(e.target.tagName)) return;
    const k = e.key;
    if (e.ctrlKey && (k === 'n' || k === 'N')) openAdd();
    else if (e.ctrlKey && (k === 'f' || k === 'F')) document.getElementById('q').focus();
    else if (e.ctrlKey && (k === 'a' || k === 'A')) app.selected = shown.map((i) => i.id);
    else if (e.ctrlKey && (k === 'i' || k === 'I')) inspector = !inspector;
    else if (e.ctrlKey && k === ',') app.dialog = { kind: 'settings' };
    else if (k === 'Delete') askRemove();
    else if (k === 'Escape') clear();
    else if (k === ' ' && picked.length && e.target.tagName !== 'BUTTON') (canPause ? pause : resume)(picked);
    else if (k === 'Enter' && picked.length === 1 && e.target.tagName !== 'BUTTON') activate(picked[0]);
    else if ((k === 'ArrowDown' || k === 'ArrowUp') && shown.length) {
      const at = shown.findIndex((i) => i.id === app.selected.at(-1));
      const to = at < 0 ? 0 : Math.max(0, Math.min(shown.length - 1, at + (k === 'ArrowDown' ? 1 : -1)));
      select(shown[to], { shiftKey: e.shiftKey });
      document.getElementById(`row-${shown[to].id}`)?.scrollIntoView({ block: 'nearest' });
    } else return;
    e.preventDefault();
  }
  function paste(e) {
    if (app.dialog || /INPUT|TEXTAREA/.test(e.target.tagName)) return;
    const s = e.clipboardData.getData('text').trim();
    if (s.split(/\s+/).some(isLink)) openAdd(s);
  }
  function drop(e) {
    e.preventDefault();
    const s = e.dataTransfer.getData('text/uri-list') || e.dataTransfer.getData('text');
    const links = s.split(/\s+/).filter(isLink);
    if (links.length) openAdd(links.join('\n'));
  }
</script>

<svelte:window onkeydown={keys} onpaste={paste} ondragover={(e) => e.preventDefault()} ondrop={drop} onblur={() => (menu = null)}
  oncontextmenu={(e) => !/INPUT|TEXTAREA/.test(e.target.tagName) && e.preventDefault()} />

<header data-tauri-drag-region>
  <div class="tabs">
    <i class="pill" style:width="{pill.w}px" style:transform="translateX({pill.x}px)"></i>
    {#each Object.keys(TABS) as f (f)}
      {@const n = app.items.filter((i) => matches(i, f)).length}
      <button bind:this={tabs[f]} aria-current={app.filter === f} onclick={() => ((app.filter = f), (app.selected = []))}>{t('f_' + f)}{#if n && f !== 'all'}<span class="n">{n}</span>{/if}</button>
    {/each}
  </div>
  <span class="gap" data-tauri-drag-region></span>
  <Update />
  <label class="find"><Icon name="search" size={15} /><input id="q" type="search" aria-label={t('search')} placeholder={t('searchShort')} bind:value={app.query} /></label>
  <button class="icon" disabled={!canPause && !canResume} title={runLabel} aria-label={runLabel} onclick={() => (canPause ? pause(scope) : resume(scope))}>{#key canPause}<span class="swap"><Icon name={canPause ? 'pause' : 'play'} /></span>{/key}</button>
  {#if picked.length}<span transition:slide={{ axis: 'x', duration: ms(160) }}><button class="icon" title="{t('remove')} (Delete)" aria-label={t('remove')} onclick={askRemove}><Icon name="trash" /></button></span>{/if}
  <button class="icon" aria-pressed={inspector} title="{t('info')} (Ctrl+I)" aria-label={t('info')} onclick={() => (inspector = !inspector)}><Icon name="info" /></button>
  <button class="icon" title="{t('settings')} (Ctrl+,)" aria-label={t('settings')} onclick={() => (app.dialog = { kind: 'settings' })}><Icon name="settings" /></button>
  <span class="sep"></span>
  <button class="icon win" title={t('minimize')} aria-label={t('minimize')} onclick={() => win.minimize()}><Icon name="min" size={14} /></button>
  <button class="icon win" title={t('maximize')} aria-label={t('maximize')} onclick={() => win.toggleMaximize()}><Icon name="max" size={14} /></button>
  <button class="icon win" title={t('close')} aria-label={t('close')} onclick={() => win.close()}><Icon name="x" size={14} /></button>
</header>

<main>
  <div class="stage">
  {#if areas.length > 1}
    <div class="areas" role="group" aria-label={t('a_media')}>
      {#each ['all', ...areas] as a (a)}
        {@const n = a === 'all' ? here.length : here.filter((i) => areaOf(i) === a).length}
        <button aria-pressed={app.area === a} onclick={() => ((app.area = a), (app.selected = []))}>{#if a !== 'all'}<Icon name={AREAS[a]} size={14} />{/if}{t('a_' + a)}<span class="n">{n}</span></button>
      {/each}
    </div>
  {/if}
  <!-- svelte-ignore a11y_click_events_have_key_events: Escape clears the selection -->
  <div class="list" role="listbox" aria-multiselectable="true" aria-label={t('f_all')} tabindex="-1" onclick={(e) => e.target === e.currentTarget && clear()}>
    <div class="col">
      {#each shown as i (i.id)}
        <div animate:flip={{ duration: ms(300) }} in:unfold out:unfold={{ duration: 200 }}>
          <Row item={i} live={app.live[i.id]} selected={app.selected.includes(i.id)} onselect={(e) => click(i, e)} onactivate={() => activate(i)} ontoggle={() => toggle(i)} onreveal={() => reveal(i)} oncontext={(e) => context(i, e)} />
        </div>
      {/each}
    </div>
    {#if app.ready && !shown.length}
      <div class="empty dim" in:fade={{ duration: ms(250), delay: ms(150) }}>
        {#if app.items.length}<span>{t('emptyFilter')}</span>
        {:else}<Capy /><strong>{t('emptyTitle')}</strong><span>{t('emptyHint')}</span>{/if}
      </div>
    {/if}
  </div>
  <Dock onadd={openAdd} />
  </div>
  {#if inspector}
    <div class="side" transition:dockIn>
      <Detail item={one} live={one ? app.live[one.id] : null} ontoggle={() => toggle(one)} onopen={() => open(one)} onreveal={() => reveal(one)} oncopy={() => copy(one)} onclose={() => (inspector = false)} />
    </div>
  {/if}
</main>

{#if menu}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions: Escape closes it too -->
  <div class="veil" onclick={() => (menu = null)} oncontextmenu={(e) => { e.preventDefault(); menu = null; }}></div>
  <div class="menu" role="menu" style:left="{menu.x}px" style:top="{menu.y}px" transition:pop={{ duration: 130, y: -6 }}>
    {#each menu.items as m}
      {#if m}<button role="menuitem" onclick={() => { menu = null; m[1](); }}>{m[0]}</button>{:else}<hr />{/if}
    {/each}
  </div>
{/if}

{#if app.dialog?.kind === 'add'}<AddDialog text={app.dialog?.text ?? ''} />{/if}
{#if app.dialog?.kind === 'settings'}<SettingsDialog />{/if}
{#if app.dialog?.kind === 'remove'}<RemoveDialog items={app.dialog?.items ?? []} />{/if}
{#if app.dialog?.kind === 'link'}<LinkDialog item={app.dialog?.item} />{/if}
{#if app.dialog?.kind === 'zip'}<ZipDialog item={app.dialog?.item} />{/if}
{#if app.toast}<div class="toast" role="alert" transition:pop={{ y: 14 }}><Icon name="warn" size={15} />{app.toast}</div>{/if}

<style>
  header { display: flex; align-items: center; gap: 3px; height: 56px; padding: 0 10px 0 16px; }
  .gap { flex: 1; align-self: stretch; }
  .sep { width: 1px; height: 18px; background: var(--line); margin: 0 7px; }
  .tabs { position: relative; display: flex; }
  .pill { position: absolute; inset: 0 auto 0 0; border-radius: 9px; background: var(--press); transition: transform 0.32s cubic-bezier(0.3, 1.25, 0.45, 1), width 0.32s cubic-bezier(0.3, 1.25, 0.45, 1); }
  .tabs button { position: relative; background: none; box-shadow: none; padding: 6px 13px; color: var(--dim); transition: color 0.2s; font-weight: 500; }
  .tabs button:hover, .tabs button[aria-current='true'] { color: var(--text); }
  .n { margin-left: 6px; font-size: 11.5px; opacity: 0.65; }
  .find { display: flex; align-items: center; position: relative; color: var(--dim); margin-right: 4px; }
  .find :global(svg) { position: absolute; left: 10px; pointer-events: none; }
  .find input { width: 116px; padding: 6px 8px 6px 31px; border-radius: 9px; background: var(--hover); box-shadow: none; color: var(--text); transition: width 0.28s cubic-bezier(0.3, 1.1, 0.45, 1); }
  .find input:focus { width: 190px; }
  .win { color: var(--dim); }
  .swap { display: grid; animation: swap 0.22s ease-out; }
  @keyframes swap { from { scale: 0.5; opacity: 0; } }
  main { overflow: hidden; display: flex; min-height: 0; height: calc(100% - 56px); }
  .stage { position: relative; flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .areas { display: flex; gap: 4px; flex: none; width: 100%; max-width: 892px; margin: 0 auto; padding: 0 16px 6px; overflow-x: auto; scrollbar-width: none; }
  .areas button { display: flex; align-items: center; gap: 6px; padding: 4px 11px; border-radius: 99px; background: none; color: var(--dim); font-size: 12.5px; flex: none; }
  .areas button:hover { background: var(--hover); color: var(--text); }
  .areas button[aria-pressed='true'] { background: var(--press); color: var(--text); }
  .areas .n { margin-left: 0; }
  .list { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 16px 92px; }
  .list::-webkit-scrollbar-thumb { background-color: transparent; }
  .list:hover::-webkit-scrollbar-thumb { background-color: var(--track); }
  .col { max-width: 860px; margin: 0 auto; }
  .empty { display: grid; justify-items: center; gap: 5px; padding-top: 9vh; text-align: center; }
  .empty strong { font: 600 19px 'Segoe UI Variable Display', 'Segoe UI', sans-serif; color: var(--text); margin-top: 16px; }
  /* A card of its own. Never clipped: a cut shadow shows as a hard edge. */
  .side { flex: none; padding: 2px 16px 18px 4px; }
  .veil { position: fixed; inset: 0; z-index: 9; }
  .menu { position: fixed; z-index: 10; min-width: 190px; padding: 6px; border-radius: 13px; background: var(--raise); box-shadow: var(--shadow); display: grid; transform-origin: top left; }
  .menu button { text-align: left; background: none; box-shadow: none; padding: 6px 11px; border-radius: 8px; transition: background 0.12s; }
  .menu button:hover, .menu button:focus-visible { background: var(--press); outline: none; }
  .menu hr { border: 0; border-top: 1px solid var(--line); margin: 5px 10px; width: auto; }
  .toast { position: fixed; top: 64px; left: 50%; margin-left: -190px; width: 380px; display: flex; gap: 9px; align-items: center; background: var(--raise); border-radius: 13px; padding: 11px 15px; box-shadow: var(--shadow); z-index: 20; }
  .toast :global(svg) { color: var(--accent); flex: none; }
  @media (max-width: 740px) {
    header { flex-wrap: wrap; height: auto; padding: 10px 10px 4px 14px; gap: 4px; }
    .tabs { order: 1; width: 100%; overflow-x: auto; scrollbar-width: none; margin-left: -6px; }
    .tabs button { padding: 6px 11px; }
    .gap, .sep, .win { display: none; }
    .find { flex: 1; }
    .find input, .find input:focus { width: 100%; }
    main { position: relative; height: calc(100% - 88px); }
    .areas { padding: 2px 8px 4px; }
    .list { padding: 4px 8px 84px; }
    .side { position: absolute; inset: auto 0 0; z-index: 6; padding: 0 10px 10px; display: grid; max-height: 100%; }
    .toast { left: 10px; right: 10px; width: auto; margin: 0; }
  }
</style>
