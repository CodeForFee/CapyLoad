<script>
  import { app, boot, bytes, isLink, nameOf, run, t, typeNames, typeOf } from './state.svelte.js';
  import Row from './Row.svelte';
  import Detail from './Detail.svelte';
  import AddDialog from './AddDialog.svelte';
  import SettingsDialog from './SettingsDialog.svelte';
  import RemoveDialog from './RemoveDialog.svelte';
  import LinkDialog from './LinkDialog.svelte';
  import ToolsDialog from './ToolsDialog.svelte';
  import ZipDialog from './ZipDialog.svelte';

  boot();

  const STATUS = ['all', 'running', 'queued', 'paused', 'done', 'error'];
  const matches = (i, f) => f === 'all' || i.status === f || typeOf(i) === f;
  const counts = $derived.by(() => {
    const c = { all: app.items.length };
    for (const i of app.items) {
      c[i.status] = (c[i.status] ?? 0) + 1;
      const k = typeOf(i);
      c[k] = (c[k] ?? 0) + 1;
    }
    return c;
  });
  const shown = $derived(
    app.items
      .filter((i) => matches(i, app.filter) && nameOf(i).toLowerCase().includes(app.query.trim().toLowerCase()))
      .sort((a, b) => (b.status === 'running') - (a.status === 'running') || b.id - a.id),
  );
  const speed = $derived(Object.values(app.live).reduce((s, l) => s + l.speed, 0));
  const picked = $derived(app.items.filter((i) => app.selected.includes(i.id)));
  const canPause = $derived(picked.some((i) => i.status === 'running' || i.status === 'queued'));
  const canResume = $derived(picked.some((i) => i.status === 'paused' || (i.status === 'error' && !i.changed)));

  $effect(() => {
    const dark = matchMedia('(prefers-color-scheme: dark)');
    const apply = () => {
      const th = app.settings.theme;
      document.documentElement.dataset.theme = th === 'light' || th === 'dark' ? th : dark.matches ? 'dark' : 'light';
    };
    apply();
    dark.addEventListener('change', apply);
    return () => dark.removeEventListener('change', apply);
  });
  $effect(() => {
    document.documentElement.lang = app.settings.lang ?? 'vi';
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

  const openAdd = (text = '') => (app.dialog = { kind: 'add', text });
  const pause = (list) => run('pause', { ids: list.map((i) => i.id) });
  const resume = (list) => run('resume', { ids: list.map((i) => i.id), restart: false });
  const toggle = (i) => (i.status === 'running' || i.status === 'queued' ? pause([i]) : i.changed ? null : resume([i]));
  const activate = (i) => (i.status === 'done' ? run('open_item', { id: i.id, reveal: false }) : toggle(i));
  const askRemove = () => picked.length && (app.dialog = { kind: 'remove', items: picked });

  function keys(e) {
    if (app.dialog || /INPUT|TEXTAREA|SELECT/.test(e.target.tagName)) return;
    const k = e.key;
    if (e.ctrlKey && (k === 'n' || k === 'N')) openAdd();
    else if (e.ctrlKey && (k === 'f' || k === 'F')) document.getElementById('q').focus();
    else if (e.ctrlKey && (k === 'a' || k === 'A')) app.selected = shown.map((i) => i.id);
    else if (k === 'Delete') askRemove();
    else if (k === 'Escape') app.selected = [];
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

<svelte:window onkeydown={keys} onpaste={paste} ondragover={(e) => e.preventDefault()} ondrop={drop} oncontextmenu={(e) => !/INPUT|TEXTAREA/.test(e.target.tagName) && e.preventDefault()} />

<div class="shell">
  <nav>
    <button class="primary add" onclick={() => openAdd()}>+ {t('add')}</button>
    <h3>{t('status')}</h3>
    {#each STATUS as f}
      <button class="ghost item" aria-current={app.filter === f} onclick={() => (app.filter = f)}>
        <span>{t(f)}</span><span class="num dim">{counts[f] || ''}</span>
      </button>
    {/each}
    <h3>{t('types')}</h3>
    {#each typeNames as f}
      <button class="ghost item" aria-current={app.filter === f} onclick={() => (app.filter = f)}>
        <span>{t(f)}</span><span class="num dim">{counts[f] || ''}</span>
      </button>
    {/each}
    <button class="ghost item settings" onclick={() => (app.dialog = { kind: 'settings' })}><span>{t('settings')}</span></button>
  </nav>

  <main>
    <header>
      <button disabled={!canResume} onclick={() => resume(picked)}>{t('resume')}</button>
      <button disabled={!canPause} onclick={() => pause(picked)}>{t('pause')}</button>
      <button disabled={!picked.length} onclick={askRemove}>{t('remove')}</button>
      <span class="gap"></span>
      <button class="ghost" onclick={() => resume(app.items.filter((i) => !i.changed))}>{t('resumeAll')}</button>
      <button class="ghost" onclick={() => pause(app.items)}>{t('pauseAll')}</button>
      <input id="q" type="search" aria-label={t('search')} placeholder={t('search')} bind:value={app.query} />
    </header>

    <div class="list" role="listbox" aria-multiselectable="true" aria-label={t('all')} tabindex="-1">
      {#each shown as i (i.id)}
        <Row item={i} live={app.live[i.id]} selected={app.selected.includes(i.id)} onselect={(e) => select(i, e)} onactivate={() => activate(i)} ontoggle={() => toggle(i)} />
      {:else}
        {#if app.ready}
          <div class="empty">
            {#if app.items.length}
              <p class="dim">{t('emptyFilter')}</p>
            {:else}
              <strong>{t('emptyTitle')}</strong>
              <p class="dim">{t('emptyHint')}</p>
              <button class="primary" onclick={() => openAdd()}>+ {t('add')}</button>
            {/if}
          </div>
        {/if}
      {/each}
    </div>

    {#if picked.length === 1}<Detail item={picked[0]} live={app.live[picked[0].id]} />{/if}

    <footer class="num dim">
      <span class="total">{bytes(speed)}/s</span>
      <span>{t('running')}: {counts.running ?? 0}</span>
      {#if picked.length > 1}<span>{t('selected', picked.length)}</span>{/if}
      <span class="gap"></span>
      {#if app.settings.limit}<span>≤ {bytes(app.settings.limit)}/s</span>{/if}
      <span>CapyLoad {app.version}</span>
    </footer>
  </main>
</div>

{#if app.dialog?.kind === 'add'}<AddDialog text={app.dialog.text} />{/if}
{#if app.dialog?.kind === 'settings'}<SettingsDialog />{/if}
{#if app.dialog?.kind === 'remove'}<RemoveDialog items={app.dialog.items} />{/if}
{#if app.dialog?.kind === 'tools'}<ToolsDialog />{/if}
{#if app.dialog?.kind === 'zip'}<ZipDialog item={app.dialog.item} />{/if}
{#if app.dialog?.kind === 'link'}<LinkDialog item={app.dialog.item} />{/if}
{#if app.toast}<div class="toast" role="alert">{app.toast}</div>{/if}

<style>
  .shell { display: grid; grid-template-columns: 196px 1fr; height: 100%; }
  nav { background: var(--panel); border-right: 1px solid var(--line); padding: 14px 10px; display: flex; flex-direction: column; gap: 1px; overflow-y: auto; }
  .add { margin: 0 2px 8px; padding: 9px; }
  h3 { margin: 12px 10px 4px; font-size: 11.5px; font-weight: 600; color: var(--dim); }
  .item { display: flex; justify-content: space-between; text-align: left; padding: 5px 10px; flex: none; }
  .item[aria-current='true'] { background: var(--raise); border-color: var(--line); }
  .settings { margin-top: auto; }
  main { display: grid; grid-template-rows: auto 1fr auto auto; min-width: 0; min-height: 0; }
  header { display: flex; gap: 6px; padding: 12px 14px; align-items: center; border-bottom: 1px solid var(--line); }
  header input { width: 170px !important; }
  .gap { flex: 1; }
  .list { overflow-y: auto; outline: none; }
  .empty { display: grid; justify-items: center; gap: 6px; padding-top: 18vh; }
  .empty strong { font-size: 18px; font-weight: 600; }
  .empty p { margin: 0 0 10px; }
  footer { display: flex; gap: 18px; padding: 7px 16px; border-top: 1px solid var(--line); background: var(--panel); }
  .total { color: var(--yuzu); min-width: 82px; }
  .toast { position: fixed; bottom: 48px; left: 50%; translate: -50%; background: var(--raise); border: 1px solid var(--bad); border-radius: 9px; padding: 10px 16px; max-width: 70vw; box-shadow: 0 8px 30px #0006; }
</style>
