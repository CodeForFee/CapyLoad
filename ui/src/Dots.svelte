<script>
  // The whole file as a field of dots: each one fills as its part arrives.
  let { total, done, active } = $props();
  const COLS = 24, ROWS = 5, N = COLS * ROWS;
  let canvas = $state();

  $effect(() => {
    if (!canvas) return;
    const left = new Float64Array(N).fill(active?.length ? 0 : 1);
    const size = total / N;
    if (active?.length) {
      for (const [p, e] of active) {
        for (let k = Math.floor(p / size); k < N && k * size < e; k++) left[k] += (Math.min(e, (k + 1) * size) - Math.max(p, k * size)) / size;
      }
    } else if (total) {
      for (let k = 0; k < N; k++) left[k] = 1 - Math.max(0, Math.min(1, done / size - k));
    }
    const r = devicePixelRatio, w = (canvas.width = canvas.clientWidth * r), h = (canvas.height = canvas.clientHeight * r);
    const g = canvas.getContext('2d'), css = getComputedStyle(canvas);
    const [on, off] = [css.color, css.getPropertyValue('--track')];
    const step = w / COLS, rad = Math.min(step, h / ROWS) * 0.31;
    for (let k = 0; k < N; k++) {
      const x = ((k % COLS) + 0.5) * step, y = (Math.floor(k / COLS) + 0.5) * (h / ROWS), f = 1 - Math.min(1, left[k]);
      g.fillStyle = off;
      g.beginPath();
      g.arc(x, y, rad, 0, 7);
      g.fill();
      if (f > 0.02) {
        g.fillStyle = on;
        g.beginPath();
        // Area, not radius, follows progress.
        g.arc(x, y, rad * Math.sqrt(f), 0, 7);
        g.fill();
      }
    }
  });
</script>

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style>
  canvas { display: block; width: 100%; height: 56px; color: var(--accent); }
</style>
