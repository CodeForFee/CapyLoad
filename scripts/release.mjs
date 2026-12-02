// Build a signed release: `pnpm release "what changed"`.
// Version comes from Cargo.toml (workspace). Uploading is a separate, deliberate step: the command is printed.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const root = join(import.meta.dirname, '..');
const REPO = 'CodeForFee/CapyLoad-releases';
const version = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version = "([^"]+)"/m)[1];
const notes = process.argv[2] ?? '';
const key = join(homedir(), '.tauri', 'capyload.key');
if (!existsSync(key)) throw new Error(`signing key not found: ${key}`);

// Panic messages would otherwise carry this computer's user name and folders.
const flags = [[homedir(), '~'], [root, '.']].map(([a, b]) => `--remap-path-prefix=${a}=${b}`).join('\x1f');
const env = { ...process.env, TAURI_SIGNING_PRIVATE_KEY: readFileSync(key, 'utf8'), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: '', CARGO_ENCODED_RUSTFLAGS: flags };
delete env.TAURI_CONFIG;
const r = spawnSync('pnpm tauri build', { cwd: root, env, stdio: 'inherit', shell: true });
if (r.status !== 0) process.exit(r.status ?? 1);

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
console.log(`\nReady in ${dir}\nPublish with:\n  gh release create v${version} "${join(dir, name)}" "${join(dir, 'latest.json')}" --repo ${REPO} --title "CapyLoad ${version}" --notes "${notes}"`);
