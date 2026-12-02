<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { untrack } from 'svelte';
  import { app, bytes, call, expand, isLink, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let { text: initial } = $props();

  let text = $state(untrack(() => initial));
  let name = $state(''), dir = $state(''), sha = $state(''), info = $state(null), error = $state(''), busy = $state(false);
  let asVideo = $state(false), format = $state(''), subs = $state(false), off = $state({}), entries = $state(null), working = $state(false);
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
  <label>
    <!-- svelte-ignore a11y_autofocus -->
    <textarea rows={Math.min(8, Math.max(3, text.split('\n').length))} bind:value={text} autofocus spellcheck="false" placeholder="https://  magnet:  ftp://  sftp://" aria-label={t('addTitle')}
      onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); submit(); } }}></textarea>
    <span class="dim">{t('addHint')}</span>
  </label>

  <div class="info" aria-live="polite">
    {#if bad}<span class="bad clip">{t('badLink', bad)}</span>
    {:else if links.length > 1}{t('linksN', links.length)}
    {:else if error}<span class="bad">{error}</span>
    {:else if info}
      {#if info.name}<b class="clip">{info.name}</b>{/if}
      <span class="nowrap">{t('kind_' + kind)}</span>
      {#if kind === 'http' || kind === 'torrent' || kind === 'ftp' || kind === 'sftp'}
        <span class="nowrap">{info.total == null ? t('unknownSize') : bytes(info.total)}</span><span class="dim clip">{t(info.ranges ? 'resumable' : 'single')}</span>
      {/if}
    {:else if one}<span class="dim">{t('probing')}</span>{/if}
  </div>

  {#if info?.html && one}
    <div class="acts">
      <label class="row"><input type="checkbox" bind:checked={asVideo} />{t('asVideo')}</label>
      <button type="button" disabled={working} onclick={scan}>{t('scan')}</button>
    </div>
  {/if}
  {#if media}
    <div class="acts">
      <select bind:value={format} aria-label={t('quality')}>
        <option value="">{t('best')}</option>
        {#each ['2160', '1440', '1080', '720', '480', '360'] as h}<option value={h}>≤ {h}p</option>{/each}
        <option value="audio">{t('audioOnly')}</option>
      </select>
      {#if kind === 'site'}
        <label class="row"><input type="checkbox" bind:checked={subs} />{t('subs')}</label>
        <button type="button" disabled={working} onclick={playlist}>{t('playlist')}</button>
      {/if}
    </div>
  {/if}
  {#if entries}
    <div class="files">
      {#each entries as e, i}<label class="row"><input type="checkbox" checked={!off[i]} onchange={() => (off[i] = !off[i])} /><span class="clip">{e.title}</span></label>{/each}
    </div>
  {:else if info?.files?.length > 1}
    <div class="files">
      {#each info.files as f}<label class="row"><input type="checkbox" checked={!off[f.index]} onchange={() => (off[f.index] = !off[f.index])} /><span class="clip">{f.name}</span><span class="num dim">{bytes(f.size)}</span></label>{/each}
    </div>
  {/if}

  {#if one && !entries && kind !== 'torrent'}<label>{t('fileName')}<input bind:value={name} placeholder={info?.name ?? ''} spellcheck="false" /></label>{/if}
  <label>{t('saveTo')}
    <span class="with">
      <input bind:value={dir} placeholder={app.settings.categorize ? t('auto', app.settings.dir) : app.settings.dir} spellcheck="false" />
      <button type="button" onclick={pick}>{t('choose')}</button>
    </span>
  </label>
  {#if one && kind === 'http'}<label>{t('sha')}<input bind:value={sha} spellcheck="false" maxlength="64" /></label>{/if}

  <div class="foot">
    <button type="button" class="ghost" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button type="button" disabled={!links.length || !!bad || busy} onclick={() => submit(true)}>{t('later')}</button>
    <button class="primary" disabled={!links.length || !!bad || busy}>{t('download')}</button>
  </div>
</Dialog>

<style>
  textarea { resize: none; font-family: var(--num); }
  .info { display: flex; gap: 14px; min-height: 19px; min-width: 0; }
  .nowrap { white-space: nowrap; }
  .bad { color: var(--bad); }
  .acts { display: flex; gap: 14px; align-items: center; }
  .acts select { width: auto; }
  .files { display: grid; gap: 4px; max-height: 190px; overflow-y: auto; border: 1px solid var(--line); border-radius: 7px; padding: 8px 10px; }
  .files label.row { grid-template-columns: auto 1fr auto; }
</style>
