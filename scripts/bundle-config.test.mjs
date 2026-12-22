import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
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

// The hook removes a leftover per-user Start-menu shortcut. In a per-user install that is the
// shortcut just created, and switching to the "all users" context then sends the finish page's
// desktop shortcut to the public desktop, where a normal user cannot write.
test('the post-install cleanup is left out of the per-user installer', () => {
  const hooks = readFileSync(new URL('../src-tauri/windows/hooks.nsh', import.meta.url), 'utf8');
  const macro = hooks.slice(hooks.indexOf('!macro NSIS_HOOK_POSTINSTALL'));
  const guard = macro.indexOf('!if "${INSTALLMODE}" != "currentUser"');
  assert.ok(guard > 0 && guard < macro.indexOf('SetShellVarContext'));
  assert.ok(macro.indexOf('!endif') > macro.indexOf('SetShellVarContext all'));
});

test('the per-user installer is named apart from the per-machine one', () => {
  assert.equal(userSetupName('lLLM_1.7.3_x64-setup.exe'), 'lLLM_1.7.3_x64-setup-user.exe');
});
