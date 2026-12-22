import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { dirSize, limitBytes, overLimit, findData, decide, main } from './target-gc.mjs';

test('dirSize adds up every file below a folder; a missing folder is 0', () => {
  const dir = mkdtempSync(join(tmpdir(), 'lllm-gc-'));
  try {
    mkdirSync(join(dir, 'a', 'b'), { recursive: true });
    writeFileSync(join(dir, 'x.bin'), Buffer.alloc(100));
    writeFileSync(join(dir, 'a', 'b', 'y.bin'), Buffer.alloc(23));
    assert.equal(dirSize(dir), 123);
    assert.equal(dirSize(join(dir, 'nie-ma')), 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the limit is 20 GB unless LLLM_TARGET_MAX_GB says otherwise', () => {
  assert.equal(limitBytes({}), 20 * 1024 ** 3);
  assert.equal(limitBytes({ LLLM_TARGET_MAX_GB: '12' }), 12 * 1024 ** 3);
  assert.equal(limitBytes({ LLLM_TARGET_MAX_GB: 'abc' }), 20 * 1024 ** 3);
  assert.equal(limitBytes({ LLLM_TARGET_MAX_GB: '0' }), Infinity); // 0 = never clean
});

test('cleaning starts only above the limit', () => {
  assert.equal(overLimit(10, 20), false);
  assert.equal(overLimit(20, 20), false);
  assert.equal(overLimit(21, 20), true);
});

/** A crate folder with a build folder holding what an app run from target/release leaves there. */
function crateWithData({ data = true } = {}) {
  const crate = mkdtempSync(join(tmpdir(), 'lllm-gc-crate-'));
  const release = join(crate, 'target', 'release');
  mkdirSync(join(release, 'deps'), { recursive: true });
  writeFileSync(join(release, 'deps', 'big.rlib'), Buffer.alloc(4096));
  if (data) {
    mkdirSync(join(release, 'memory'), { recursive: true });
    mkdirSync(join(release, 'backups'), { recursive: true });
    writeFileSync(join(release, 'lLLM.db'), 'db');
    writeFileSync(join(release, 'config.json'), '{}');
    writeFileSync(join(release, 'memory', 'notatka.md'), '# Notatka');
    writeFileSync(join(release, 'backups', 'lLLM-2026-12-18-1200.zip'), 'zip');
  }
  return crate;
}

function recorder() {
  const runs = [];
  const lines = [];
  return { runs, lines, run: (cmd, args) => (runs.push([cmd, ...args]), 0), log: (l) => lines.push(l) };
}

test('findData lists the data an app left in the build folder', () => {
  const crate = crateWithData();
  try {
    const found = findData(join(crate, 'target')).map((p) => p.slice(crate.length + 1).replaceAll('\\', '/'));
    assert.deepEqual(found.sort(), [
      'target/release/backups',
      'target/release/config.json',
      'target/release/lLLM.db',
      'target/release/memory',
    ]);
    assert.deepEqual(findData(join(crate, 'nie-ma')), []);
  } finally {
    rmSync(crate, { recursive: true, force: true });
  }
});

test('check only reports the size, even far above the limit, and never cleans', () => {
  const crate = crateWithData();
  try {
    for (const env of [{ LLLM_TARGET_MAX_GB: '0.000001' }, {}]) {
      const r = recorder();
      assert.equal(main({ crate, env, argv: [], run: r.run, log: r.log }), 0);
      assert.deepEqual(r.runs, []);
    }
    const r = recorder();
    main({ crate, env: { LLLM_TARGET_MAX_GB: '0.000001' }, argv: [], run: r.run, log: r.log });
    assert.match(r.lines.join('\n'), /clean:rust/, 'above the limit it points to the explicit clean');
  } finally {
    rmSync(crate, { recursive: true, force: true });
  }
});

test('the explicit clean refuses while data sits in the build folder and names where', () => {
  const crate = crateWithData();
  try {
    const r = recorder();
    assert.equal(main({ crate, env: {}, argv: ['--force'], run: r.run, log: r.log }), 1);
    assert.deepEqual(r.runs, []);
    const text = r.lines.join('\n');
    assert.ok(text.includes(join(crate, 'target', 'release', 'lLLM.db')), text);
    assert.ok(text.includes(join(crate, 'target', 'release', 'memory')), text);
  } finally {
    rmSync(crate, { recursive: true, force: true });
  }
});

test('the explicit clean runs cargo clean when the build folder holds no data', () => {
  const crate = crateWithData({ data: false });
  try {
    const r = recorder();
    assert.equal(main({ crate, env: {}, argv: ['--force'], run: r.run, log: r.log }), 0);
    assert.deepEqual(r.runs, [['cargo', 'clean']]);
  } finally {
    rmSync(crate, { recursive: true, force: true });
  }
});

test('decide: check reports, force cleans only without data', () => {
  assert.deepEqual(decide({ size: 50, limit: 10, force: false, data: [] }), { action: 'report', over: true });
  assert.deepEqual(decide({ size: 5, limit: 10, force: false, data: ['x'] }), { action: 'report', over: false });
  assert.deepEqual(decide({ size: 5, limit: 10, force: true, data: ['x'] }), { action: 'refuse' });
  assert.deepEqual(decide({ size: 5, limit: 10, force: true, data: [] }), { action: 'clean' });
});

test('--auto above the limit drops incremental, and debug/fast only without data', () => {
  for (const data of [true, false]) {
    const crate = crateWithData({ data });
    const file = (path) => join(crate, 'target', path);
    try {
      for (const dir of ['debug/incremental', 'fast']) {
        mkdirSync(file(dir), { recursive: true });
        writeFileSync(file(`${dir}/x`), Buffer.alloc(4096));
      }
      const r = recorder();
      main({ crate, env: { TARGET_MAX_GB: '0.000001' }, argv: ['--auto'], run: r.run, log: r.log });
      assert.equal(existsSync(file('debug/incremental')), false);
      assert.equal(existsSync(file('fast')), data);
      assert.equal(existsSync(file('release/deps/big.rlib')), true);
      assert.deepEqual(r.runs, []);
    } finally {
      rmSync(crate, { recursive: true, force: true });
    }
  }
});
