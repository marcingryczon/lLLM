// Keeps src-tauri/target from eating the disk: cargo never deletes old build artifacts
// (incremental sessions, test binaries of earlier versions), so the folder only grows.
// Run by `npm run check` (and `npm run clean:rust` cleans unconditionally): above the limit
// (30 GB, or LLLM_TARGET_MAX_GB; 0 = never) it runs `cargo clean` — the next build is a full one.
import { spawnSync } from 'node:child_process';
import { readdirSync, lstatSync } from 'node:fs';
import { join, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const GB = 1024 ** 3;
const DEFAULT_GB = 30;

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

/** The size above which the build folder is cleaned. */
export function limitBytes(env) {
  const gb = Number(env.LLLM_TARGET_MAX_GB);
  if (env.LLLM_TARGET_MAX_GB === undefined || env.LLLM_TARGET_MAX_GB === '' || !Number.isFinite(gb) || gb < 0) {
    return DEFAULT_GB * GB;
  }
  return gb === 0 ? Infinity : gb * GB;
}

export function overLimit(size, limit) {
  return size > limit;
}

const self = fileURLToPath(import.meta.url).toLowerCase();
if (process.argv[1] && resolve(process.argv[1]).toLowerCase() === self) {
  const crate = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri');
  const size = dirSize(join(crate, 'target'));
  const limit = limitBytes(process.env);
  const force = process.argv.includes('--force');
  const shown = (size / GB).toFixed(1);
  if (force || overLimit(size, limit)) {
    console.log(`src-tauri/target: ${shown} GB — cargo clean`);
    const r = spawnSync('cargo', ['clean'], { cwd: crate, stdio: 'inherit', shell: true });
    process.exit(r.status ?? 1);
  }
  console.log(`src-tauri/target: ${shown} GB (limit ${limit === Infinity ? 'wyłączony' : `${limit / GB} GB`})`);
}
