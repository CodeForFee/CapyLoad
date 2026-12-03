<script>
  import { Tween } from 'svelte/motion';
  import { linear } from 'svelte/easing';
  import { app, bytes, duration, errorOf, nameOf, t, typeOf } from './state.svelte.js';
  import { ms } from './motion.js';
  import Icon from './Icon.svelte';
  import Ring from './Ring.svelte';
  let { item, live, selected, onselect, onactivate, ontoggle, onreveal, oncontext } = $props();

  const total = $derived(live?.total || item.total);
  const done = $derived(live?.done ?? item.done);
  const pct = $derived(total ? Math.min(100, (done / total) * 100) : 0);
  const active = $derived(item.status === 'running' || item.status === 'queued');
  const action = $derived(active ? 'pause' : item.status === 'done' ? 'folder' : item.changed ? 'restart' : 'resume');
  // Numbers glide between the four updates a second instead of flickering.
  const speed = Tween.of(() => live?.speed ?? 0, { duration: ms(250), easing: linear });
  const stop = (f) => (e) => {
    e.stopPropagation();
    f();
  };
</script>

<!-- svelte-ignore a11y_click_events_have_key_events: arrow keys, Enter and Space are handled by the list -->
<div id="row-{item.id}" class="row {item.status}" class:selected role="option" aria-selected={selected} tabindex="-1" onclick={onselect} ondblclick={onactivate}
  oncontextmenu={(e) => { e.preventDefault(); oncontext(e); }}>
  <Ring icon={typeOf(item)} {pct} state={item.status} unknown={item.status === 'running' && !total} label={nameOf(item)} />
  <div class="body">
    <span class="name clip" title={nameOf(item)}>{nameOf(item)}</span>
    <span class="sub clip">
      {#if item.status === 'running' && live}
        {total ? `${pct.toFixed(0)}% · ` : ''}{bytes(done)}{total ? ` / ${bytes(total)}` : ''}{total && live.speed > 1 ? ` · ${t('left', duration((total - done) / live.speed))}` : ''}
      {:else if item.status === 'error'}<span class="err"><Icon name="warn" size={12} /> {errorOf(item)}</span>
      {:else if item.status === 'done'}{bytes(item.total)} · {new Date(item.finished * 1000).toLocaleString(app.settings.lang, { dateStyle: 'short', timeStyle: 'short' })}
      {:else}{t(item.status)}{total ? ` · ${bytes(done)} / ${bytes(total)}` : ''}{/if}
    </span>
  </div>
  {#if item.status === 'running' && live}<span class="speed">{bytes(Math.max(0, speed.current))}<small>/s</small></span>{/if}
  <button class="icon act" title={t(action)} aria-label="{t(action)}: {nameOf(item)}" onclick={stop(item.status === 'done' ? onreveal : ontoggle)} ondblclick={(e) => e.stopPropagation()}>
    {#key action}<span class="swap"><Icon name={active ? 'pause' : item.status === 'done' ? 'folder' : item.status === 'error' ? 'retry' : 'play'} /></span>{/key}
  </button>
</div>

<style>
  .row { display: flex; gap: 15px; align-items: center; padding: 10px 12px; border-radius: 13px; transition: background 0.18s; }
  .row:hover { background: var(--hover); }
  .selected, .selected:hover { background: var(--press); }
  .body { display: grid; gap: 2px; min-width: 0; flex: 1; }
  .name { font-weight: 550; font-size: 13.5px; }
  .sub { font-size: 12px; color: var(--dim); }
  .err { color: var(--text); }
  .err :global(svg) { vertical-align: -1.5px; color: var(--accent); }
  .speed { font: 600 15px 'Segoe UI Variable Display', 'Segoe UI', sans-serif; font-variant-numeric: tabular-nums; white-space: nowrap; }
  small { font-weight: 400; font-size: 11.5px; color: var(--dim); margin-left: 1px; }
  .act { opacity: 0; transition: opacity 0.18s, background 0.18s; }
  .row:hover .act, .selected .act, .act:focus-visible, .paused .act, .error .act { opacity: 1; }
  /* No pointer to rest on it. */
  @media (hover: none) { .act { opacity: 1; } }
  @media (max-width: 740px) { .row { gap: 12px; padding: 9px 8px; } .speed { font-size: 13px; } }
  .swap { display: grid; animation: swap 0.22s ease-out; }
  @keyframes swap { from { scale: 0.5; opacity: 0; } }
</style>
