<script>
  import { untrack } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { app, bytes, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let { item } = $props();
  let list = $state(null), error = $state('');
  invoke('zip_list', { id: untrack(() => item.id) }).then((l) => (list = l), (e) => (error = String(e)));
</script>

<Dialog title={t('zip')} onsubmit={() => (app.dialog = null)}>
  {#if error}<div class="bad">{error}</div>
  {:else if !list}<div class="dim">{t('probing')}</div>
  {:else}
    <div class="files">
      {#each list as f}<div><span class="clip" title={f.name}>{f.name}</span><span class="num dim">{bytes(f.size)}</span></div>{/each}
    </div>
  {/if}
  <div class="foot"><button class="primary">{t('close')}</button></div>
</Dialog>

<style>
  .files { max-height: 50vh; overflow-y: auto; display: grid; gap: 3px; }
  .files div { display: grid; grid-template-columns: 1fr auto; gap: 14px; content-visibility: auto; contain-intrinsic-size: auto 19px; }
  .bad { color: var(--bad); }
</style>
