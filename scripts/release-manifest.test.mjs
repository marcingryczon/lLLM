import { test } from 'node:test';
import assert from 'node:assert/strict';
import { manifest, downloadUrl } from './release-manifest.mjs';

test('latest.json describes the signed Windows installer', () => {
  const m = manifest({
    version: '0.2.0',
    notes: 'Nowości',
    date: new Date('2026-12-05T10:00:00Z'),
    signature: 'SIG\n',
    url: 'https://nas.local/lllm/lLLM_0.2.0_x64-setup.exe',
  });
  assert.equal(m.version, '0.2.0');
  assert.equal(m.notes, 'Nowości');
  assert.equal(m.pub_date, '2026-12-05T10:00:00.000Z');
  assert.deepEqual(m.platforms, {
    'windows-x86_64': { signature: 'SIG', url: 'https://nas.local/lllm/lLLM_0.2.0_x64-setup.exe' },
  });
});

test('the installer address sits next to latest.json on the update server', () => {
  const f = 'lLLM_0.2.0_x64-setup.exe';
  assert.equal(downloadUrl('https://nas.local/lllm/', f), 'https://nas.local/lllm/lLLM_0.2.0_x64-setup.exe');
  assert.equal(downloadUrl('https://nas.local/lllm', f), 'https://nas.local/lllm/lLLM_0.2.0_x64-setup.exe');
  assert.equal(downloadUrl('http://10.0.0.5:8080/u/latest.json', f), 'http://10.0.0.5:8080/u/lLLM_0.2.0_x64-setup.exe');
  assert.equal(downloadUrl('http://host/my files/', 'a b.exe'), 'http://host/my%20files/a%20b.exe');
});
