<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { untrack } from 'svelte';
  import { app, bytes, call, expand, isLink, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let { text: initial } = $props();

  let text = $state(untrack(() => initial));
  let name = $state(''), dir = $state(''), sha = $state(''), info = $state(null), error = $state(''), busy = $state(false);
  const links = $derived(expand(text));
  const bad = $derived(links.find((l) => !isLink(l)));
  const one = $derived(links.length === 1 && !bad ? links[0] : '');

  // Look the link up once typing stops; a newer link wins over a slow older answer.
  $effect(() => {
    const url = one;
    info = null;
    error = '';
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
  async function submit(paused = false) {
    if (!links.length || bad || busy) return;
    busy = true;
    try {
      for (const url of links) {
        await call('add', { req: { url, paused, dir: dir || null, name: one ? name.trim() || null : null, sha256: one ? sha.trim() || null : null } });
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
    <textarea rows={Math.min(8, Math.max(3, text.split('\n').length))} bind:value={text} autofocus spellcheck="false" placeholder="https://" aria-label={t('addTitle')}
      onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); submit(); } }}></textarea>
    <span class="dim">{t('addHint')}</span>
  </label>

  <div class="info" aria-live="polite">
    {#if bad}<span class="bad clip">{t('badLink', bad)}</span>
    {:else if links.length > 1}{t('linksN', links.length)}
    {:else if error}<span class="bad">{error}</span>
    {:else if info}<b class="clip">{info.name}</b><span>{info.total == null ? t('unknownSize') : bytes(info.total)}</span><span class="dim">{t(info.ranges ? 'resumable' : 'single')}</span>
    {:else if one}<span class="dim">{t('probing')}</span>{/if}
  </div>

  {#if one}<label>{t('fileName')}<input bind:value={name} placeholder={info?.name ?? ''} spellcheck="false" /></label>{/if}
  <label>{t('saveTo')}
    <span class="with">
      <input bind:value={dir} placeholder={app.settings.categorize ? t('auto', app.settings.dir) : app.settings.dir} spellcheck="false" />
      <button type="button" onclick={pick}>{t('choose')}</button>
    </span>
  </label>
  {#if one}<label>{t('sha')}<input bind:value={sha} spellcheck="false" maxlength="64" /></label>{/if}

  <div class="foot">
    <button type="button" class="ghost" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button type="button" disabled={!links.length || !!bad || busy} onclick={() => submit(true)}>{t('later')}</button>
    <button class="primary" disabled={!links.length || !!bad || busy}>{t('download')}</button>
  </div>
</Dialog>

<style>
  textarea { resize: none; font-family: var(--num); }
  .info { display: flex; gap: 14px; min-height: 19px; min-width: 0; }
  .bad { color: var(--bad); }
</style>
