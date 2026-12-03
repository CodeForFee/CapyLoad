<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { app, run, saveSettings, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let s = $state({ ...app.settings });
  let mb = $state(app.settings.limit / 1048576);
  const TABS = ['general', 'net', 'sTime'];
  let tab = $state(0);
  let slowTcp = $state('');
  invoke('net_check').then((l) => (slowTcp = l ?? ''), () => {});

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
    <i class="pill" style:transform="translateX({tab * 100}%)"></i>
    {#each TABS as k, n}<button type="button" role="tab" aria-selected={tab === n} onclick={() => (tab = n)}>{t(k)}</button>{/each}
  </div>

  <!-- All three stay in place side by side, so the window is as tall as the tallest and never moves. -->
  <div class="view">
    <div class="track" style:transform="translateX({tab * -100}%)">
      <div class="pane" class:off={tab !== 0} role="tabpanel" inert={tab !== 0}>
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
      <div class="group">
        <div><span>{t('sExt')}</span><button type="button" title={t('sExtHint')} onclick={() => run('open_extension')}>{t('sExtOpen')}</button></div>
        <div><span>CapyLoad {app.version}</span><span class="dim">{status}</span><button type="button" disabled={checking} onclick={check}>{t('uCheck')}</button></div>
      </div>
      </div>
      <div class="pane" class:off={tab !== 1} role="tabpanel" inert={tab !== 1}>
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
      </div>
      <div class="pane" class:off={tab !== 2} role="tabpanel" inert={tab !== 2}>
      <div class="group">
        <label><span>{t('sSched')}</span><input class="switch" type="checkbox" bind:checked={s.schedule} /></label>
        <label><span>{t('sFrom')}</span><input type="time" bind:value={s.startAt} disabled={!s.schedule} /></label>
        <label><span>{t('sTo')}</span><input type="time" bind:value={s.stopAt} disabled={!s.schedule} /></label>
      </div>
      <div class="group">
        <label><span>{t('sDone')}</span><select bind:value={s.whenDone}><option value="">{t('doNothing')}</option><option value="sleep">{t('sleep')}</option><option value="shutdown">{t('shutdown')}</option></select></label>
      </div>
      </div>
    </div>
  </div>

  <div class="foot">
    <button type="button" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary">{t('save')}</button>
  </div>
</Dialog>

<style>
  .tabs { position: relative; display: grid; grid-template-columns: repeat(3, 1fr); background: var(--group); border-radius: 12px; padding: 3px; }
  .tabs button { position: relative; background: none; color: var(--dim); transition: color 0.25s; }
  .tabs button:hover, .tabs button[aria-selected='true'] { color: var(--text); background: none; }
  .tabs button:active { scale: 1; }
  .pill { position: absolute; inset: 3px auto 3px 3px; width: calc((100% - 6px) / 3); border-radius: 9px; background: var(--raise); box-shadow: 0 1px 4px rgb(0 0 0 / 0.16); transition: transform 0.36s cubic-bezier(0.3, 1.15, 0.4, 1); }
  .view { overflow: hidden; margin: 0 -24px; }
  .track { display: grid; grid-template-columns: repeat(3, 100%); transition: transform 0.4s cubic-bezier(0.32, 0.9, 0.3, 1); }
  .pane { display: grid; gap: 12px; align-content: start; padding: 0 24px; min-width: 0; transition: opacity 0.3s; }
  .off { opacity: 0; }
  .path { max-width: 190px; }
  .note { font-size: 11.5px; }
  .warn { display: grid; grid-template-columns: 1fr auto; gap: 12px; align-items: center; color: var(--accent); }
</style>
