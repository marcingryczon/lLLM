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
  // keys kept in data (tab labels, roles…) are plain literals starting with a known namespace
  const spaces = [...new Set([...en.keys()].map((k) => k.split('.')[0]))].join('|');
  const held = new RegExp(`['"]((?:${spaces})\\.[a-z][\\w-]*(?:\\.[\\w-]+)*)['"]`, 'g');
  const used = sources(APP).flatMap((f) => {
    // examples in comments are not uses
    const s = readFileSync(f, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
    return [
      ...s.matchAll(/['"]([a-z][\w-]*(?:\.[\w-]+)+)['"]\s*\|\s*t\b/g),
      ...s.matchAll(/\bt\(\s*['"]([a-z][\w-]*(?:\.[\w-]+)+)['"]/g),
      ...[...s.matchAll(held)].filter((m) => !/[-.]$/.test(m[1])), // 'plan.status-' + x is a prefix
    ].map((m) => [m[1], f.slice(APP.length)]);
  });
  assert.deepEqual(
    used.filter(([k]) => !en.has(k)).map(([k, f]) => `${k} in ${f}`),
    [],
  );
});

// Text a translator never sees: technical names, examples of input, symbols.
const UNTRANSLATED = new Set([
  'lLLM', 'JSON', 'MCP', 'Ctrl K', 'Top P', 'Min P', 'Seed', 'Repetition penalty', 'reasoning_effort',
  'mcpServers', 'npx', 'http://localhost:8080', 'http://127.0.0.1:8443/mcp', 'https://nas.local/lllm/',
  'low, medium, high', 'GITHUB_TOKEN=ghp_…', 'tok/s', 'tok', 'OK', 'Transport',
]);
// Polish strings code compares with, not shows: the backend's own texts (until step 3 moves them).
const BACKEND_TEXTS = ['przerwane przez użytkownika'];
const LETTERS = /[A-Za-zĄĆĘŁŃÓŚŹŻąćęłńóśźż]{2,}/;

/** Texts of a template a user reads that do not come from the translation files. */
export function untranslated(template) {
  const found = [];
  const bare = template.replace(/<!--[\s\S]*?-->/g, '').replace(/<(svg|code|kbd|pre)\b[\s\S]*?<\/\1>/g, '');
  for (const m of bare.matchAll(/>([^<>]*)</g)) {
    const text = m[1]
      .replace(/\{\{[\s\S]*?\}\}/g, ' ')
      .replace(/@(?:else\s+if|if|for|switch|case|defer)\s*\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)\s*\{/g, ' ')
      .replace(/@let\b[^;]*;/g, ' ')
      .replace(/@(?:else|empty|default|defer)\s*\{/g, ' ')
      .replace(/&\w+;/g, ' ')
      .replace(/[{}]/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
    if (LETTERS.test(text) && !UNTRANSLATED.has(text) && !/^lLLM\b/.test(text)) found.push(text);
  }
  for (const m of bare.matchAll(/\s(aria-label|title|placeholder|alt|confirmLabel|message|heading|label)="([^"]*)"/g))
    if (LETTERS.test(m[2]) && !UNTRANSLATED.has(m[2]) && !/^(D:|-y|np\.)/.test(m[2])) found.push(`${m[1]}="${m[2]}"`);
  return found;
}

test('untranslated() finds text nodes and attributes, not bindings or technical names', () => {
  assert.deepEqual(
    untranslated(`<p>Zapisz</p><b>{{ 'a.b' | t }}</b><i aria-label="Zamknij"></i>
      <span [title]="'x.y' | t">@if (a) {Top P}</span><kbd>Ctrl K</kbd>`),
    ['Zapisz', 'aria-label="Zamknij"'],
  );
});

test('no UI text is left in templates or Polish strings in code — it goes to the translation files', () => {
  const left = sources(APP).flatMap((f) => {
    const s = readFileSync(f, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
    const rel = f.slice(APP.length).replace(/\\/g, '/');
    const templates = f.endsWith('.html') ? [s] : [...s.matchAll(/template: `([\s\S]*?)`,/g)].map((m) => m[1]);
    const texts = templates.flatMap(untranslated);
    if (f.endsWith('.ts') && !rel.endsWith('chat/find.ts'))
      for (const m of s.replace(/template: `[\s\S]*?`,/g, '').matchAll(/(['`])((?:(?!\1)[^\n\\]|\\.)*[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ](?:(?!\1)[^\n\\]|\\.)*)\1/g))
        if (!BACKEND_TEXTS.some((b) => m[2].includes(b))) texts.push(m[2]);
    return texts.map((t) => `${rel}: ${t}`);
  });
  assert.deepEqual(left, []);
});
