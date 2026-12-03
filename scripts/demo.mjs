// `pnpm demo`: the website's working copies of the app and of the extension's bar, from the real sources.
import { spawnSync } from 'node:child_process';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dirname, '..');
const r = spawnSync('pnpm vite build --mode demo', { cwd: root, stdio: 'inherit', shell: true });
if (r.status !== 0) process.exit(r.status ?? 1);
const words = Object.fromEntries(['vi', 'en'].map((l) => [l, Object.fromEntries(Object.entries(JSON.parse(readFileSync(join(root, 'extension', '_locales', l, 'messages.json'), 'utf8'))).map(([k, v]) => [k, v.message]))]));
writeFileSync(join(root, 'docs', 'app', 'words.js'), `const WORDS = ${JSON.stringify(words)};\n`);
copyFileSync(join(root, 'extension', 'tag.js'), join(root, 'docs', 'app', 'tag.js'));
