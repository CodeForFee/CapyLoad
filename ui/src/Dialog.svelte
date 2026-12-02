<script>
  import { app } from './state.svelte.js';
  let { title, onsubmit, children } = $props();
  let el = $state();
  $effect(() => {
    el.showModal();
  });
</script>

<dialog bind:this={el} onclose={() => (app.dialog = null)} aria-label={title}>
  <form onsubmit={(e) => { e.preventDefault(); onsubmit(); }}>
    <h2>{title}</h2>
    {@render children()}
  </form>
</dialog>
