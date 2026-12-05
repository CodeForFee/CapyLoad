<script>
  import { Tween } from 'svelte/motion';
  import { linear } from 'svelte/easing';
  import { fade } from 'svelte/transition';
  import { app, bytes, duration, errorOf, nameOf, t, typeOf } from './state.svelte.js';
  import { ms, pop } from './motion.js';
  import Icon from './Icon.svelte';
  import Dots from './Dots.svelte';
  let { item, live, ontoggle, onopen, onreveal, oncopy, onclose } = $props();
  let canvas = $state();

  const total = $derived(live?.total || item?.total || 0);
  const done = $derived(live?.done ?? item?.done ?? 0);
  const pct = $derived(item?.status === 'done' ? 100 : total ? Math.min(100, (done / total) * 100) : 0);
  const on = $derived(item?.status === 'running' || item?.status === 'queued');
  const speed = Tween.of(() => live?.speed ?? 0, { duration: ms(250), easing: linear });
  const L = 2 * Math.PI * 50;
  const origin = $derived.by(() => {
    try { return new URL(item.url).hostname || t('kind_' + item.kind); } catch { return item?.url; }
  });

  $effect(() => {
    const h = item && app.hist[item.id];
    if (!canvas || !h?.length) return;
    // The last 30 seconds, from the moment data first flowed: the wait before it is no part of the picture.
    const from = Math.max(h.length - 120, h.findIndex((v) => v > 0));
    const raw = from < 0 ? [] : h.slice(from);
    const r = devicePixelRatio, w = (canvas.width = canvas.clientWidth * r), ht = (canvas.height = canvas.clientHeight * r);
    const g = canvas.getContext('2d');
    g.clearRect(0, 0, w, ht);
    if (raw.length < 2) return;
    // Four reports a second jitter; a short running mean shows the trend without hiding a real drop.
    const data = raw.map((_, k) => {
      const part = raw.slice(Math.max(0, k - 3), k + 4);
      return part.reduce((s, v) => s + v, 0) / part.length;
    });
    const color = getComputedStyle(canvas).color;
    const top = Math.max(...data, 1) * 1.3, pad = 6 * r;
    const pts = data.map((v, k) => [(k / (data.length - 1)) * (w - pad), ht - 3 * r - (v / top) * (ht - pad - 3 * r)]);
    const path = () => {
      g.beginPath();
      g.moveTo(...pts[0]);
      for (let k = 1; k < pts.length; k++) {
        const [x0, y0] = pts[k - 1], [x1, y1] = pts[k], m = (x0 + x1) / 2;
        g.bezierCurveTo(m, y0, m, y1, x1, y1);
      }
    };
    path();
    g.lineTo(pts.at(-1)[0], ht);
    g.lineTo(0, ht);
    const fill = g.createLinearGradient(0, 0, 0, ht);
    fill.addColorStop(0, color);
    fill.addColorStop(1, 'transparent');
    g.globalAlpha = 0.18;
    g.fillStyle = fill;
    g.fill();
    g.globalAlpha = 1;
    path();
    g.strokeStyle = color;
    g.lineWidth = 2 * r;
    g.lineCap = g.lineJoin = 'round';
    g.stroke();
    // Now: a dot with a soft halo at the end of the line.
    const [x, y] = pts.at(-1);
    g.fillStyle = color;
    g.globalAlpha = 0.2;
    g.beginPath();
    g.arc(x, y, 6 * r, 0, 7);
    g.fill();
    g.globalAlpha = 1;
    g.beginPath();
    g.arc(x, y, 3 * r, 0, 7);
    g.fill();
  });
</script>

<aside aria-label={t('info')}>
  <button class="icon close" title={t('close')} aria-label={t('close')} onclick={onclose}><Icon name="x" size={13} /></button>
  {#if !item}
    <div class="none dim" in:fade={{ duration: ms(200) }}><Icon name="info" size={26} /><span>{t('pickOne')}</span></div>
  {:else}
    {#key item.id}
      <div class="in" in:pop={{ duration: 220, y: 10 }}>
        <div class="hero">
          <svg viewBox="0 0 112 112" aria-hidden="true">
            <circle class="track" cx="56" cy="56" r="50" />
            <circle class="arc" class:live={item.status === 'running'} cx="56" cy="56" r="50" stroke-dasharray={L} stroke-dashoffset={L * (1 - pct / 100)} />
          </svg>
          <span class="mid">{#if item.status === 'done'}<Icon name={typeOf(item)} size={34} />{:else}<b>{pct.toFixed(0)}</b><small>%</small>{/if}</span>
        </div>
        <strong class="name" title={nameOf(item)}>{nameOf(item)}</strong>
        <span class="state dim">{item.status === 'running' && live ? `${bytes(Math.max(0, speed.current))}/s${total && live.speed > 1 ? ` · ${t('left', duration((total - done) / live.speed))}` : ''}` : t(item.status)}</span>

        <div class="acts">
          {#if item.status === 'done'}<button class="primary" onclick={onopen}>{t('open')}</button>
          {:else}<button class="primary" onclick={ontoggle}>{t(on ? 'pause' : item.changed ? 'restart' : 'resume')}</button>{/if}
          <button class="icon soft" title={t('folder')} aria-label={t('folder')} onclick={onreveal}><Icon name="folder" /></button>
          <button class="icon soft" title={t('copy')} aria-label={t('copy')} onclick={oncopy}><Icon name="link" /></button>
        </div>

        {#if item.error}<p class="err"><Icon name="warn" size={14} /><span>{errorOf(item)}</span></p>{/if}
        {#if live}<div class="box"><canvas bind:this={canvas} aria-hidden="true"></canvas></div>{/if}
        {#if live?.total && item.status === 'running'}
          <div class="box pad lanes">
            {#if live.conns}<div class="cap"><span>{t('conns', live.conns)}</span><span class="dim">{bytes(done)} / {bytes(total)}</span></div>{/if}
            <Dots total={live.total} done={live.done} active={live.active} heads={live.heads} />
          </div>
        {/if}

        <dl class="box pad">
          <div><dt>{t('size')}</dt><dd>{total ? (item.status === 'done' ? bytes(total) : `${bytes(done)} / ${bytes(total)}`) : t('unknownSize')}</dd></div>
          {#if live && live.bottleneck !== 'unknown'}<div><dt>{t('bottleneck')}</dt><dd>{t(live.bottleneck)}</dd></div>{/if}
          <div><dt>{t('source')}</dt><dd class="clip" title={item.url}>{origin}</dd></div>
          <div><dt>{t('saveTo')}</dt><dd class="clip path" title={item.dir}><bdi>{item.dir}</bdi></dd></div>
        </dl>
      </div>
    {/key}
  {/if}
</aside>

<style>
  aside { position: relative; width: 286px; max-height: 100%; border-radius: 18px; background: var(--raise); box-shadow: var(--shadow); overflow: hidden auto; }
  aside::-webkit-scrollbar { width: 0; }
  .close { position: absolute; top: 9px; right: 9px; z-index: 1; width: 28px; height: 28px; border-radius: 14px; }
  .none { height: 220px; display: grid; place-content: center; justify-items: center; gap: 10px; padding: 0 40px; text-align: center; }
  .in { padding: 28px 18px 18px; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; }
  .hero { position: relative; width: 112px; height: 112px; justify-self: center; display: grid; place-items: center; }
  .hero > svg { position: absolute; inset: 0; fill: none; stroke-linecap: round; }
  .track { stroke: var(--track); stroke-width: 5; }
  .arc { stroke: var(--dim); stroke-width: 6; transform: rotate(-90deg); transform-origin: center; transition: stroke-dashoffset 0.35s linear, stroke 0.3s; }
  .arc.live { stroke: var(--accent); }
  .mid { display: flex; align-items: baseline; }
  .mid b { font: 600 31px 'Segoe UI Variable Display', 'Segoe UI', sans-serif; font-variant-numeric: tabular-nums; }
  .mid small { color: var(--dim); margin-left: 2px; font-size: 13px; }
  .name { margin-top: 4px; font-size: 14px; font-weight: 600; text-align: center; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; user-select: text; }
  .state { text-align: center; font-size: 12.5px; }
  .acts { display: flex; gap: 8px; margin: 4px 0; }
  .acts .primary { flex: 1; padding: 8px; border-radius: 11px; }
  .acts .soft { width: 38px; height: auto; border-radius: 11px; background: var(--hover); }
  .acts .soft:hover { background: var(--press); }
  .box { border-radius: 14px; background: var(--hover); overflow: hidden; }
  .pad { padding: 12px 13px; }
  .lanes { display: grid; gap: 9px; }
  .cap { display: flex; justify-content: space-between; gap: 10px; font-size: 12px; font-weight: 550; }
  .cap .dim { font-weight: 400; }
  canvas { display: block; width: 100%; height: 66px; color: var(--accent); }
  .err { display: flex; gap: 8px; margin: 0; font-size: 12.5px; line-height: 1.45; }
  .err :global(svg) { flex: none; color: var(--accent); margin-top: 2px; }
  dl.box { margin: 0; padding-block: 3px; font-size: 12.5px; }
  dl div { display: flex; justify-content: space-between; gap: 16px; padding: 8px 0; }
  dl div + div { border-top: 1px solid var(--line); }
  dt { color: var(--dim); white-space: nowrap; }
  dd { margin: 0; text-align: right; }
  /* The end of a path says more than its beginning. */
  .path { direction: rtl; }
  @media (max-width: 740px) {
    aside { width: 100%; max-height: min(430px, 72vh); }
    .in { padding-top: 20px; }
    .hero { width: 84px; height: 84px; }
  }
</style>
