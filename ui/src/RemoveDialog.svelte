<script>
  import { app, run, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let { items } = $props();
  let file = $state(false);
  function submit() {
    run('remove', { ids: items.map((i) => i.id), deleteFile: file });
    app.dialog = null;
  }
</script>

<Dialog title={t('removeTitle', items.length)} onsubmit={submit}>
  {#if items.some((i) => i.status !== 'done')}<div class="dim">{t('removeBody')}</div>{/if}
  {#if items.some((i) => i.status === 'done')}<label class="row"><input type="checkbox" bind:checked={file} />{t('removeFile')}</label>{/if}
  <div class="foot">
    <button type="button" class="ghost" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary">{t('remove')}</button>
  </div>
</Dialog>
