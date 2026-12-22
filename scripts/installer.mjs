// `npm run installer`: builds the NSIS installer (on macOS: the .app and .dmg). With the updater key
// (%USERPROFILE%\.tauri\lllm-updater.key, or TAURI_SIGNING_PRIVATE_KEY) the installer is signed
// and `latest.json` is written next to it — copy both to the update server.
// The download address in latest.json: `--base <url>` or LLLM_UPDATE_BASE (the folder on the
// server that holds latest.json). Release notes ("Co nowego" after the update): the `## <version>`
// section of CHANGELOG.md, or `--notes "<text>"`.
// Code signing of the Windows build: LLLM_SIGN_THUMBPRINT or LLLM_SIGN_COMMAND (scripts/signing.mjs).
// `--user`: a per-user installer for work (no UAC, installs to %LOCALAPPDATA%\lLLM, `…-setup-user.exe`).
// THIRD-PARTY-NOTICES.md is written again first (scripts/notices.mjs) and goes next to lLLM.exe.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { manifest, downloadUrl, notesFor } from './release-manifest.mjs';
import { writeNotices } from './notices.mjs';
import { windowsSigning } from './signing.mjs';
import { bundleOverrides, userSetupName } from './bundle-config.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const arg = name => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : undefined;
};

const env = { ...process.env };
const keyFile = join(homedir(), '.tauri', 'lllm-updater.key');
if (!env.TAURI_SIGNING_PRIVATE_KEY && existsSync(keyFile)) {
  env.TAURI_SIGNING_PRIVATE_KEY = readFileSync(keyFile, 'utf8').trim();
  env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ??= '';
}
const signed = Boolean(env.TAURI_SIGNING_PRIVATE_KEY);
if (!signed) {
  console.warn(`Brak klucza aktualizacji (${keyFile}) — instalator bez podpisu i bez latest.json.`);
}

writeNotices();
const cli = join(root, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
const mac = process.platform === 'darwin';
const args = [cli, 'build', '--bundles', mac ? 'app,dmg' : 'nsis'];
const codeSigning = mac ? null : windowsSigning(env);
console.log(codeSigning ? 'Podpis kodu: tak.' : 'Podpis kodu: nie (LLLM_SIGN_THUMBPRINT / LLLM_SIGN_COMMAND).');
const user = process.argv.includes('--user');
const extra = bundleOverrides({ signed, codeSigning, user });
if (Object.keys(extra).length) args.push('--config', JSON.stringify({ bundle: extra }));
const build = spawnSync(process.execPath, args, { cwd: root, env, stdio: 'inherit' });
if (build.status !== 0) process.exit(build.status ?? 1);
if (mac) {
  // No auto-update manifest for macOS yet: the .dmg is copied by hand.
  const dmg = join(root, 'src-tauri', 'target', 'release', 'bundle', 'dmg');
  console.log(`\nInstalator macOS: ${dmg}`);
  process.exit(0);
}
if (user) {
  // Working installer: per-user (no UAC), named apart; it never goes to the update server.
  const conf = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'));
  const dir = join(root, 'src-tauri', 'target', 'release', 'bundle', 'nsis');
  const file = `${conf.productName}_${conf.version}_x64-setup.exe`;
  copyFileSync(join(dir, file), join(dir, userSetupName(file)));
  console.log(`\nInstalator dla bieżącego użytkownika (bez UAC): ${join(dir, userSetupName(file))}`);
  process.exit(0);
}
if (!signed) process.exit(0);

const conf = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'));
const file = `${conf.productName}_${conf.version}_x64-setup.exe`;
const dir = join(root, 'src-tauri', 'target', 'release', 'bundle', 'nsis');
const base = arg('base') ?? env.LLLM_UPDATE_BASE;
if (!base) {
  console.warn('Bez --base <adres folderu na serwerze> (lub LLLM_UPDATE_BASE) latest.json nie powstanie.');
  process.exit(0);
}
const latest = manifest({
  version: conf.version,
  notes: arg('notes') ?? changelogNotes(conf.version),
  signature: readFileSync(join(dir, `${file}.sig`), 'utf8'),
  url: downloadUrl(base, file),
});
writeFileSync(join(dir, 'latest.json'), JSON.stringify(latest, null, 2) + '\n');
console.log(`\nAktualizacja ${conf.version}: skopiuj na serwer (${base})\n  ${join(dir, file)}\n  ${join(dir, 'latest.json')}`);

function changelogNotes(version) {
  const file = join(root, 'CHANGELOG.md');
  return existsSync(file) ? notesFor(readFileSync(file, 'utf8'), version) : '';
}
