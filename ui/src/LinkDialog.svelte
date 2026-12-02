<script>
  import { app, call, isLink, t } from './state.svelte.js';
  import Dialog from './Dialog.svelte';
  let { item } = $props();
  let url = $state('');
  const submit = () =>
    call('set_url', { id: item.id, url }).then(
      () => (app.dialog = null),
      () => {},
    );
</script>

<Dialog title={t('newLinkTitle')} onsubmit={submit}>
  <!-- svelte-ignore a11y_autofocus -->
  <input bind:value={url} autofocus placeholder="https://" spellcheck="false" aria-label={t('newLinkTitle')} />
  <span class="dim">{t('newLinkHint')}</span>
  <div class="foot">
    <button type="button" onclick={() => (app.dialog = null)}>{t('cancel')}</button>
    <button class="primary" disabled={!isLink(url)}>{t('save')}</button>
  </div>
</Dialog>
