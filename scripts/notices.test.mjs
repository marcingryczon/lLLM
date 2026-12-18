import { test } from 'node:test';
import assert from 'node:assert/strict';
import { shipped, noticesText, textsSection } from './notices.mjs';

const node = (id, deps) => ({
  id,
  deps: deps.map(([pkg, kind]) => ({ pkg, dep_kinds: [{ kind }] })),
});

test('only what the app links in counts, not test or build helpers', () => {
  const resolve = {
    root: 'app',
    nodes: [
      node('app', [
        ['serde', null],
        ['wiremock', 'dev'],
        ['cc', 'build'],
      ]),
      node('serde', [['serde_derive', null]]),
      node('serde_derive', []),
      node('wiremock', [['hyper', null]]),
      node('cc', []),
      node('hyper', []),
    ],
  };
  assert.deepEqual([...shipped(resolve)].sort(), ['serde', 'serde_derive']);
});

test('the notice names every license, then each part under it, with the OCR models', () => {
  const text = noticesText({
    crates: [
      {
        name: 'serde',
        version: '1.0.0',
        license: 'MIT OR Apache-2.0',
        repository: 'https://github.com/serde-rs/serde',
      },
      { name: 'ring', version: '0.17.0', license: null, repository: '' },
    ],
    packages: [
      {
        name: 'marked',
        version: '18.3.0',
        license: 'MIT',
        repository: 'https://github.com/markedjs/marked',
      },
    ],
  });
  assert.match(text, /^# /);
  assert.match(text, /## MIT OR Apache-2\.0\n\n- serde 1\.0\.0/);
  assert.match(text, /## MIT\n\n- marked 18\.3\.0 \(JavaScript\)/);
  assert.match(text, /## \(see the project\)\n\n- ring 0\.17\.0/);
  assert.match(text, /PP-OCRv6.*Apache-2\.0/s);
});

test('each license text is written once, under every part that ships it', () => {
  const mit = 'MIT License\n\nCopyright (c) Ktoś';
  const text = textsSection([
    { name: 'a', version: '1.0.0', texts: [mit] },
    { name: 'b', version: '2.0.0', texts: [mit, 'Apache License'] },
    { name: 'c', version: '3.0.0', texts: [] },
  ]);
  assert.equal(text.split(mit).length - 1, 1);
  assert.match(text, /### a 1\.0\.0, b 2\.0\.0\n\n```text\nMIT License/);
  assert.match(text, /### b 2\.0\.0\n\n```text\nApache License/);
});
