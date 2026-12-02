<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { app, run, saveSettings, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let s = $state({ ...app.settings });
  let mb = $state(app.settings.limit / 1048576);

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
  <label>{t('sDir')}<span class="with"><input bind:value={s.dir} required spellcheck="false" /><button type="button" onclick={pick}>{t('choose')}</button></span></label>
  <label class="row"><input type="checkbox" bind:checked={s.categorize} />{t('sCat')}</label>
  <label class="row"><input type="checkbox" bind:checked={s.notify} />{t('sNotify')}</label>
  <label class="row"><input type="checkbox" bind:checked={s.autostart} />{t('sAuto')}</label>
  <label class="row"><input type="checkbox" bind:checked={s.clipboard} />{t('sClip')}</label>

  <h3>{t('net')}</h3>
  <div class="two">
    <label>{t('sPar')}<input type="number" min="1" max="64" bind:value={s.maxParallel} /></label>
    <label>{t('sConn')}<input type="number" min="1" max="256" bind:value={s.maxConns} /></label>
    <label>{t('sLimit')}<input type="number" min="0" step="0.1" bind:value={mb} /></label>
    <label>{t('sSeed')}<input type="number" min="0" step="0.1" bind:value={s.seedRatio} /></label>
    <label>{t('sProxy')}<input bind:value={s.proxy} placeholder="socks5://127.0.0.1:1080" title={t('sProxyHint')} spellcheck="false" /></label>
    <label>{t('sNics')}<input bind:value={s.localAddrs} placeholder="192.168.1.5, 10.0.0.7" title={t('sNicsHint')} spellcheck="false" /></label>
  </div>
  <label class="row"><input type="checkbox" bind:checked={s.doh} />{t('sDoh')}</label>
  {#if slowTcp}
    <div class="warn" role="alert"><span>{t('sTcp', slowTcp)}</span><button type="button" onclick={() => run('net_fix')}>{t('sTcpFix')}</button></div>
  {/if}
  <div class="dim">{t('sConnHint')} {t('sLimitHint')}</div>

  <h3>{t('sTime')}</h3>
  <div class="sched">
    <label class="row"><input type="checkbox" bind:checked={s.schedule} />{t('sSched')}</label>
    <input type="time" bind:value={s.startAt} disabled={!s.schedule} aria-label={t('sFrom')} />
    <input type="time" bind:value={s.stopAt} disabled={!s.schedule} aria-label={t('sTo')} />
  </div>
  <label>{t('sDone')}<select bind:value={s.whenDone}><option value="">{t('doNothing')}</option><option value="sleep">{t('sleep')}</option><option value="shutdown">{t('shutdown')}</option></select></label>

  <h3>{t('general')}</h3>
  <div class="two">
    <label>{t('sLang')}<select bind:value={s.lang}><option value="vi">Tiếng Việt</option><option value="en">English</option></select></label>
    <label>{t('sTheme')}<select bind:value={s.theme}>{#each ['system', 'dark', 'light'] as th}<option value={th}>{t(th)}</option>{/each}</select></label>
  </div>
  <div class="foot">
    <button type="button" class="ghost" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary">{t('save')}</button>
  </div>
</Dialog>

<style>
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
  .sched { display: grid; grid-template-columns: 1fr 110px 110px; gap: 10px; align-items: center; }
  .warn { display: grid; grid-template-columns: 1fr auto; gap: 12px; align-items: center; color: var(--bad); }
  h3 { margin: 6px 0 -4px; font-size: 13px; font-weight: 600; color: var(--yuzu); }
</style>
