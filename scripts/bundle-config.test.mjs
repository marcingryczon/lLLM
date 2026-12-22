import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bundleOverrides, userSetupName } from './bundle-config.mjs';

test('a plain build changes nothing in tauri.conf.json', () => {
  assert.deepEqual(bundleOverrides({ signed: true, codeSigning: null, user: false }), {});
});

test('without the updater key no updater artifacts are made', () => {
  assert.deepEqual(bundleOverrides({ signed: false, codeSigning: null, user: false }), {
    createUpdaterArtifacts: false,
  });
});

test('the per-user build installs for the current user, with no administrator prompt', () => {
  assert.deepEqual(bundleOverrides({ signed: true, codeSigning: null, user: true }), {
    windows: { nsis: { installMode: 'currentUser' } },
  });
});

test('per-user mode and code signing share the windows section', () => {
  const sign = { signCommand: 'sign %1' };
  assert.deepEqual(bundleOverrides({ signed: true, codeSigning: sign, user: true }), {
    windows: { signCommand: 'sign %1', nsis: { installMode: 'currentUser' } },
  });
});

test('the per-user installer is named apart from the per-machine one', () => {
  assert.equal(userSetupName('lLLM_1.7.3_x64-setup.exe'), 'lLLM_1.7.3_x64-setup-user.exe');
});
