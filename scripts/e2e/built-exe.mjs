// Which lLLM.exe the window tests run, and a check that it was built from the sources as they are
// now: after a build that failed (out of memory, say) the old exe is still there and would be
// tested as if it were new.
import { existsSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

/** What the exe is built from (generated files and build output left out). */
const SOURCES = ['src-tauri/src', 'src-tauri/locales', 'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json', 'frontend/src'];
// `generated` = TypeScript written again by every `cargo test`, same content: not a change.
const SKIP = new Set(['node_modules', 'target', 'dist', '.angular', 'generated']);

/** The newest file under `path`: [file, mtimeMs]. */
function newest(path) {
  if (!existsSync(path)) return null;
  const info = statSync(path);
  if (!info.isDirectory()) return [path, info.mtimeMs];
  let best = null;
  for (const entry of readdirSync(path, { withFileTypes: true })) {
    if (SKIP.has(entry.name)) continue;
    const found = newest(join(path, entry.name));
    if (found && (!best || found[1] > best[1])) best = found;
  }
  return best;
}

/**
 * The exe to test: `LLLM_EXE`, else the one `npm run app:build` makes (target/fast). Throws when it
 * is missing or older than a source file.
 */
export function builtExe(root, env = process.env) {
  const exe = env.LLLM_EXE || join(root, 'src-tauri', 'target', 'fast', 'lLLM.exe');
  if (!existsSync(exe)) throw new Error(`No built app at ${exe}. Run first: npm run app:build`);
  const built = statSync(exe).mtimeMs;
  for (const source of SOURCES) {
    const found = newest(join(root, source));
    if (found && found[1] > built) {
      throw new Error(
        `${exe} is older than ${relative(root, found[0])}: the last build did not finish. Run: npm run app:build`,
      );
    }
  }
  return exe;
}
