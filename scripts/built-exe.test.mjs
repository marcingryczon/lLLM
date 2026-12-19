// The window tests run the built exe: one older than the sources (a build that failed, e.g. out
// of memory) must be refused, never tested as if it were new.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { builtExe } from './e2e/built-exe.mjs';

function tree() {
  const root = mkdtempSync(join(tmpdir(), 'lllm-exe-'));
  for (const dir of ['src-tauri/src', 'src-tauri/locales', 'frontend/src/app', 'src-tauri/target/fast']) {
    mkdirSync(join(root, dir), { recursive: true });
  }
  writeFileSync(join(root, 'src-tauri/src/lib.rs'), 'fn main() {}');
  writeFileSync(join(root, 'frontend/src/app/app.ts'), 'x');
  return root;
}
const at = (file, seconds) => utimesSync(file, seconds, seconds);

test('an exe newer than every source is used', () => {
  const root = tree();
  try {
    const exe = join(root, 'src-tauri/target/fast/lLLM.exe');
    writeFileSync(exe, 'exe');
    at(join(root, 'src-tauri/src/lib.rs'), 1000);
    at(join(root, 'frontend/src/app/app.ts'), 1000);
    at(exe, 2000);
    assert.equal(builtExe(root), exe);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('a missing exe or one older than a Rust or Angular source is refused, naming the file', () => {
  const root = tree();
  try {
    assert.throws(() => builtExe(root), /npm run app:build/);
    const exe = join(root, 'src-tauri/target/fast/lLLM.exe');
    writeFileSync(exe, 'exe');
    at(exe, 2000);
    at(join(root, 'src-tauri/src/lib.rs'), 3000);
    assert.throws(() => builtExe(root), /lib\.rs/);
    at(join(root, 'src-tauri/src/lib.rs'), 1000);
    at(join(root, 'frontend/src/app/app.ts'), 3000);
    assert.throws(() => builtExe(root), /app\.ts/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('LLLM_EXE names another build (the release exe) and is checked the same way', () => {
  const root = tree();
  try {
    const release = join(root, 'src-tauri/target/release');
    mkdirSync(release, { recursive: true });
    const exe = join(release, 'lLLM.exe');
    writeFileSync(exe, 'exe');
    at(join(root, 'src-tauri/src/lib.rs'), 1000);
    at(join(root, 'frontend/src/app/app.ts'), 1000);
    at(exe, 2000);
    assert.equal(builtExe(root, { LLLM_EXE: exe }), exe);
    at(exe, 500);
    assert.throws(() => builtExe(root, { LLLM_EXE: exe }), /older/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
