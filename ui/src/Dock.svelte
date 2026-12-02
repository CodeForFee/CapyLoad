<script>
  // Always at hand: paste a link, see how fast things go.
  import { Tween } from 'svelte/motion';
  import { linear } from 'svelte/easing';
  import { slide } from 'svelte/transition';
  import { app, bytes, isLink, t } from './state.svelte.js';
  import { ms } from './motion.js';
  import Icon from './Icon.svelte';
  let { onadd } = $props();
  let text = $state(''), canvas = $state();
  const hist = [];

  const total = $derived(Object.values(app.live).reduce((s, l) => s + l.speed, 0));
  const busy = $derived(Object.keys(app.live).length > 0);
  const speed = Tween.of(() => total, { duration: ms(250), easing: linear });
  const ok = $derived(text.trim().split(/\s+/).some(isLink));

  $effect(() => {
    // Runs once per update from the engine; nothing is drawn while nothing happens.
    const v = total;
    hist.push(v);
    if (hist.length > 60) hist.shift();
    if (!canvas) return;
    const w = (canvas.width = canvas.clientWidth * devicePixelRatio);
    const h = (canvas.height = canvas.clientHeight * devicePixelRatio);
    const g = canvas.getContext('2d');
    const top = Math.max(...hist, 1) * 1.12;
    const pts = hist.map((v, k) => [w - (hist.length - 1 - k) * (w / 59), h - 1.5 - (v / top) * (h - 3)]);
    g.beginPath();
    g.moveTo(...pts[0]);
    for (let k = 1; k < pts.length; k++) {
      const [x0, y0] = pts[k - 1], [x1, y1] = pts[k], m = (x0 + x1) / 2;
      g.bezierCurveTo(m, y0, m, y1, x1, y1);
    }
    g.strokeStyle = g.fillStyle = getComputedStyle(canvas).color;
    g.lineWidth = 1.6 * devicePixelRatio;
    g.lineCap = 'round';
    g.stroke();
    g.lineTo(w, h);
    g.lineTo(pts[0][0], h);
    g.globalAlpha = 0.12;
    g.fill();
  });

  function submit(e) {
    e.preventDefault();
    if (!ok) return;
    onadd(text.trim());
    text = '';
  }
</script>

<form class="dock" onsubmit={submit}>
  <Icon name="link" size={17} />
  <input bind:value={text} placeholder={t('dock')} aria-label={t('add')} spellcheck="false" />
  {#if ok}<button class="primary go" aria-label={t('download')} title={t('download')} transition:slide={{ axis: 'x', duration: ms(180) }}><Icon name="down" size={17} /></button>{/if}
  {#if busy}
    <span class="live" transition:slide={{ axis: 'x', duration: ms(260) }}>
      <canvas bind:this={canvas} aria-hidden="true"></canvas>
      <b>{bytes(Math.max(0, speed.current))}/s</b>
    </span>
  {/if}
</form>

<style>
  .dock {
    position: absolute; left: 50%; bottom: 18px; translate: -50%; width: min(620px, calc(100% - 44px)); height: 50px; z-index: 5;
    display: flex; align-items: center; gap: 11px; padding: 0 9px 0 17px; border-radius: 25px; background: var(--raise); color: var(--dim);
    box-shadow: var(--shadow); transition: box-shadow 0.25s;
  }
  .dock:focus-within { box-shadow: var(--shadow), 0 0 0 1.5px var(--accent); }
  .dock > :global(svg) { flex: none; transition: color 0.25s, rotate 0.3s cubic-bezier(0.3, 1.5, 0.5, 1); }
  .dock:focus-within > :global(svg) { color: var(--accent); rotate: -45deg; }
  input { flex: 1; background: none !important; box-shadow: none !important; padding: 0 !important; color: var(--text); font-size: 14px; outline: none !important; }
  .go { width: 34px; height: 34px; border-radius: 17px; padding: 0; display: grid; place-items: center; flex: none; }
  .live { display: flex; align-items: center; gap: 10px; white-space: nowrap; padding-right: 9px; overflow: hidden; }
  canvas { width: 84px; height: 26px; color: var(--accent); flex: none; }
  b { font: 600 14px 'Segoe UI Variable Display', 'Segoe UI', sans-serif; font-variant-numeric: tabular-nums; color: var(--text); min-width: 78px; text-align: right; }
</style>
