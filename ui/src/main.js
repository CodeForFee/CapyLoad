import { mount } from 'svelte';
import './app.css';

// `pnpm dev` in a plain browser and the website's demo get fake data; none of this reaches a release build.
if ((import.meta.env.DEV || import.meta.env.MODE === 'demo') && !window.__TAURI_INTERNALS__) await import('./mock.js');

const small = (await import('@tauri-apps/api/window')).getCurrentWindow().label === 'pop';
const { default: App } = await (small ? import('./Pop.svelte') : import('./App.svelte'));
mount(App, { target: document.getElementById('app') });
