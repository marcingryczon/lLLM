// Translation files (docs/DEVELOPMENT.md "Lokalizacja"): `frontend/src/i18n/<code>.json`, flat keys,
// `{param}` placeholders, plurals as `key.one/.few/.many/.other`. English is the reference.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const path = (rel) => new URL(rel, import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1');
const I18N = path('../frontend/src/i18n/');
const APP = path('../frontend/src/app/');
const PLURAL = /\.(zero|one|two|few|many|other)$/;

const read = (code) => JSON.parse(readFileSync(join(I18N, `${code}.json`), 'utf8'));
const codes = () => readdirSync(I18N).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5));

/** Plural forms count as one key: base key → every text of it. */
export function groups(dict) {
  const keys = Object.keys(dict);
  const map = new Map();
  for (const k of keys) {
    const base = PLURAL.test(k) && keys.includes(k.replace(PLURAL, '.other')) ? k.replace(PLURAL, '') : k;
    map.set(base, [...(map.get(base) ?? []), dict[k]]);
  }
  return map;
}
const params = (texts) => [...new Set(texts.flatMap((t) => [...t.matchAll(/\{(\w+)\}/g)].map((m) => m[1])))].sort();

function sources(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    if (e.isDirectory()) return e.name === 'generated' ? [] : sources(p);
    return /\.(ts|html)$/.test(e.name) && !e.name.endsWith('.spec.ts') ? [p] : [];
  });
}

test('every language in languages.ts has a file and every file is listed', () => {
  const listed = [...readFileSync(join(APP, 'core/i18n/languages.ts'), 'utf8').matchAll(/code: '([\w-]+)'/g)].map((m) => m[1]);
  assert.deepEqual([...listed].sort(), codes().sort());
});

test('every translation has exactly the keys of en.json, with the same {parameters}', () => {
  const en = groups(read('en'));
  for (const code of codes().filter((c) => c !== 'en')) {
    const other = groups(read(code));
    assert.deepEqual([...en.keys()].filter((k) => !other.has(k)), [], `${code}.json misses keys`);
    assert.deepEqual([...other.keys()].filter((k) => !en.has(k)), [], `${code}.json has keys en.json does not`);
    const wrong = [...en].filter(([k, texts]) => other.has(k) && params(texts).join() !== params(other.get(k)).join());
    assert.deepEqual(wrong.map(([k]) => k), [], `${code}.json: other {parameters} than en.json`);
  }
});

test('plural keys have an .other form in every file; no text is empty', () => {
  for (const code of codes()) {
    const dict = read(code);
    const noOther = Object.keys(dict).filter((k) => PLURAL.test(k) && !(k.replace(PLURAL, '.other') in dict));
    assert.deepEqual(noOther, [], `${code}.json`);
    assert.deepEqual(Object.keys(dict).filter((k) => !dict[k].trim()), [], `${code}.json empty texts`);
  }
});

test('every key used in the code exists in en.json', () => {
  const en = groups(read('en'));
  const used = sources(APP).flatMap((f) => {
    // examples in comments are not uses
    const s = readFileSync(f, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
    return [
      ...s.matchAll(/['"]([a-z][\w-]*(?:\.[\w-]+)+)['"]\s*\|\s*t\b/g),
      ...s.matchAll(/\bt\(\s*['"]([a-z][\w-]*(?:\.[\w-]+)+)['"]/g),
    ].map((m) => [m[1], f.slice(APP.length)]);
  });
  assert.deepEqual(
    used.filter(([k]) => !en.has(k)).map(([k, f]) => `${k} in ${f}`),
    [],
  );
});
