<script>
  // The small window in the corner: what just arrived from the browser.
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { Tween } from 'svelte/motion';
  import { linear } from 'svelte/easing';
  import { app, boot, bytes, duration, nameOf, onNew, run, t, theme, typeOf } from './state.svelte.js';
  import { ms } from './motion.js';
  import Icon from './Icon.svelte';

  const STAY = 6000;
  let ids = $state([]), over = $state(false);
  const item = $derived(app.items.findLast((i) => ids.includes(i.id)));
  const live = $derived(item && app.live[item.id]);
  const total = $derived(live?.total || item?.total || 0);
  const done = $derived(live?.done ?? item?.done ?? 0);
  const pct = $derived(item?.status === 'done' ? 100 : total ? Math.min(100, (done / total) * 100) : 0);
  const active = $derived(item?.status === 'running' || item?.status === 'queued');
  const speed = Tween.of(() => live?.speed ?? 0, { duration: ms(250), easing: linear });
  const ext = $derived(item ? (nameOf(item).match(/\.(\w{1,5})$/)?.[1] ?? '').toUpperCase() : '');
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
    <span class="tag"><Icon name="down" size={12} />{ids.length > 1 ? t('popMany', ids.length) : t('popNew')}</span>
    <button class="icon x" title={t('close')} aria-label={t('close')} onclick={close}><Icon name="x" size={12} /></button>
  </div>
  {#if item}
    <div class="file">
      <span class="tile"><Icon name={typeOf(item)} size={20} /></span>
      <div class="text">
        <b class="clip" title={nameOf(item)}>{nameOf(item)}</b>
        <span class="dim">{total ? bytes(total) : t('unknownSize')}{ext ? ` · ${ext}` : ''}</span>
      </div>
    </div>
    <div class="bar" class:wait={item.status === 'running' && !total} class:end={item.status === 'done'} role="progressbar" aria-label={nameOf(item)} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(pct)}>
      <i style:width="{pct}%"></i>
    </div>
    <div class="act">
      <span class="stat dim clip">
        {#if item.status === 'running' && live}{total ? `${pct.toFixed(0)}% · ` : ''}{bytes(Math.max(0, speed.current))}/s{total && live.speed > 1 ? ` · ${t('left', duration((total - done) / live.speed))}` : ''}
        {:else}{t(item.status)}{/if}
      </span>
      {#if item.status === 'done'}<button class="icon soft" title={t('folder')} aria-label={t('folder')} onclick={() => run('open_item', { id: item.id, reveal: true })}><Icon name="folder" /></button>
      {:else}<button class="icon soft" title={t(active ? 'pause' : 'resume')} aria-label={t(active ? 'pause' : 'resume')} onclick={() => (active ? run('pause', { ids: [item.id] }) : run('resume', { ids: [item.id], restart: false }))}><Icon name={active ? 'pause' : 'play'} /></button>{/if}
      <button class="primary" onclick={open}>{t('popOpen')}</button>
    </div>
  {/if}
</div>

<style>
  /* Windows draws the edge and the shadow of this window; the page only fills it. */
  .pop { height: 100%; display: flex; flex-direction: column; gap: 10px; padding: 10px 12px 12px 16px; background: var(--bg); animation: rise 0.28s cubic-bezier(0.2, 0.9, 0.3, 1); }
  @keyframes rise { from { opacity: 0; translate: 0 10px; } }
  .top { display: flex; align-items: center; margin-bottom: -2px; }
  .tag { flex: 1; display: inline-flex; align-items: center; gap: 6px; font-size: 11.5px; font-weight: 600; color: var(--accent); }
  .x { width: 24px; height: 24px; border-radius: 7px; }
  .file { display: flex; align-items: center; gap: 12px; min-width: 0; }
  .tile { width: 40px; height: 40px; flex: none; display: grid; place-items: center; border-radius: 11px; background: var(--press); color: var(--text); }
  .text { display: grid; gap: 1px; min-width: 0; }
  .text b { font-weight: 600; font-size: 13.5px; }
  .text .dim { font-size: 12px; }
  .bar { height: 4px; border-radius: 2px; background: var(--track); overflow: hidden; }
  .bar i { display: block; height: 100%; min-width: 4px; border-radius: 2px; background: var(--accent); transition: width 0.3s linear; }
  .bar.end i { background: var(--text); }
  .bar.wait i { width: 30% !important; animation: slide 1.1s ease-in-out infinite; }
  @keyframes slide { from { translate: -100%; } to { translate: 340%; } }
  .act { margin-top: auto; display: flex; align-items: center; gap: 8px; min-width: 0; }
  .stat { flex: 1; font-size: 12px; font-variant-numeric: tabular-nums; }
  .act .primary { padding: 6px 13px; border-radius: 9px; font-size: 12.5px; }
  .act .soft { width: 30px; height: 30px; border-radius: 9px; background: var(--press); color: var(--text); }
</style>
