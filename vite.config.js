import { svelte } from '@sveltejs/vite-plugin-svelte';
import { readFileSync } from 'node:fs';

const { version } = JSON.parse(readFileSync('package.json', 'utf8'));

export default ({ mode }) => ({
  root: 'ui',
  base: mode === 'demo' ? './' : '/',
  plugins: [svelte()],
  define: { __VERSION__: JSON.stringify(version) },
  clearScreen: false,
  server: { port: 5199, strictPort: true },
  // `--mode demo` is the app people can try on the website.
  build: { target: 'chrome120', emptyOutDir: true, modulePreload: false, ...(mode === 'demo' && { outDir: '../docs/app', target: 'es2022' }) },
});
