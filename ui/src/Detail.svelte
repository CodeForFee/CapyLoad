<script>
  import { app, bytes, errorOf, nameOf, t } from './state.svelte.js';
  import SegMap from './SegMap.svelte';
  let { item, live } = $props();
  let canvas = $state();

  const origin = $derived.by(() => {
    try { return new URL(item.url).host || item.kind; } catch { return item?.url; }
  });

  $effect(() => {
    const h = item && app.hist[item.id];
    if (!canvas || !h) return;
    const data = [...h];
    const w = (canvas.width = canvas.clientWidth * devicePixelRatio);
    const ht = (canvas.height = canvas.clientHeight * devicePixelRatio);
    const g = canvas.getContext('2d');
    const top = Math.max(...data, 1) * 1.15;
    const x = (k) => (k / 239) * w, y = (v) => ht - (v / top) * ht;
    g.beginPath();
    data.forEach((v, k) => (k ? g.lineTo(x(k), y(v)) : g.moveTo(x(k), y(v))));
    g.strokeStyle = g.fillStyle = getComputedStyle(canvas).getPropertyValue('--accent');
    g.lineWidth = 1.5 * devicePixelRatio;
    g.stroke();
    g.lineTo(x(data.length - 1), ht);
    g.lineTo(0, ht);
    g.globalAlpha = 0.13;
    g.fill();
  });
</script>

<aside aria-label={t('info')}>
  {#if !item}
    <p class="dim none">{t('pickOne')}</p>
  {:else}
    <strong class="name">{nameOf(item)}</strong>
    {#if live}
      <div class="speed"><b>{bytes(live.speed)}/s</b><span class="dim">{t('conns', live.conns)}</span></div>
      <canvas bind:this={canvas} aria-hidden="true"></canvas>
      <SegMap total={live.total} active={live.active} />
    {/if}
    <dl>
      <dt>{t('statusLabel')}</dt><dd>{t(item.status)}</dd>
      <dt>{t('size')}</dt><dd>{item.total || live?.total ? bytes(item.total || live.total) : t('unknownSize')}</dd>
      {#if live}<dt>{t('bottleneck')}</dt><dd>{t(live.bottleneck)}</dd>{/if}
      <dt>{t('source')}</dt><dd class="wrap">{origin}</dd>
      <dt>{t('saveTo')}</dt><dd class="wrap">{item.dir}</dd>
      {#if item.error}<dt>{t('error')}</dt><dd class="wrap err">{errorOf(item)}</dd>{/if}
    </dl>
  {/if}
</aside>

<style>
  aside { width: 268px; height: 100%; border-left: 1px solid var(--line); background: var(--side); padding: 14px 16px; overflow-y: auto; display: flex; flex-direction: column; gap: 12px; user-select: text; }
  .none { text-align: center; margin: 40% 0 0; }
  .name { font-weight: 600; overflow-wrap: anywhere; }
  .speed { display: flex; justify-content: space-between; align-items: baseline; }
  .speed b { font-size: 19px; font-weight: 600; }
  canvas { width: 100%; height: 72px; display: block; border-bottom: 1px solid var(--line); flex: none; }
  dl { margin: 0; display: grid; gap: 1px; font-size: 12px; }
  dt { color: var(--dim); margin-top: 7px; font-size: 11px; }
  dd { margin: 0; }
  .wrap { overflow-wrap: anywhere; }
  .err { color: var(--accent); }
</style>
