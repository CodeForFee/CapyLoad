// Build a signed release: `pnpm release "what changed"`.
// Version comes from Cargo.toml (workspace). Uploading is a separate, deliberate step: the command is printed.
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const root = join(import.meta.dirname, '..');
const REPO = 'CodeForFee/CapyLoad';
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
console.log(`\nReady in ${dir}\nPublish with:\n  gh release create v${version} "${join(dir, name)}" "${join(dir, 'latest.json')}" "${zip}" --repo ${REPO} --title "CapyLoad ${version}" --notes "${notes}"`);
