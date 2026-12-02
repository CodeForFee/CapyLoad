<script>
  // Everything is done except the holes still being fetched.
  let { total, active } = $props();
  const lanes = $derived(total && active?.length ? active.map(([p, e]) => ({ x: (p / total) * 100, w: ((e - p) / total) * 100 })) : []);
</script>

<div class="map" aria-hidden="true">
  {#each lanes as l}<i class="hole" style:left="{l.x}%" style:width="{l.w}%"></i>{/each}
</div>

<style>
  .map { position: relative; height: 12px; background: var(--accent); border-radius: 4px; overflow: hidden; }
  i { position: absolute; top: 0; bottom: 0; background: color-mix(in srgb, var(--side) 84%, var(--text)); }
</style>
