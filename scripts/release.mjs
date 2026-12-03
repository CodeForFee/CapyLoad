// Build a signed release: `pnpm release "what changed"`.
// Version comes from Cargo.toml (workspace). Uploading is a separate, deliberate step: the command is printed.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const root = join(import.meta.dirname, '..');
const REPO = 'CodeForFee/CapyLoad';

/** The download page with this release's version, sizes and installer link. Throws if the page no longer has a spot for one. */
function downloadPage(html, { version, appBytes, extBytes }) {
  const put = (re, value, count) => {
    let n = 0;
    html = html.replace(re, (_, before, after) => (n++, before + value + after));
    if (n !== count) throw new Error(`download page: expected ${count} of ${re}, found ${n}`);
  };
  put(/(<a class="get" id="get-app" href=")[^"]*(")/g, `https://github.com/${REPO}/releases/download/v${version}/CapyLoad_${version}_x64-setup.exe`, 1);
  put(/(<span data-version>)[^<]*(<)/g, version, 2);
  // Sizes as Explorer shows them.
  put(/(<small data-size="app">)[^<]*(<)/g, `${Math.round(appBytes / 1048576)} MB`, 1);
  put(/(<small data-size="extension">)[^<]*(<)/g, `${Math.ceil(extBytes / 1024)} KB`, 1);
  return html;
}
// Try it without building: node scripts/release.mjs --page <page.html> <version> <app bytes> <extension bytes>
if (process.argv[2] === '--page') {
  const [page, version, appBytes, extBytes] = process.argv.slice(3);
  writeFileSync(1, downloadPage(readFileSync(page, 'utf8'), { version, appBytes: +appBytes, extBytes: +extBytes }));
  process.exit();
}

const version = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)[1];
const notes = process.argv[2] ?? '';
const key = join(homedir(), '.tauri', 'capyload.key');
if (!existsSync(key)) throw new Error(`signing key not found: ${key}`);

// Panic messages would otherwise carry this computer's user name and folders.
const flags = [[homedir(), '~'], [root, '.']].map(([a, b]) => `--remap-path-prefix=${a}=${b}`).join('\x1f');
const env = { ...process.env, TAURI_SIGNING_PRIVATE_KEY: readFileSync(key, 'utf8'), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: '', CARGO_ENCODED_RUSTFLAGS: flags };
delete env.TAURI_CONFIG;
const run = (cmd) => {
  const r = spawnSync(cmd, { cwd: root, env, stdio: 'inherit', shell: true });
  if (r.status !== 0) process.exit(r.status ?? 1);
};
if (!process.argv.includes('--bundle-only')) run('pnpm tauri build --no-bundle');

// C libraries keep full source paths in their assert messages, out of reach of the flag above.
// Same length, text only, so nothing in the program moves.
const exe = join(root, 'target', 'release', 'capyload.exe');
const bytes = readFileSync(exe);
const home = homedir() + '\\';
const nobody = homedir().replace(/[^\\]+$/, (n) => 'x'.repeat(n.length)) + '\\';
let hits = 0;
// assert() stores its file names as UTF-16.
for (const enc of ['utf8', 'utf16le']) {
  const [user, blank] = [Buffer.from(home, enc), Buffer.from(nobody, enc)];
  for (let i = bytes.indexOf(user); i >= 0; i = bytes.indexOf(user, i)) {
    blank.copy(bytes, i);
    hits++;
  }
}
writeFileSync(exe, bytes);
console.log(`removed ${hits} home folder paths`);
run('pnpm tauri bundle');

const name = `CapyLoad_${version}_x64-setup.exe`;
const dir = join(root, 'target', 'release', 'bundle', 'nsis');
const latest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {
      signature: readFileSync(join(dir, `${name}.sig`), 'utf8').trim(),
      url: `https://github.com/${REPO}/releases/download/v${version}/${name}`,
    },
  },
};
writeFileSync(join(dir, 'latest.json'), JSON.stringify(latest, null, 2));

// The extension on its own, for people who only need to reload it. Windows ships bsdtar, which writes zip.
const zip = join(dir, `CapyLoad-extension-${version}.zip`);
rmSync(zip, { force: true });
const tar = spawnSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-a', '-cf', zip, '-C', join(root, 'extension'), ...readdirSync(join(root, 'extension'))], { stdio: 'inherit' });
if (tar.status !== 0) process.exit(tar.status ?? 1);

// The site serves the extension itself and links straight to this release's installer.
const page = join(root, 'docs', 'download.html');
writeFileSync(page, downloadPage(readFileSync(page, 'utf8'), { version, appBytes: statSync(join(dir, name)).size, extBytes: statSync(zip).size }));
mkdirSync(join(root, 'docs', 'files'), { recursive: true });
copyFileSync(zip, join(root, 'docs', 'files', 'CapyLoad-extension.zip'));

console.log(`\nReady in ${dir}\nPublish with:\n  gh release create v${version} "${join(dir, name)}" "${join(dir, 'latest.json')}" "${zip}" --repo ${REPO} --title "CapyLoad ${version}" --notes "${notes}"`);
console.log('\nThen, only once that release is published: commit and push docs/. The download page now links to its installer, which does not exist before that.');
