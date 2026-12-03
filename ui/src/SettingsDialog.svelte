<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { slide } from 'svelte/transition';
  import { app, run, saveSettings, t } from './state.svelte.js';
  import { ms } from './motion.js';
  import Dialog from './Dialog.svelte';
  let s = $state({ ...app.settings });
  let limited = $state(app.settings.limit > 0);
  let mb = $state(app.settings.limit / 1048576 || 5);
  let slowTcp = $state('');
  invoke('net_check').then((l) => (slowTcp = l ?? ''), () => {});

  // The app looks after these. Whoever changed one keeps it, and sees it here until it goes back to automatic.
  const AUTO = { maxParallel: 0, maxConns: 128, seedRatio: 1, doh: false, localAddrs: '' };
  const changed = Object.keys(AUTO).filter((k) => app.settings[k] !== AUTO[k]);
  let own = $state(changed);
  function automatic() {
    Object.assign(s, AUTO);
    own = [];
  }

  let checking = $state(false), status = $state('');
  async function check() {
    checking = true;
    status = '';
    await invoke('update_check').then(
      (u) => {
        app.update = u;
        status = u ? t('uTo', u.version) : t('uNone');
      },
      () => (status = t('uOffline')),
    );
    checking = false;
  }

  async function pick() {
    const d = await open({ directory: true, defaultPath: s.dir });
    if (d) s.dir = d;
  }
  async function submit() {
    const ok = await saveSettings({
      ...s,
      limit: limited ? Math.max(0, Math.round((mb || 0) * 1048576)) : 0,
      maxParallel: s.maxParallel || 0,
      maxConns: s.maxConns || 128,
      seedRatio: Math.max(0, s.seedRatio ?? 1),
    }).then(() => true, () => false);
    if (ok) app.dialog = null;
  }
</script>

<Dialog title={t('settings')} onsubmit={submit}>
  {#if slowTcp}
    <div class="warn" role="alert" title={t('sTcpHint', slowTcp)}><span>{t('sTcp')}</span><button type="button" onclick={() => run('net_fix')}>{t('sTcpFix')}</button></div>
  {/if}
  <div class="group">
    <div><span>{t('sDir')}</span><span class="path clip dim" title={s.dir}>{s.dir}</span><button type="button" onclick={pick}>{t('choose')}</button></div>
    <label><span>{t('sCat')}</span><input class="switch" type="checkbox" bind:checked={s.categorize} /></label>
  </div>
  <div class="group">
    <label><span>{t('sNew')}</span><select bind:value={s.onNew}>{#each ['both', 'pop', 'open', 'none'] as k}<option value={k}>{t('new_' + k)}</option>{/each}</select></label>
    <label><span>{t('sNotify')}</span><input class="switch" type="checkbox" bind:checked={s.notify} /></label>
    <label><span>{t('sClip')}</span><input class="switch" type="checkbox" bind:checked={s.clipboard} /></label>
    <label><span>{t('sAuto')}</span><input class="switch" type="checkbox" bind:checked={s.autostart} /></label>
  </div>
  <div class="group">
    <label><span>{t('sLang')}</span><select bind:value={s.lang}><option value="vi">Tiếng Việt</option><option value="en">English</option></select></label>
    <label><span>{t('sTheme')}</span><select bind:value={s.theme}>{#each ['system', 'light', 'dark'] as th}<option value={th}>{t(th)}</option>{/each}</select></label>
  </div>
  <div class="group">
    <div><span>{t('sExt')}</span><button type="button" title={t('sExtHint')} onclick={() => run('open_extension')}>{t('sExtOpen')}</button></div>
    <div><span>CapyLoad {app.version}</span><span class="dim">{status}</span><button type="button" disabled={checking} onclick={check}>{t('uCheck')}</button></div>
  </div>

  <details>
    <summary>{t('sMore')}<span class="dim">{t('sMoreHint')}</span></summary>
    <div class="group">
      <label><span>{t('sLimit')}</span><input class="switch" type="checkbox" bind:checked={limited} /></label>
      {#if limited}<label transition:slide={{ duration: ms(180) }}><span class="dim">{t('sLimitAt')}</span><input type="number" min="0.1" step="0.1" bind:value={mb} /></label>{/if}
      <label><span>{t('sSched')}</span><input class="switch" type="checkbox" bind:checked={s.schedule} /></label>
      {#if s.schedule}
        <div class="times" transition:slide={{ duration: ms(180) }}><span class="dim">{t('sFrom')}</span><input type="time" aria-label={t('sFrom')} bind:value={s.startAt} /><span class="dim">{t('sTo')}</span><input type="time" aria-label={t('sTo')} bind:value={s.stopAt} /></div>
      {/if}
      <label><span>{t('sDone')}</span><select bind:value={s.whenDone}><option value="">{t('doNothing')}</option><option value="sleep">{t('sleep')}</option><option value="shutdown">{t('shutdown')}</option></select></label>
      <label><span>{t('sProxy')}</span><input bind:value={s.proxy} placeholder={t('sProxyAuto')} title={t('sProxyHint')} spellcheck="false" /></label>
    </div>
    {#if own.length}
      <div class="group own">
        <div><span class="dim">{t('sOwn')}</span><button type="button" onclick={automatic}>{t('sBack')}</button></div>
        {#if own.includes('maxParallel')}<label><span>{t('sPar')}</span><input type="number" min="0" max="64" bind:value={s.maxParallel} title={t('sParHint')} /></label>{/if}
        {#if own.includes('maxConns')}<label><span>{t('sConn')}</span><input type="number" min="1" max="256" bind:value={s.maxConns} /></label>{/if}
        {#if own.includes('seedRatio')}<label><span>{t('sSeed')}</span><input type="number" min="0" step="0.1" bind:value={s.seedRatio} /></label>{/if}
        {#if own.includes('doh')}<label><span>{t('sDoh')}</span><input class="switch" type="checkbox" bind:checked={s.doh} /></label>{/if}
        {#if own.includes('localAddrs')}<label><span>{t('sNics')}</span><input bind:value={s.localAddrs} spellcheck="false" /></label>{/if}
      </div>
    {/if}
  </details>

  <div class="foot">
    <button type="button" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary">{t('save')}</button>
  </div>
</Dialog>

<style>
  .path { max-width: 190px; }
  .warn { display: grid; grid-template-columns: 1fr auto; gap: 12px; align-items: center; color: var(--accent); }
  summary { list-style: none; display: flex; align-items: center; gap: 9px; padding: 6px 4px; border-radius: 9px; font-weight: 550; }
  summary::-webkit-details-marker { display: none; }
  summary::before { content: ''; width: 6px; height: 6px; margin: 0 4px 0 2px; border: solid var(--dim); border-width: 0 1.5px 1.5px 0; rotate: -45deg; transition: rotate 0.2s; }
  details[open] summary::before { rotate: 45deg; }
  summary:hover { background: var(--hover); }
  summary .dim { font-weight: 400; font-size: 12px; }
  details .group { margin-top: 10px; }
  .times input:not([type='checkbox']) { width: 104px; }
  .times > span:first-child { flex: 1; }
</style>
