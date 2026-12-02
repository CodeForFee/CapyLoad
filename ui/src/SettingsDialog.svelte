<script>
  import { open } from '@tauri-apps/plugin-dialog';
  import { app, saveSettings, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let s = $state({ ...app.settings });
  let mb = $state(app.settings.limit / 1048576);

  async function pick() {
    const d = await open({ directory: true, defaultPath: s.dir });
    if (d) s.dir = d;
  }
  async function submit() {
    const ok = await saveSettings({ ...s, limit: Math.max(0, Math.round((mb || 0) * 1048576)), maxParallel: s.maxParallel || 4, maxConns: s.maxConns || 128 }).then(() => true, () => false);
    if (ok) app.dialog = null;
  }
</script>

<Dialog title={t('settings')} onsubmit={submit}>
  <label>{t('sDir')}<span class="with"><input bind:value={s.dir} required spellcheck="false" /><button type="button" onclick={pick}>{t('choose')}</button></span></label>
  <label class="row"><input type="checkbox" bind:checked={s.categorize} />{t('sCat')}</label>
  <label class="row"><input type="checkbox" bind:checked={s.notify} />{t('sNotify')}</label>
  <div class="two">
    <label>{t('sPar')}<input type="number" min="1" max="64" bind:value={s.maxParallel} /></label>
    <label>{t('sConn')}<input type="number" min="1" max="256" bind:value={s.maxConns} title={t('sConnHint')} /></label>
    <label>{t('sLimit')}<input type="number" min="0" step="0.1" bind:value={mb} title={t('sLimitHint')} /></label>
    <label>{t('sProxy')}<input bind:value={s.proxy} placeholder="socks5://127.0.0.1:1080" title={t('sProxyHint')} spellcheck="false" /></label>
    <label>{t('sLang')}<select bind:value={s.lang}><option value="vi">Tiếng Việt</option><option value="en">English</option></select></label>
    <label>{t('sTheme')}<select bind:value={s.theme}>{#each ['system', 'dark', 'light'] as th}<option value={th}>{t(th)}</option>{/each}</select></label>
  </div>
  <div class="dim">{t('sConnHint')} {t('sLimitHint')}</div>
  <div class="foot">
    <button type="button" class="ghost" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary">{t('save')}</button>
  </div>
</Dialog>

<style>
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
</style>
