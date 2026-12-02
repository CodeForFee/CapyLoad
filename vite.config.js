import { svelte } from '@sveltejs/vite-plugin-svelte';

export default {
  root: 'ui',
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5199, strictPort: true },
  build: { target: 'chrome120', emptyOutDir: true, modulePreload: false },
};
