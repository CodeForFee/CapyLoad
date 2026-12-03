<script>
  // Quiet until there is something to install; then one pill in the title bar.
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { slide } from 'svelte/transition';
  import { app, run, t, toast } from './state.svelte.js';
  import { ms } from './motion.js';
  let pct = $state(-1);

  $effect(() => {
    // Being offline is not worth a message.
    const look = () => invoke('update_check').then((u) => (app.update = u), () => {});
    const first = setTimeout(look, 4000), again = setInterval(look, 6 * 3600e3);
    const un = listen('update', ({ payload: [got, total] }) => (pct = total ? Math.floor((got / total) * 100) : 0));
    const found = listen('update-found', ({ payload }) => (app.update = payload));
    return () => {
      found.then((f) => f());
      clearTimeout(first);
      clearInterval(again);
      un.then((f) => f());
    };
  });

  async function go() {
    if (pct >= 0) return;
    pct = 0;
    try {
      await invoke('update_download');
      pct = 100;
      await invoke('update_install');
    } catch (e) {
      toast(t('uFailed', String(e)));
      pct = -1;
    }
  }
</script>

{#if app.update}
  <span class="wrap" transition:slide={{ axis: 'x', duration: ms(280) }}>
    <button class="pill" class:busy={pct >= 0} title={app.update.notes || t('uTo', app.update.version)} onclick={go} style:--p="{Math.max(0, pct)}%">
      {pct < 0 ? t('uTo', app.update.version) : pct < 100 ? t('uLoading', pct) : t('uInstalling')}
    </button>
  </span>
{/if}

<style>
  .wrap { display: inline-flex; margin-right: 8px; }
  .pill { border-radius: 15px; padding: 5px 14px; color: var(--bg); background: var(--accent); font-weight: 550; font-size: 12.5px; }
  .pill:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 88%, var(--text)); }
  .pill.busy { color: var(--text); background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 38%, transparent) var(--p), var(--press) 0); }
</style>
