<script>
  import { listen } from '@tauri-apps/api/event';
  import { app, bytes, call, run, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let list = $state([]), now = $state(null), busy = $state(false);
  const missing = $derived(list.filter((x) => !x.installed));

  call('tools_status').then((l) => (list = l), () => {});
  $effect(() => {
    const un = listen('tool', ({ payload: [name, got, total] }) => (now = { name, got, total }));
    return () => un.then((f) => f());
  });

  async function install(names) {
    if (!names.length || busy) return;
    busy = true;
    const ok = await call('tools_install', { names }).then(() => true, () => false);
    busy = false;
    now = null;
    list = await call('tools_status').catch(() => list);
    if (!ok) return;
    const waiting = app.items.filter((i) => i.need).map((i) => i.id);
    if (waiting.length) run('resume', { ids: waiting, restart: false });
    if (!list.some((x) => !x.installed)) app.dialog = null;
  }
</script>

<Dialog title={t('tools')} onsubmit={() => install(missing.map((x) => x.name))}>
  <div class="dim">{t('toolsHint')}</div>
  {#each list as x}
    <div class="tool">
      <b>{x.name}</b>
      <span class="dim clip">{x.source}</span>
      {#if x.installed}
        <span class="ok">{t('installed')}</span>
        <button type="button" disabled={busy} onclick={() => install([x.name])}>{t('update')}</button>
      {:else}
        <span class="num">~{x.approx_mb} MB</span>
        <button type="button" disabled={busy} onclick={() => install([x.name])}>{t('install')}</button>
      {/if}
    </div>
  {/each}
  {#if now}<div class="num" aria-live="polite">{now.name}: {bytes(now.got)}{now.total ? ` / ${bytes(now.total)}` : ''}</div>{/if}
  <div class="foot">
    <button type="button" class="ghost" onclick={() => (app.dialog = null)}>{t('close')}</button>
    <button class="primary" disabled={busy || !missing.length}>{t('installAll')}</button>
  </div>
</Dialog>

<style>
  .tool { display: grid; grid-template-columns: 70px 1fr auto auto; gap: 12px; align-items: center; }
  .ok { color: var(--ok); }
</style>
