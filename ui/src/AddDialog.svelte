<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { untrack } from 'svelte';
  import { app, bytes, call, expand, isLink, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let { text: initial } = $props();

  let text = $state(untrack(() => initial));
  let name = $state(''), dir = $state(''), sha = $state(''), info = $state(null), error = $state(''), busy = $state(false);
  let asVideo = $state(false), format = $state(''), subs = $state(false), off = $state({}), entries = $state(null), working = $state(false), more = $state(false);
  const links = $derived(expand(text));
  const bad = $derived(links.find((l) => !isLink(l)));
  const one = $derived(links.length === 1 && !bad ? links[0] : '');
  const kind = $derived(asVideo ? 'site' : (info?.kind ?? 'http'));
  const media = $derived(one && (kind === 'site' || kind === 'hls'));

  // Look the link up once typing stops; a newer link wins over a slow older answer.
  $effect(() => {
    const url = one;
    info = null;
    error = '';
    asVideo = false;
    entries = null;
    off = {};
    if (!url) return;
    let live = true;
    const timer = setTimeout(async () => {
      try {
        const r = await invoke('probe', { url });
        if (live) info = r;
      } catch (e) {
        if (live) error = String(e);
      }
    }, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });

  async function pick() {
    const d = await open({ directory: true, defaultPath: dir || app.settings.dir });
    if (d) dir = d;
  }
  async function work(f) {
    working = true;
    await f().catch(() => {});
    working = false;
  }
  const scan = () =>
    work(async () => {
      const l = await call('scan_page', { url: one });
      if (l.length) text = l.join('\n');
      else error = t('noLinks');
    });
  const playlist = () =>
    work(async () => {
      const url = one;
      const l = await call('site_list', { url });
      if (one === url) entries = l;
    });

  async function submit(paused = false) {
    if (!links.length || bad || busy) return;
    busy = true;
    const files = info?.files && Object.values(off).some(Boolean) ? info.files.filter((f) => !off[f.index]).map((f) => f.index) : null;
    const base = { paused, dir: dir || null, kind: one ? kind : null, format: media ? format : '', subs: media && subs, files };
    const list = entries ? entries.filter((_, i) => !off[i]).map((e) => ({ url: e.url })) : links.map((url) => ({ url }));
    try {
      for (const { url } of list) {
        const alone = one && !entries;
        await call('add', { req: { ...base, url, name: alone ? name.trim() || null : null, sha256: alone && kind === 'http' ? sha.trim() || null : null } });
      }
      app.dialog = null;
    } catch {
      busy = false;
    }
  }
</script>

<Dialog title={t('addTitle')} onsubmit={() => submit()}>
  <!-- svelte-ignore a11y_autofocus -->
  <textarea rows={Math.min(8, Math.max(2, text.split('\n').length))} bind:value={text} autofocus spellcheck="false" placeholder={t('addPlaceholder')} aria-label={t('addTitle')}
    onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); submit(); } }}></textarea>

  <div class="info" aria-live="polite">
    {#if bad}<span class="bad clip">{t('badLink', bad)}</span>
    {:else if links.length > 1}{t('linksN', links.length)}
    {:else if error}<span class="bad">{error}</span>
    {:else if info}
      {#if info.name}<b class="clip">{info.name}</b>{/if}
      <span class="dim nowrap">{t('kind_' + kind)}{#if kind === 'http' || kind === 'torrent' || kind === 'ftp' || kind === 'sftp'}{' · '}{info.total == null ? t('unknownSize') : bytes(info.total)}{info.ranges ? '' : ` · ${t('single')}`}{/if}</span>
    {:else if one}<span class="dim">{t('probing')}</span>
    {:else}<span class="dim">{t('addHint')}</span>{/if}
  </div>

  {#if entries || info?.files?.length > 1}
    <div class="files">
      {#if entries}
        {#each entries as e, i}<label><input type="checkbox" checked={!off[i]} onchange={() => (off[i] = !off[i])} /><span class="clip">{e.title}</span></label>{/each}
      {:else}
        {#each info.files as f}<label><input type="checkbox" checked={!off[f.index]} onchange={() => (off[f.index] = !off[f.index])} /><span class="clip">{f.name}</span><span class="dim">{bytes(f.size)}</span></label>{/each}
      {/if}
    </div>
  {/if}

  <div class="group">
    {#if info?.html && one}
      <label><span>{t('asVideo')}</span><input class="switch" type="checkbox" bind:checked={asVideo} /></label>
      <div><span>{t('scan')}</span><button type="button" disabled={working} onclick={scan}>{t('scanGo')}</button></div>
    {/if}
    {#if media}
      <label><span>{t('quality')}</span>
        <select bind:value={format}>
          <option value="">{t('best')}</option>
          {#each ['2160', '1440', '1080', '720', '480', '360'] as h}<option value={h}>≤ {h}p</option>{/each}
          <option value="audio">{t('audioOnly')}</option>
        </select>
      </label>
      {#if kind === 'site'}
        <label><span>{t('subs')}</span><input class="switch" type="checkbox" bind:checked={subs} /></label>
        <div><span>{t('playlist')}</span><button type="button" disabled={working} onclick={playlist}>{t('show')}</button></div>
      {/if}
    {/if}
    {#if one && !entries && kind !== 'torrent'}<label><span>{t('fileName')}</span><input bind:value={name} placeholder={info?.name || t('automatic')} spellcheck="false" /></label>{/if}
    <label><span>{t('saveTo')}</span><span class="path clip dim" title={dir || app.settings.dir}>{dir || (app.settings.categorize ? t('auto', app.settings.dir) : app.settings.dir)}</span><button type="button" onclick={pick}>{t('choose')}</button></label>
    {#if one && kind === 'http' && more}<label><span>{t('sha')}</span><input bind:value={sha} spellcheck="false" maxlength="64" /></label>{/if}
  </div>

  <div class="foot">
    {#if one && kind === 'http' && !more}<button type="button" class="link" onclick={() => (more = true)}>{t('more')}</button>{/if}
    <span class="gap"></span>
    <button type="button" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button type="button" disabled={!links.length || !!bad || busy} onclick={() => submit(true)}>{t('later')}</button>
    <button class="primary" disabled={!links.length || !!bad || busy}>{t('download')}</button>
  </div>
</Dialog>

<style>
  textarea { resize: none; padding: 8px 10px; }
  .info { display: flex; gap: 10px; min-height: 18px; min-width: 0; font-size: 12px; }
  .nowrap { white-space: nowrap; }
  .bad { color: var(--accent); }
  .path { max-width: 220px; }
  .gap { flex: 1; }
  .link { background: none; box-shadow: none; color: var(--accent); padding-left: 0; min-width: 0 !important; }
  .files { display: grid; gap: 5px; max-height: 180px; overflow-y: auto; background: var(--group); border-radius: 9px; padding: 9px 12px; }
  .files label { display: grid; grid-template-columns: auto 1fr auto; gap: 9px; align-items: center; }
</style>
