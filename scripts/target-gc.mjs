// Watches src-tauri/target: cargo never deletes old build artifacts (incremental sessions, test
// binaries of earlier versions), so the folder only grows.
// The npm build and test scripts run it with `--auto`: above the limit (20 GB, or TARGET_MAX_GB /
// LLLM_TARGET_MAX_GB; 0 = never) it deletes the incremental caches, then the debug and fast
// builds. Those two stay when lLLM data sits in the folder: a copy started from target\release or
// target\debug by an older lLLM kept its database, settings and notes there.
// `npm run clean:rust` (`--force`) runs `cargo clean`, but refuses while such data sits in the
// folder and names where it is, so nothing of the user's goes with the build.
import { spawnSync } from 'node:child_process';
import { readdirSync, lstatSync, rmSync } from 'node:fs';
import { join, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const GB = 1024 ** 3;
const DEFAULT_GB = 20;

/** Names an lLLM data folder holds (config.rs `data_dir`): database, settings, notes, copies. */
export const DATA_NAMES = ['lLLM.db', 'config.json', 'memory', 'backups'];

/** Bytes of every file below `dir` (links not followed); 0 when it does not exist. */
export function dirSize(dir) {
  let total = 0;
  let entries;
  try {
    entries = readdirSync(dir, { withFileTypes: true });
  } catch {
    return 0;
  }
  for (const e of entries) {
    const p = join(dir, e.name);
    if (e.isDirectory()) total += dirSize(p);
    else if (e.isFile()) total += lstatSync(p).size;
  }
  return total;
}

/** The size above which `check` suggests cleaning. */
export function limitBytes(env) {
  const value = env.LLLM_TARGET_MAX_GB || env.TARGET_MAX_GB;
  const gb = Number(value);
  if (!value || !Number.isFinite(gb) || gb < 0) {
    return DEFAULT_GB * GB;
  }
  return gb === 0 ? Infinity : gb * GB;
}

export function overLimit(size, limit) {
  return size > limit;
}

function names(dir) {
  try {
    return readdirSync(dir, { withFileTypes: true });
  } catch {
    return [];
  }
}

/**
 * lLLM data inside the build folder: in a profile folder (`target/release`) or one level deeper
 * (`target/<triple>/release`) — where an app run from there keeps it.
 */
export function findData(target) {
  const found = [];
  const look = (dir, depth) => {
    for (const e of names(dir)) {
      const p = join(dir, e.name);
      if (DATA_NAMES.includes(e.name)) found.push(p);
      else if (e.isDirectory() && depth > 0) look(p, depth - 1);
    }
  };
  for (const e of names(target)) if (e.isDirectory()) look(join(target, e.name), 1);
  return found;
}

/** Above the limit: incremental caches first (never data), then debug and fast when no data. */
export function trim({ target, limit, data, log }) {
  let size = dirSize(target);
  const triples = names(target).filter((e) => e.isDirectory() && e.name.split('-').length > 2);
  const roots = [target, ...triples.map((e) => join(target, e.name))];
  const profiles = (list) => roots.flatMap((root) => list.map((name) => join(root, name)));
  const steps = [profiles(['debug', 'fast', 'release']).map((dir) => join(dir, 'incremental'))];
  if (data.length === 0) steps.push(profiles(['debug', 'fast', 'flycheck0', 'flycheck1', 'tmp']));
  for (const step of steps) {
    if (size <= limit) break;
    for (const dir of step) {
      try {
        rmSync(dir, { recursive: true, force: true });
      } catch (error) {
        log(`src-tauri/target: nie usunięto ${dir} (${error.code})`);
      }
    }
    const after = dirSize(target);
    log(`src-tauri/target: ${(size / GB).toFixed(1)} GB -> ${(after / GB).toFixed(1)} GB`);
    size = after;
  }
  return 0;
}

/** What to do: `check` only reports; the explicit clean refuses while data is there. */
export function decide({ size, limit, force, data }) {
  if (!force) return { action: 'report', over: overLimit(size, limit) };
  return data.length > 0 ? { action: 'refuse' } : { action: 'clean' };
}

/** The script, with the command runner and the output given (tests record instead of running). */
export function main({ crate, env, argv, run, log }) {
  const target = join(crate, 'target');
  const size = dirSize(target);
  const limit = limitBytes(env);
  const force = argv.includes('--force');
  const shown = (size / GB).toFixed(1);
  const data = findData(target);
  if (argv.includes('--auto')) return trim({ target, limit, data, log });
  const plan = decide({ size, limit, force, data });
  if (plan.action === 'clean') {
    log(`src-tauri/target: ${shown} GB — cargo clean`);
    return run('cargo', ['clean']);
  }
  if (plan.action === 'refuse') {
    log(`src-tauri/target: ${shown} GB — NIE czyszczę: w folderze kompilacji są dane lLLM:`);
    for (const p of data) log(`  ${p}`);
    log('Przenieś je (lub zaimportuj w lLLM, które teraz trzyma dane w %LOCALAPPDATA%\\lLLM-dev) i usuń stąd, potem powtórz.');
    return 1;
  }
  log(`src-tauri/target: ${shown} GB (limit ${limit === Infinity ? 'wyłączony' : `${limit / GB} GB`})`);
  if (plan.over) log(`  powyżej limitu — zwolnij miejsce: npm run clean:rust`);
  if (data.length > 0) log(`  uwaga: dane lLLM w folderze kompilacji: ${data.join(', ')}`);
  return 0;
}

const self = fileURLToPath(import.meta.url).toLowerCase();
if (process.argv[1] && resolve(process.argv[1]).toLowerCase() === self) {
  const crate = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri');
  const run = (cmd, args) => spawnSync(cmd, args, { cwd: crate, stdio: 'inherit', shell: true }).status ?? 1;
  process.exit(main({ crate, env: process.env, argv: process.argv.slice(2), run, log: console.log }));
}
