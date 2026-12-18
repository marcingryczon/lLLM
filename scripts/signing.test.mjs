import { test } from 'node:test';
import assert from 'node:assert/strict';
import { windowsSigning } from './signing.mjs';

test('without certificate settings the installer builds unsigned, as before', () => {
  assert.equal(windowsSigning({}), null);
});

test('a certificate in the Windows store is named by its thumbprint', () => {
  assert.deepEqual(windowsSigning({ LLLM_SIGN_THUMBPRINT: ' a1 B2:c3 ' }), {
    certificateThumbprint: 'A1B2C3',
    digestAlgorithm: 'sha256',
  });
});

test('a signing command (a cloud service, a token) gets the file as %1', () => {
  const cmd = 'trusted-signing-cli -e https://weu.codesigning.azure.net -a konto -c profil %1';
  assert.deepEqual(windowsSigning({ LLLM_SIGN_COMMAND: cmd, LLLM_SIGN_THUMBPRINT: 'AB' }), {
    signCommand: cmd,
  });
  assert.throws(() => windowsSigning({ LLLM_SIGN_COMMAND: 'signtool sign' }), /%1/);
});
