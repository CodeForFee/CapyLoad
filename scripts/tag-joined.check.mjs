// node scripts/tag-joined.check.mjs — the bar's panel merges every reading into one list (extension/tag.js, joined()).
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const src = readFileSync(new URL('../extension/tag.js', import.meta.url), 'utf8');
const body = src.match(/function joined\(a, b\) \{[\s\S]*?\n  \}/)[0];
const joined = new Function(`return ${body}`)();

const player = [{ height: 1080, ext: 'mp4', send: 'player' }];
const page = [{ height: 1080, ext: 'mp4', size: 9, send: 'page' }, { height: 360, ext: 'mp4', send: 'page' }, { group: 'audio', ext: 'm4a', kbps: 125, send: 'page' }];
const app = [{ height: 720, ext: 'mp4', send: 'app' }, { height: 1080, ext: 'mp4', send: 'app' }, { group: 'audio', ext: 'm4a', kbps: 128, send: 'app' }, { group: 'subs', name: 'Tiếng Việt', ext: 'srt', send: 'app' }];

const all = joined(joined(player, page), app);
assert.deepEqual(all.map((o) => `${o.group ?? 'video'}:${o.height ?? o.ext ?? o.name}:${o.send}`), [
  'video:1080:app', 'video:720:app', 'video:360:page', 'audio:m4a:app', 'subs:srt:app',
]);
assert.equal(all[0].size, 9, 'a tie keeps the size the other reading knew');
assert.equal(joined([], app).length, 4);
console.log('tag joined: ok');
