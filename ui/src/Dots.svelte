<script>
  // The whole file as a field of dots, the same picture as the site: each dot fills as its part arrives, and a
  // thin ring marks where a connection is writing right now. Between two reports the dots glide instead of jumping.
  import { ms } from './motion.js';
  let { total, done, active, heads: at = [] } = $props();
  const COLS = 24, ROWS = 10, N = COLS * ROWS;
  let canvas = $state();
  const shown = new Float64Array(N);
  let goal = new Float64Array(N), heads = new Set(), raf = 0, fresh = true;

  $effect(() => {
    const size = total / N, fill = new Float64Array(N).fill(active?.length ? 1 : 0);
    if (active?.length) {
      for (const [p, e] of active) {
        for (let k = Math.floor(p / size); k < N && k * size < e; k++) fill[k] -= (Math.min(e, (k + 1) * size) - Math.max(p, k * size)) / size;
      }
    } else if (total) {
      for (let k = 0; k < N; k++) fill[k] = Math.max(0, Math.min(1, done / size - k));
    }
    goal = fill;
    // Only where a connection writes: an unfinished piece nobody has taken is just a grey dot.
    heads = new Set((at ?? []).map((p) => Math.min(N - 1, Math.floor(p / size))));
    if (fresh || !ms(1)) shown.set(goal);
    fresh = false;
    if (canvas && !raf) raf = requestAnimationFrame(frame);
  });
  $effect(() => () => cancelAnimationFrame(raf));

  function frame() {
    raf = 0;
    if (!canvas?.isConnected) return;
    let moving = false;
    for (let k = 0; k < N; k++) {
      const d = goal[k] - shown[k];
      if (Math.abs(d) > 0.003) {
        shown[k] += d * 0.22; // settles in about 200 ms at 60 Hz
        moving = true;
      } else shown[k] = goal[k];
    }
    draw();
    if (moving) raf = requestAnimationFrame(frame);
  }

  function draw() {
    const r = devicePixelRatio, w = Math.round(canvas.clientWidth * r), h = Math.round(canvas.clientHeight * r);
    if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
    const g = canvas.getContext('2d'), css = getComputedStyle(canvas);
    const [on, off] = [css.color, css.getPropertyValue('--track')];
    const step = w / COLS, row = h / ROWS, rad = Math.min(step, row) * 0.3;
    g.clearRect(0, 0, w, h);
    for (let k = 0; k < N; k++) {
      const x = ((k % COLS) + 0.5) * step, y = (Math.floor(k / COLS) + 0.5) * row, f = shown[k];
      g.fillStyle = off;
      g.beginPath();
      g.arc(x, y, rad, 0, 7);
      g.fill();
      if (f > 0.02) {
        g.fillStyle = on;
        g.beginPath();
        // Area, not radius, follows progress.
        g.arc(x, y, rad * Math.sqrt(Math.min(1, f)), 0, 7);
        g.fill();
      }
      if (heads.has(k)) {
        // Thin and inside the gap between dots, so many connections do not crowd the picture.
        g.strokeStyle = on;
        g.lineWidth = r;
        g.beginPath();
        g.arc(x, y, Math.min(rad + 1.5 * r, Math.min(step, row) / 2 - r), 0, 7);
        g.stroke();
      }
    }
  }
</script>

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style>
  canvas { display: block; width: 100%; aspect-ratio: 12 / 5; color: var(--accent); }
</style>
