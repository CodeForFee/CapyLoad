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
// A size worked out from the bit rate gives way to one the other reading was told, never the other way.
const told = [{ height: 1080, size: 50, send: 'player' }], guess = [{ height: 1080, size: 53, approx: true, send: 'app' }];
assert.deepEqual([joined(told, guess)[0].size, joined(told, guess)[0].approx, joined(told, guess)[0].send], [50, undefined, 'app']);
assert.deepEqual([joined(guess, told)[0].size, joined(guess, told)[0].approx], [50, undefined]);
console.log('tag joined sizes: ok');
// Two guesses: the one already shown stays.
assert.equal(joined([{ height: 720, size: 26, approx: true }], [{ height: 720, size: 27, approx: true }])[0].size, 26);
console.log('tag joined steady: ok');
