import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { dirSize, limitBytes, overLimit } from './target-gc.mjs';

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

test('the limit is 30 GB unless LLLM_TARGET_MAX_GB says otherwise', () => {
  assert.equal(limitBytes({}), 30 * 1024 ** 3);
  assert.equal(limitBytes({ LLLM_TARGET_MAX_GB: '12' }), 12 * 1024 ** 3);
  assert.equal(limitBytes({ LLLM_TARGET_MAX_GB: 'abc' }), 30 * 1024 ** 3);
  assert.equal(limitBytes({ LLLM_TARGET_MAX_GB: '0' }), Infinity); // 0 = never clean
});

test('cleaning starts only above the limit', () => {
  assert.equal(overLimit(10, 20), false);
  assert.equal(overLimit(20, 20), false);
  assert.equal(overLimit(21, 20), true);
});
