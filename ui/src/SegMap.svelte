<script>
  // Each running connection fills its own lane of the file. Without live segments it is a plain bar.
  let { total, done, active, running, height = 6 } = $props();
  const lanes = $derived(total && active?.length ? active.map(([p, e]) => ({ x: (p / total) * 100, w: ((e - p) / total) * 100 })) : null);
  const pct = $derived(total ? Math.min(100, (done / total) * 100) : 0);
</script>

<div class="map" class:running class:unknown={running && !total} style:height="{height}px" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(pct)}>
  {#if lanes}
    <!-- Everything is done except the holes still being fetched. -->
    <i class="fill" style:width="100%"></i>
    {#each lanes as l}<i class="hole" style:left="{l.x}%" style:width="{l.w}%"></i><i class="head" style:left="{l.x}%"></i>{/each}
  {:else}
    <i class="fill" style:width="{pct}%"></i>
  {/if}
</div>

<style>
  .map { position: relative; background: var(--track); border-radius: 3px; overflow: hidden; }
  i { position: absolute; top: 0; bottom: 0; }
  .fill { left: 0; background: var(--dim); }
  .running .fill { background: var(--water); }
  .hole { background: var(--track); }
  .head { width: 2px; background: var(--yuzu); }
  .unknown::after { content: ''; position: absolute; inset: 0 70% 0 0; background: var(--water); animation: slide 1.4s ease-in-out infinite alternate; }
  @keyframes slide { to { translate: 233% 0; } }
</style>
