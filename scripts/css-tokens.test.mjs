import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const SRC = new URL('../frontend/src/', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1');

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap(e => {
    const p = join(dir, e.name);
    if (e.isDirectory()) return e.name === 'generated' ? [] : files(p);
    return /\.(scss|css|ts|html)$/.test(e.name) && !e.name.endsWith('.spec.ts') ? [p] : [];
  });
}

// A `var(--x)` without a definition (and without a fallback) silently resolves to nothing —
// e.g. a dialog with `background: var(--missing)` renders transparent.
test('every CSS variable used in the frontend is defined', () => {
  const sources = files(SRC).map(f => [f, readFileSync(f, 'utf8')]);
  const defined = new Set(sources.flatMap(([, s]) => [...s.matchAll(/(--[a-z0-9-]+)\s*:/g)].map(m => m[1])));
  const missing = sources.flatMap(([f, s]) =>
    [...s.matchAll(/var\((--[a-z0-9-]+)\s*\)/g)]
      .filter(m => !defined.has(m[1]))
      .map(m => `${m[1]} in ${f.slice(SRC.length)}`),
  );
  assert.deepEqual(missing, []);
});

// Dark is the theme without `data-theme`, so it must not follow Windows: with a light Windows the
// browser's own controls (the clock of a time field, lists, scroll bars) came out dark on dark.
test('the browser draws its own controls in the theme of the app', () => {
  const tokens = readFileSync(join(SRC, 'styles/_tokens.scss'), 'utf8');
  const scheme = selector => tokens.slice(tokens.indexOf(`${selector} {`)).match(/color-scheme: ([^;]+);/)[1];
  assert.equal(scheme(':root'), 'dark');
  assert.equal(scheme(":root[data-theme='light']"), 'light');
});
