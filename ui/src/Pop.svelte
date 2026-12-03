<script>
  // The small window in the corner: what just arrived from the browser.
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { app, boot, bytes, nameOf, onNew, run, t, theme, typeOf } from './state.svelte.js';
  import Icon from './Icon.svelte';
  import Ring from './Ring.svelte';

  const STAY = 6000;
  let ids = $state([]), over = $state(false);
  const item = $derived(app.items.findLast((i) => ids.includes(i.id)));
  const live = $derived(item && app.live[item.id]);
  const total = $derived(live?.total || item?.total || 0);
  const done = $derived(live?.done ?? item?.done ?? 0);
  const pct = $derived(total ? Math.min(100, (done / total) * 100) : 0);
  const active = $derived(item?.status === 'running' || item?.status === 'queued');
  const close = () => getCurrentWindow().close();

  onNew((more) => (ids = [...new Set([...ids, ...more])]));
  boot();
  $effect(theme);
  $effect(() => {
    // Every arrival starts the wait again; the pointer holds it.
    void ids.length;
    if (over) return;
    const timer = setTimeout(close, STAY);
    return () => clearTimeout(timer);
  });

  function open() {
    run('show_main');
    close();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions: resting the pointer only keeps the window open -->
<div class="pop" onpointerenter={() => (over = true)} onpointerleave={() => (over = false)}>
  <div class="top">
    <b>{ids.length > 1 ? t('popMany', ids.length) : t('popNew')}</b>
    <button class="icon" title={t('close')} aria-label={t('close')} onclick={close}><Icon name="x" size={13} /></button>
  </div>
  {#if item}
    <div class="row">
      <Ring icon={typeOf(item)} {pct} state={item.status} unknown={item.status === 'running' && !total} label={nameOf(item)} />
      <div class="body">
        <span class="name clip" title={nameOf(item)}>{nameOf(item)}</span>
        <span class="dim clip">
          {#if item.status === 'running' && live}{total ? `${pct.toFixed(0)}% · ${bytes(done)} / ${bytes(total)}` : bytes(done)} · {bytes(Math.max(0, live.speed))}/s
          {:else}{t(item.status)}{total ? ` · ${bytes(total)}` : ''}{/if}
        </span>
      </div>
    </div>
    <div class="foot">
      {#if item.status !== 'done'}<button onclick={() => (active ? run('pause', { ids: [item.id] }) : run('resume', { ids: [item.id], restart: false }))}>{t(active ? 'pause' : 'resume')}</button>
      {:else}<button onclick={() => run('open_item', { id: item.id, reveal: true })}>{t('folder')}</button>{/if}
      <button class="primary" onclick={open}>{t('popOpen')}</button>
    </div>
  {/if}
</div>

<style>
  .pop { height: 100%; display: flex; flex-direction: column; gap: 10px; padding: 10px 12px 12px 16px; border: 1px solid var(--line); }
  .top { display: flex; align-items: center; }
  .top b { flex: 1; font-size: 12px; font-weight: 600; color: var(--accent); }
  .top .icon { width: 26px; height: 24px; }
  .row { display: flex; align-items: center; gap: 13px; min-width: 0; }
  .body { display: grid; gap: 1px; min-width: 0; }
  .name { font-weight: 550; font-size: 13.5px; }
  .body .dim { font-size: 12px; }
  .foot { margin-top: auto; }
</style>
