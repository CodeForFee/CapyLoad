// Fills src-tauri/tools with the helpers that ship in the installer. Run once before `pnpm tauri build`.
// Every download is checked against a hash pinned here; bump version and hash together.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, copyFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';

const out = join(import.meta.dirname, '..', 'src-tauri', 'tools');
mkdirSync(out, { recursive: true });

const TOOLS = [
  { file: 'yt-dlp.exe', url: 'https://github.com/yt-dlp/yt-dlp/releases/download/2026.11.23/yt-dlp.exe', sha: '622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c' },
  { file: 'qjs.exe', url: 'https://github.com/quickjs-ng/quickjs/releases/download/v0.18.0/qjs-windows-x86_64.exe', sha: 'ff03398d74ea6e6bd3a8e58058f7003225abcac229d7d57775b7aaae812a49c7' },
  { file: 'ffmpeg.exe', url: 'https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.zip', sha: 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd', zip: '*/bin/ffmpeg.exe' },
];

const hash = (b) => createHash('sha256').update(b).digest('hex');
for (const t of TOOLS) {
  const target = join(out, t.file);
  if (existsSync(target)) {
    console.log('have', t.file);
    continue;
  }
  const r = await fetch(t.url);
  if (!r.ok) throw new Error(`${t.file}: HTTP ${r.status}`);
  const b = Buffer.from(await r.arrayBuffer());
  if (hash(b) !== t.sha) throw new Error(`${t.file}: checksum mismatch, got ${hash(b)}`);
  if (!t.zip) {
    writeFileSync(target, b);
  } else {
    const tmp = mkdtempSync(join(tmpdir(), 'capy-tools-'));
    const zip = join(tmp, 'a.zip');
    writeFileSync(zip, b);
    // Windows ships bsdtar, which reads zip.
    execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-xf', zip, '-C', tmp, '--strip-components=2', t.zip]);
    copyFileSync(join(tmp, t.file), target);
    rmSync(tmp, { recursive: true });
  }
  console.log('got', t.file, readFileSync(target).length);
}
