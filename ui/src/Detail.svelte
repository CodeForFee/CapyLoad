<script>
  import { app, bytes, nameOf, run, t, toast } from './state.svelte.js';
  import SegMap from './SegMap.svelte';
  let { item, live } = $props();
  let canvas = $state();

  const origin = $derived.by(() => {
    try { return new URL(item.url).host; } catch { return item.url; }
  });

  $effect(() => {
    const h = app.hist[item.id];
    if (!canvas || !h) return;
    const data = [...h];
    const css = getComputedStyle(canvas);
    const w = (canvas.width = canvas.clientWidth * devicePixelRatio);
    const ht = (canvas.height = canvas.clientHeight * devicePixelRatio);
    const g = canvas.getContext('2d');
    const top = Math.max(...data, 1) * 1.15;
    const x = (k) => (k / 239) * w, y = (v) => ht - (v / top) * ht;
    g.beginPath();
    data.forEach((v, k) => (k ? g.lineTo(x(k), y(v)) : g.moveTo(x(k), y(v))));
    g.strokeStyle = css.getPropertyValue('--yuzu');
    g.lineWidth = 1.5 * devicePixelRatio;
    g.stroke();
    g.lineTo(x(data.length - 1), ht);
    g.lineTo(0, ht);
    g.globalAlpha = 0.14;
    g.fillStyle = css.getPropertyValue('--yuzu');
    g.fill();
  });

  async function copy() {
    await navigator.clipboard.writeText(item.url).catch((e) => toast(String(e)));
  }
</script>

<section>
  <div class="head">
    <strong class="clip">{nameOf(item)}</strong>
    <span class="acts">
      {#if item.status === 'done'}<button onclick={() => run('open_item', { id: item.id, reveal: false })}>{t('open')}</button>{/if}
      {#if item.need}<button class="primary" onclick={() => (app.dialog = { kind: 'tools' })}>{t('install')}</button>{/if}
      {#if item.kind === 'http' && item.status !== 'done' && /\.zip$/i.test(nameOf(item))}<button onclick={() => (app.dialog = { kind: 'zip', item })}>{t('zip')}</button>{/if}
      {#if item.status === 'error' || item.status === 'paused'}
        <button class:primary={item.changed} onclick={() => run('resume', { ids: [item.id], restart: true })}>{t('restart')}</button>
        <button onclick={() => (app.dialog = { kind: 'link', item })}>{t('newLink')}</button>
      {/if}
      <button onclick={() => run('open_item', { id: item.id, reveal: true })}>{t('folder')}</button>
      <button onclick={copy}>{t('copy')}</button>
    </span>
  </div>
  {#if live}
    <div class="graph"><canvas bind:this={canvas} aria-hidden="true"></canvas><span class="num peak">{bytes(live.speed)}/s</span></div>
    <SegMap total={live.total} done={live.done} active={live.active} running height={14} />
  {/if}
  <dl>
    <div><dt>{t('size')}</dt><dd class="num">{item.total ? bytes(item.total) : live?.total ? bytes(live.total) : t('unknownSize')}</dd></div>
    <div><dt>{t('source')}</dt><dd class="clip" title={item.url}>{origin}</dd></div>
    <div><dt>{t('saveTo')}</dt><dd class="clip" title={item.dir}>{item.dir}</dd></div>
    {#if live}<div><dt>{t('bottleneck')}</dt><dd>{t(live.bottleneck)}</dd></div>{/if}
  </dl>
</section>

<style>
  section { border-top: 1px solid var(--line); background: var(--panel); padding: 12px 16px 14px; display: grid; gap: 10px; }
  .head { display: flex; justify-content: space-between; gap: 16px; align-items: center; min-width: 0; }
  strong { font-weight: 600; font-size: 14px; }
  .acts { display: flex; gap: 6px; flex: none; }
  .graph { position: relative; }
  canvas { width: 100%; height: 84px; display: block; border-bottom: 1px solid var(--line); }
  .peak { position: absolute; top: 2px; right: 2px; font-size: 22px; color: var(--yuzu); }
  dl { display: flex; gap: 28px; margin: 0; }
  dl > div { min-width: 0; flex: 0 1 auto; }
  dd.num { white-space: nowrap; }
  dt { color: var(--dim); font-size: 11.5px; white-space: nowrap; }
  dd { margin: 0; }
</style>
