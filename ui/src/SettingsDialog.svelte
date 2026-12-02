<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { app, run, saveSettings, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let s = $state({ ...app.settings });
  let mb = $state(app.settings.limit / 1048576);
  let tab = $state('general');
  let slowTcp = $state('');
  invoke('net_check').then((l) => (slowTcp = l ?? ''), () => {});

  async function pick() {
    const d = await open({ directory: true, defaultPath: s.dir });
    if (d) s.dir = d;
  }
  async function submit() {
    const ok = await saveSettings({
      ...s,
      limit: Math.max(0, Math.round((mb || 0) * 1048576)),
      maxParallel: s.maxParallel || 4,
      maxConns: s.maxConns || 128,
      seedRatio: Math.max(0, s.seedRatio ?? 1),
    }).then(() => true, () => false);
    if (ok) app.dialog = null;
  }
</script>

<Dialog title={t('settings')} onsubmit={submit}>
  <div class="tabs" role="tablist">
    {#each ['general', 'net', 'sTime'] as k}<button type="button" role="tab" aria-selected={tab === k} onclick={() => (tab = k)}>{t(k)}</button>{/each}
  </div>

  <div class="pane" role="tabpanel">
    {#if tab === 'general'}
      <div class="group">
        <div><span>{t('sDir')}</span><span class="path clip dim" title={s.dir}>{s.dir}</span><button type="button" onclick={pick}>{t('choose')}</button></div>
        <label><span>{t('sCat')}</span><input class="switch" type="checkbox" bind:checked={s.categorize} /></label>
      </div>
      <div class="group">
        <label><span>{t('sLang')}</span><select bind:value={s.lang}><option value="vi">Tiếng Việt</option><option value="en">English</option></select></label>
        <label><span>{t('sTheme')}</span><select bind:value={s.theme}>{#each ['system', 'light', 'dark'] as th}<option value={th}>{t(th)}</option>{/each}</select></label>
      </div>
      <div class="group">
        <label><span>{t('sNotify')}</span><input class="switch" type="checkbox" bind:checked={s.notify} /></label>
        <label><span>{t('sAuto')}</span><input class="switch" type="checkbox" bind:checked={s.autostart} /></label>
        <label><span>{t('sClip')}</span><input class="switch" type="checkbox" bind:checked={s.clipboard} /></label>
      </div>
    {:else if tab === 'net'}
      {#if slowTcp}
        <div class="warn" role="alert"><span>{t('sTcp', slowTcp)}</span><button type="button" onclick={() => run('net_fix')}>{t('sTcpFix')}</button></div>
      {/if}
      <div class="group">
        <label><span>{t('sPar')}</span><input type="number" min="1" max="64" bind:value={s.maxParallel} /></label>
        <label><span>{t('sConn')}</span><input type="number" min="1" max="256" bind:value={s.maxConns} title={t('sConnHint')} /></label>
        <label><span>{t('sLimit')}</span><input type="number" min="0" step="0.1" bind:value={mb} title={t('sLimitHint')} /></label>
        <label><span>{t('sSeed')}</span><input type="number" min="0" step="0.1" bind:value={s.seedRatio} /></label>
      </div>
      <div class="group">
        <label><span>{t('sDoh')}</span><input class="switch" type="checkbox" bind:checked={s.doh} /></label>
        <label><span>{t('sProxy')}</span><input bind:value={s.proxy} placeholder="socks5://127.0.0.1:1080" title={t('sProxyHint')} spellcheck="false" /></label>
        <label><span>{t('sNics')}</span><input bind:value={s.localAddrs} placeholder="192.168.1.5, 10.0.0.7" title={t('sNicsHint')} spellcheck="false" /></label>
      </div>
      <div class="dim note">{t('sConnHint')} {t('sLimitHint')}</div>
    {:else}
      <div class="group">
        <label><span>{t('sSched')}</span><input class="switch" type="checkbox" bind:checked={s.schedule} /></label>
        <label><span>{t('sFrom')}</span><input type="time" bind:value={s.startAt} disabled={!s.schedule} /></label>
        <label><span>{t('sTo')}</span><input type="time" bind:value={s.stopAt} disabled={!s.schedule} /></label>
      </div>
      <div class="group">
        <label><span>{t('sDone')}</span><select bind:value={s.whenDone}><option value="">{t('doNothing')}</option><option value="sleep">{t('sleep')}</option><option value="shutdown">{t('shutdown')}</option></select></label>
      </div>
    {/if}
  </div>

  <div class="foot">
    <button type="button" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary">{t('save')}</button>
  </div>
</Dialog>

<style>
  .tabs { display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; gap: 2px; background: var(--group); border-radius: 12px; padding: 3px; }
  .tabs button { background: none; color: var(--dim); }
  .tabs button[aria-selected='true'] { background: var(--raise); color: var(--text); box-shadow: 0 1px 3px rgb(0 0 0 / 0.14); }
  .pane { display: grid; gap: 12px; align-content: start; min-height: 318px; }
  .path { max-width: 190px; }
  .note { font-size: 11.5px; }
  .warn { display: grid; grid-template-columns: 1fr auto; gap: 12px; align-items: center; color: var(--accent); }
</style>
