<script>
  import { app, bytes, duration, nameOf, t, typeOf } from './state.svelte.js';
  import SegMap from './SegMap.svelte';
  let { item, live, selected, onselect, onactivate, ontoggle } = $props();

  const total = $derived(live?.total || item.total);
  const done = $derived(live?.done ?? item.done);
  const pct = $derived(total ? Math.min(100, (done / total) * 100) : 0);
  const active = $derived(item.status === 'running' || item.status === 'queued');
</script>

<!-- svelte-ignore a11y_click_events_have_key_events: arrow keys, Enter and Space are handled by the list -->
<div id="row-{item.id}" class="row {item.status}" class:selected role="option" aria-selected={selected} tabindex="-1" onclick={onselect} ondblclick={onactivate}>
  <button class="ghost go" title={t(active ? 'pause' : item.status === 'done' ? 'open' : 'resume')} aria-label={t(active ? 'pause' : item.status === 'done' ? 'open' : 'resume')} disabled={item.changed}
    onclick={(e) => { e.stopPropagation(); item.status === 'done' ? onactivate() : ontoggle(); }} ondblclick={(e) => e.stopPropagation()}>
    <svg viewBox="0 0 16 16" width="16" height="16" fill="currentColor" aria-hidden="true">
      {#if active}<path d="M4 3h3v10H4zm5 0h3v10H9z" />
      {:else if item.status === 'done'}<path d="M6.3 12.2 2.4 8.3l1.3-1.3 2.6 2.6 6-6L13.6 5z" />
      {:else}<path d="M4.5 2.5v11l9-5.5z" />{/if}
    </svg>
  </button>
  <div class="body">
    <div class="top">
      <span class="name clip" title={nameOf(item)}>{nameOf(item)}</span>
      <span class="num">{item.status === 'done' ? bytes(item.total) : total ? `${bytes(done)} / ${bytes(total)}` : bytes(done)}</span>
    </div>
    {#if item.status !== 'done'}<SegMap {total} {done} active={live?.active} running={item.status === 'running'} />{/if}
    <div class="sub dim">
      {#if item.status === 'running' && live}
        <span class="speed num">{bytes(live.speed)}/s</span>
        {#if total}<span>{pct.toFixed(1)}%</span><span>{t('left', duration((total - done) / live.speed))}</span>{/if}
        <span>{t('conns', live.conns)}</span>
      {:else if item.status === 'error'}
        <span class="err clip">{item.changed ? t('changedMsg') : item.need ? t('needTool', item.need) : item.error}</span>
      {:else}
        <span>{t(item.status)}</span>
        {#if item.status === 'done'}<span>{new Date(item.finished * 1000).toLocaleString(app.settings.lang)}</span><span>{t(typeOf(item))}</span>
        {:else if total}<span>{pct.toFixed(1)}%</span>{/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .row { display: grid; grid-template-columns: 40px 1fr; align-items: center; padding: 9px 16px 9px 8px; border-bottom: 1px solid color-mix(in srgb, var(--line) 55%, transparent); content-visibility: auto; contain-intrinsic-size: auto 66px; outline: none; }
  .row:hover { background: color-mix(in srgb, var(--panel) 60%, transparent); }
  .selected, .selected:hover { background: var(--panel); box-shadow: inset 3px 0 var(--yuzu); }
  .go { padding: 7px; display: grid; place-items: center; color: var(--dim); justify-self: center; }
  .running .go { color: var(--yuzu); }
  .done .go { color: var(--ok); }
  .error .go { color: var(--bad); }
  .body { min-width: 0; display: grid; gap: 5px; }
  .top { display: flex; gap: 16px; justify-content: space-between; }
  .top .num { white-space: nowrap; }
  .name { font-weight: 550; }
  .sub { display: flex; gap: 16px; font-size: 12px; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .speed { color: var(--text); min-width: 74px; }
  .err { color: var(--bad); }
</style>
