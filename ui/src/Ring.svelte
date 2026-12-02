<script>
  // Progress as a ring around the file's icon; on completion the ring closes and a tick draws itself.
  import Icon from './Icon.svelte';
  import { fade } from 'svelte/transition';
  import { ms } from './motion.js';
  let { icon, pct, state, unknown, label } = $props();
  const L = 2 * Math.PI * 19;
</script>

<span class="ring {state}" class:unknown role="progressbar" aria-label={label} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(pct)}>
  <svg viewBox="0 0 42 42" aria-hidden="true">
    <circle class="track" cx="21" cy="21" r="19" />
    {#if state !== 'done'}<circle class="arc" cx="21" cy="21" r="19" stroke-dasharray={L} stroke-dashoffset={L * (1 - (unknown ? 22 : pct) / 100)} out:fade={{ duration: ms(500) }} />{/if}
  </svg>
  <span class="mid"><Icon name={icon} size={18} /></span>
  {#if state === 'done'}<svg class="tick" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="8" /><path pathLength="1" d="m4.8 8.2 2.2 2.2 4.2-4.6" /></svg>{/if}
</span>

<style>
  .ring { position: relative; width: 42px; height: 42px; display: grid; place-items: center; flex: none; }
  svg { position: absolute; inset: 0; fill: none; stroke-linecap: round; }
  .track { stroke: var(--track); stroke-width: 2; }
  .arc { stroke: var(--dim); stroke-width: 2.6; transform: rotate(-90deg); transform-origin: center; transition: stroke-dashoffset 0.3s linear, stroke 0.3s; opacity: 0.6; }
  .running .arc { stroke: var(--accent); opacity: 1; }
  .unknown.running > svg:first-child { animation: spin 1.2s linear infinite; }
  .mid { color: var(--dim); display: grid; transition: color 0.3s; }
  .running .mid { color: var(--text); }
  .tick { inset: auto -1px -1px auto; width: 16px; height: 16px; animation: in 0.3s cubic-bezier(0.3, 1.6, 0.5, 1) both; }
  .tick circle { fill: var(--text); stroke: var(--bg); stroke-width: 1.5; }
  .tick path { stroke: var(--bg); stroke-width: 1.7; stroke-dasharray: 1; animation: draw 0.35s 0.15s ease-out both; }
  @keyframes draw { from { stroke-dashoffset: 1; } }
  @keyframes in { from { scale: 0; } }
  @keyframes spin { to { rotate: 1turn; } }
</style>
