<script>
  import { app } from './state.svelte.js';
  import { pop } from './motion.js';
  let { title, onsubmit, children } = $props();
  let el = $state();
  const close = () => (app.dialog = null);
  $effect(() => {
    el.showModal();
  });
</script>

<!-- Escape goes through the same exit animation as the buttons. -->
<dialog bind:this={el} oncancel={(e) => { e.preventDefault(); close(); }} onclose={close} aria-label={title} in:pop={{ duration: 220, y: 16 }} out:pop={{ duration: 130, y: 8 }}>
  <form onsubmit={(e) => { e.preventDefault(); onsubmit(); }}>
    <h2>{title}</h2>
    {@render children()}
  </form>
</dialog>
