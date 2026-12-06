// `node scripts/test-media.mjs`: the extension's media rules, with track names seen on real pages.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import vm from 'node:vm';

const ctx = vm.createContext({ URL, atob });
for (const f of ['media.js', 'facebook.js']) vm.runInContext(readFileSync(join(import.meta.dirname, '..', 'extension', f), 'utf8'), ctx);
const { identify, merge, plan, match, variants, choices, fromYouTube, facebookFind, facebookRows, trackInfo } = ctx;
const plain = (x) => JSON.parse(JSON.stringify(x));

const fb = (tag, id, extra = '') =>
  `https://video.fsgn2-1.fna.fbcdn.net/o1/v/t2/f2/m366/AQPk.mp4?_nc_cat=1&efg=${encodeURIComponent(Buffer.from(JSON.stringify({ vencode_tag: tag, xpv_asset_id: id, duration_s: 44 })).toString('base64'))}&oh=SIG${extra}`;
const see = (urls) => urls.reduce((l, u) => merge(l, identify(u, 'video/mp4', '100000', null) ?? assert.fail(u)) ?? l, []);

// Pieces of one Facebook video become one entry with whole-track addresses.
let l = see([
  fb('dash_vp9-basic-gen2_360p', 7, '&bytestart=0&byteend=999'),
  fb('dash_vp9-basic-gen2_360p', 7, '&bytestart=1000&byteend=1999'),
  fb('dash_v3_426_crf_23_main_3.0_frag_2_audio', 7, '&bytestart=0&byteend=99'),
  fb('dash_vp9-basic-gen2_1080p', 7, '&bytestart=5000&byteend=5999'),
  fb('dash_vp9-basic-gen2_720p', 7, '&bytestart=5000&byteend=5999'),
]);
assert.equal(l.length, 1);
let p = plan(l[0]);
assert.equal(p.height, 1080);
assert.ok(!/bytestart|byteend/.test(p.url + p.audio) && /oh=SIG/.test(p.url) && p.audio !== p.url);

// Half a video is never offered; a progressive file is complete on its own.
assert.equal(plan(see([fb('dash_vp9-basic-gen2_720p', 8)])[0]), null);
assert.equal(plan(see([fb('dash_ln_heaac_vbr3_audio', 8)])[0]), null);
p = plan(see([fb('xpv_progressive.FACEBOOK..C3.1080.compressed_source', 9)])[0]);
assert.ok(p.url && !p.audio);
// Picture plus sound beats a progressive file of unknown size.
p = plan(see([fb('xpv_progressive.FACEBOOK..C3.400.sve_sd', 9), fb('dash_vp9-basic-gen2_720p', 9), fb('dash_x_audio', 9)])[0]);
assert.equal(p.height, 720);
// Two videos stay two, newest first.
l = see([fb('xpv_progressive.a', 1), fb('xpv_progressive.a', 2)]);
assert.deepEqual(plain(l.map((x) => x.id)), ['2', '1']);

// A named post video can be fetched by its page, even when only half of it was seen.
const post = (tag, id, v) => fb(tag, id).replace(/efg=[^&]*/, `efg=${encodeURIComponent(Buffer.from(JSON.stringify({ vencode_tag: tag, xpv_asset_id: id, video_id: v })).toString('base64'))}`);
p = plan(see([post('dash_vp9_360p', 5, 1195289147628387)])[0]);
assert.deepEqual(plain(p), { url: 'https://www.facebook.com/watch/?v=1195289147628387', kind: 'site' });
p = plan(see([fb('dash_x_audio', 5), post('dash_vp9_360p', 5, 77)])[0]);
assert.ok(p.audio && p.kind === 'http' && p.page.endsWith('?v=77'));
assert.equal(plan(see([post('dash_vp9_360p', 6, 'x&y')])[0]), null);

// The video element is matched to what was captured, and only when there is no doubt.
l = see([fb('dash_vp9_360p', 5), fb('dash_vp9_1080p', 5), fb('dash_x_audio', 5)]);
assert.equal(match(l, { src: 'blob:x', seconds: 44.2 }).id, '5');
assert.equal(match(l, { src: 'blob:x', seconds: 20 }), null);
const two = [{ meta: true, id: 'a', seconds: 17, page: 'https://www.facebook.com/watch/?v=1501763377546051' }, { meta: true, id: 'b', seconds: 18, page: 'https://www.facebook.com/watch/?v=777777' }];
assert.equal(match(two, { src: '', seconds: 17.1 }).id, 'a');
assert.equal(match(two, { src: '', seconds: 17.1, page: 'https://www.facebook.com/reel/777777' }).id, 'b');
assert.equal(match([...two, { ...two[0], id: 'c', page: null }], { src: '', seconds: 17.1 }), null);
assert.equal(choices(see([fb('dash_baseline_3_v1', 5), fb('dash_x_audio', 5)])[0], 720)[0].height, 720);
assert.equal(match(see([fb('xpv_progressive.a', 1), fb('xpv_progressive.a', 2)]), { src: 'blob:x', seconds: 44 }), null);
assert.deepEqual(plain(choices(l[0]).map((c) => [c.height, !!c.send.audio])), [[1080, true], [360, true]]);
assert.deepEqual(plain(variants('#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\na\n#EXT-X-STREAM-INF:RESOLUTION=1080x1920\nb')), [{ height: 1080, format: '1920' }, { height: 360, format: '360' }]);

// What YouTube's player reports becomes the same rows the app would offer.
const yt = (mime, w, h, more = {}) => ({ mime, w, h, main: true, ...more });
const rows = plain(fromYouTube({
  list: [
    yt('video/webm; codecs="vp9"', 3840, 2160, { fps: 60, size: 100 }), yt('video/webm; codecs="vp9"', 1920, 1080, { fps: 30, size: 9 }), yt('video/mp4; codecs="avc1"', 1920, 1080, { fps: 30, size: 20 }),
    yt('audio/webm; codecs="opus"', null, null, { kbps: 140, size: 5 }), yt('audio/mp4; codecs="mp4a"', null, null, { kbps: 129.6, size: 4 }), yt('audio/mp4', null, null, { kbps: 999, main: false }),
  ],
  subs: [{ lang: 'vi', name: 'Tiếng Việt', auto: true }, { lang: 'all,.*', name: 'x' }],
}, 'https://www.youtube.com/watch?v=x'));
assert.deepEqual(rows.map((r) => [r.group ?? 'video', r.height ?? 0, r.ext, r.size ?? 0, r.send.format]), [
  ['video', 2160, 'mkv', 104, '2160'], ['video', 1080, 'mp4', 24, '1080'], ['audio', 0, 'm4a', 4, 'audio'], ['audio', 0, 'mp3', 0, 'mp3'], ['subs', 0, 'srt', 0, 'sub:vi'],
]);
assert.equal(fromYouTube({ list: [], subs: [] }, 'x').length, 0);

// A Facebook page as a signed-in browser gets it: the right video among several, each size once.
const media = (id) => ({ id, playable_duration_in_ms: 8000, videoDeliveryLegacyFields: { browser_native_hd_url: 'https://v/hd', browser_native_sd_url: 'javascript:x' } });
const html = `<script type="application/json" data-sjs>${JSON.stringify({ a: [{ media: media('111111') }, { media: media('222222') }] })}</script>`;
assert.equal(facebookFind(html, '222222').id, '222222');
assert.equal(facebookFind(html, '333333'), null);
const tr = (w, h, codecs, bandwidth, more = {}) => ({ url: `https://v/${h}${codecs}`, audio: false, codecs, width: w, height: h, bandwidth, ...more });
const fbRows = plain(facebookRows(media('1'), [tr(720, 1280, 'vp09', 9e6), tr(720, 1280, 'avc1', 4e6), tr(360, 640, 'avc1', 1e6), tr(0, 0, 'mp4a', 64000, { audio: true }), tr(1080, 1920, 'avc1', 9e6, { url: 'http://plain' })], 'N'));
assert.deepEqual(fbRows.map((r) => [r.group ?? 'video', r.height ?? 0, r.send.url, !!r.send.audio]), [['video', 720, 'https://v/1280avc1', true], ['video', 360, 'https://v/640avc1', true], ['audio', 0, 'https://v/0mp4a', false]]);
assert.deepEqual(plain(facebookRows(media('1'), [], 'N')).map((r) => r.name), ['HD']);

// Everything else.
assert.equal(identify('https://r1.googlevideo.com/videoplayback?itag=1', 'video/mp4', '9000000', null), null);
assert.equal(identify('https://x.fbcdn.net/a.mp4', 'video/mp4', '9000000', null), null);
assert.equal(identify('https://h/seg-1.m4s', 'video/mp4', '9000000', null), null);
assert.equal(identify('https://h/a.mp4', 'video/mp4', '900', null), null);
assert.equal(identify('https://h/a.mp4', 'video/mp4', '65536', 'bytes 0-65535/9000000').total, 9000000);
assert.equal(identify('https://h/live.m3u8?t=1', 'text/plain', '9', null).kind, 'hls');
assert.equal(identify('https://h/v', 'application/dash+xml', '9', null).kind, 'site');
assert.equal(identify('https://h/page.html', 'text/html', '9', null), null);
const one = identify('https://h/a.mp4?token=1', 'video/mp4', '9000000', null);
assert.equal(merge([one], identify('https://h/a.mp4?token=2', 'video/mp4', '9000000', null)), null);
// A blob: player is matched to a captured stream only when there is no other it could be playing.
const hls = (n) => identify(`https://h/v${n}/index.m3u8`, 'application/vnd.apple.mpegurl', '9', null);
const s1 = merge([], hls(1)), s2 = merge(s1, hls(2));
assert.equal(match(s1, { src: 'blob:x', seconds: 9 }).url, 'https://h/v1/index.m3u8');
assert.equal(match(s2, { src: 'blob:x', seconds: 9 }), null);
assert.equal(match(s2, { src: 'https://h/v1/index.m3u8', seconds: 9 }).url, 'https://h/v1/index.m3u8');
// bilibili.tv: the tracks its player reads, told apart by their first bytes (real headers, cut short).
const head = (b64) => new Uint8Array(Buffer.from(b64, 'base64'));
assert.deepEqual(plain(trackInfo(head('AAAAIGZ0eXBpc29tAAACAGlzb21pc28ybXA0MWlzbzUAAAOtbW9vdgAAAGxtdmhkAAAAAAAAAAAAAAAAAAAD6AAV6hoAAQAAAQAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA/////wAAAmd0cmFrAAAAXHRraGQAAAAHAAAAAAAAAAAAAAABAAAAAAAV6hoAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAA1VVVQHgAAAAAAAkZWR0cwAAABxlbHN0AAAAAAAAAAEAAAAAAAAKcAABAAAAAAHfbWRpYQAAACBtZGhkAAAAAAAAAAAAAAAAAAA+gAAAAABVxAAAAAAANWhkbHIAAAAAAAAAAHZpZGUAAAAAAAAAAAAAAABCZW50bzQgVmlkZW8gSGFuZGxlcgAAAAGCbWluZgAAABR2bWhk'))), { part: 'video', height: 480 });
assert.deepEqual(plain(trackInfo(head('AAAAJGZ0eXBpc29tAAACAGlzb21pc28yYXZjMW1wNDFpc281AAADGG1vb3YAAABsbXZoZAAAAAAAAAAAAAAAAAAAA+gAFeqrAAEAAAEAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAQAAAAAAAAAAAAAAAAAAQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAP////8AAAHKdHJhawAAAFx0a2hkAAAABwAAAAAAAAAAAAAAAgAAAAAAFeqrAAAAAAAAAAAAAAABAQAAAAABAAAAAAAAAAAAAAAAAAAAAQAAAAAAAAAAAAAAAAAAQAAAAAAAAAAAAAAAAAAAJGVkdHMAAAAcZWxzdAAAAAAAAAABAAAAAAAAAAAAAQAAAAABQm1kaWEAAAAgbWRoZAAAAAAAAAAAAAAAAAAAu4AAAAAAVcQAAAAAADVoZGxyAAAAAAAAAABzb3VuAAAAAAAAAAAAAAAAQmVudG80IFNvdW5kIEhhbmRsZXIAAAAA5W1pbmYAAAAQc21oZA=='))), { part: 'audio', height: 0 });
assert.equal(trackInfo(new Uint8Array(64)), null);
const cdn = (id) => `https://upos-bstar1-mirrorakam.akamaized.net/iupxcodeboss/he/3f/n2408ep-1-${id}.m4s?e=x&deadline=1`;
const tv = identify(cdn('231220110000'), 'video/mp4', '9', 'bytes 0-0/26231632');
assert.equal(tv.key, 'bstar:n2408ep');
assert.equal(tv.probe, true);
assert.equal(identify('https://upos-sz-mirrorcos.bilivideo.com/x/n1-1-30080.m4s', 'video/mp4', '9', null), null, 'bilibili.com pieces stay out');
const ep = merge(merge([], { ...tv, part: 'video', height: 480 }), { ...identify(cdn('2a1301000023'), 'video/mp4', '9', null), part: 'audio', height: 0 });
const page = 'https://www.bilibili.tv/en/play/1000677/10098299?bstar_from=x';
assert.equal(match(ep, { src: 'blob:z', seconds: 0, page }).key, 'bstar:n2408ep');
assert.equal(match(ep, { src: 'blob:z', seconds: 0, page: 'https://www.bilibili.com/video/BV1' }), null);
const tvRows = choices(match(ep, { src: 'blob:z', seconds: 0, page }), 480, 'Black Clover E1');
assert.deepEqual(plain(tvRows), [{ height: 480, send: { url: cdn('231220110000'), audio: cdn('2a1301000023'), kind: 'http', name: 'Black Clover E1.mp4' } }]);
console.log('media rules ok');
