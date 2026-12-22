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

// JSON.parse keeps the last of two equal keys without a word, so a new text can replace another.
export const duplicateKeys = (raw) => {
  const seen = new Set();
  return [...raw.matchAll(/^\s*"([^"]+)"\s*:/gm)].map((m) => m[1]).filter((k) => seen.has(k) || !seen.add(k));
};

test('no translation file has a key twice', () => {
  assert.deepEqual(duplicateKeys('{\n  "a": "1",\n  "b": "2",\n  "a": "3"\n}'), ['a'], 'the check itself');
  for (const code of codes()) {
    assert.deepEqual(duplicateKeys(readFileSync(join(I18N, `${code}.json`), 'utf8')), [], `${code}.json`);
  }
  for (const f of readdirSync(LOCALES).filter((f) => f.endsWith('.json'))) {
    assert.deepEqual(duplicateKeys(readFileSync(join(LOCALES, f), 'utf8')), [], `locales/${f}`);
  }
});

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
  'lLLM', '.agents', 'JSON', 'MCP', 'Ctrl K', 'Top P', 'Min P', 'Seed', 'Repetition penalty', 'reasoning_effort',
  'mcpServers', 'npx', 'http://localhost:8080', 'http://127.0.0.1:8443/mcp', 'https://nas.local/lllm/',
  'low, medium, high', 'GITHUB_TOKEN=ghp_…', 'tok/s', 'tok', 'OK', 'Transport', 'keepass.exe',
  'http://127.0.0.1:8000', 'whisper-1',
]);
const LETTERS = /[A-Za-zĄĆĘŁŃÓŚŹŻąćęłńóśźż]{2,}/;
// Polish: its letters, or common words and endings a Polish text without them still has.
const POLISH = new RegExp(
  '[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ„]|(?<![\\w-])(?:nie|jest|lub|oraz|dla|przez|albo|tylko|brak|nowa|nowy|rozmowa|plik|pliku|' +
    'katalog|folder[uy]|zapisz|zamknij|podzadanie|zadanie|polecenie|serwer[ay]?|adres|nazwa|sesja|zmian[ay]?|' +
    'wynik|kod|wyjścia|tytuł|przerwano|zapisany|zrobione|instrukcje|modeli|uruchomiony|okno|kopia|teraz|' +
    'wszystko|kroki?|podglad|wygasl)(?![\\w-])|\\b[a-z]{3,}(?:anie|enie|ych)\\b',
  'i',
);

test('POLISH tells Polish texts from English ones', () => {
  for (const pl of ['Podzadanie: ', 'uruchamianie…', 'Nowa rozmowa', 'Brak zmian.', 'Sesja jest pusta.', 'Przerwano.'])
    assert.ok(POLISH.test(pl), pl);
  for (const en of ['Subtask: ', 'starting…', 'New chat', 'No changes.', 'The session is empty.', 'nie-'])
    assert.ok(!POLISH.test(en), en);
});

test('the English files are English (no Polish left by a copied key)', () => {
  const files = [join(I18N, 'en.json'), path('../src-tauri/locales/en.json')];
  const polish = files.flatMap((f) =>
    Object.entries(JSON.parse(readFileSync(f, 'utf8')))
      .filter(([, text]) => POLISH.test(text))
      .map(([key, text]) => `${key}: ${text}`),
  );
  assert.deepEqual(polish, []);
});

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
    // string literals in bindings of templates, and in code
    const code = f.endsWith('.html') ? s : s.replace(/template: `([\s\S]*?)`,/g, (_, tpl) => tpl.replace(/"/g, ' '));
    if (!rel.endsWith('chat/find.ts'))
      for (const m of code.matchAll(/(['`])((?:(?!\1)[^\n\\]|\\.)*)\1/g))
        if (POLISH.test(m[2]) && !/^[a-z][\w-]*(\.[\w-]+)+$/.test(m[2])) texts.push(m[2]);
    return texts.map((t) => `${rel}: ${t}`);
  });
  assert.deepEqual(left, []);
});

// Backend (Rust): `src-tauri/locales/<code>.json` (parity of keys and parameters: `i18n.rs` tests).
const RUST = path('../src-tauri/src/');
const LOCALES = path('../src-tauri/locales/');

function rustSources(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    return e.isDirectory() ? rustSources(p) : e.name.endsWith('.rs') ? [p] : [];
  });
}

/** String literals of Rust code outside `#[cfg(test)]` modules, with their line: `[{ line, text }]`. */
export function rustStrings(src) {
  src = src.replace(/\r\n/g, '\n');
  const out = [];
  let line = 1;
  let testDepth = 0; // > 0 inside a test module: braces still open there
  let testNext = false; // `#[cfg(test)]` seen, its `mod … {` not yet
  for (let i = 0; i < src.length; i++) {
    const c = src[i];
    if (c === '#' && src.startsWith('#[cfg(test)]', i)) testNext = /^#\[cfg\(test\)\]\s*(pub(\(crate\))? )?mod /.test(src.slice(i, i + 60));
    if (c === '{' && (testDepth > 0 || testNext)) {
      testDepth++;
      testNext = false;
    } else if (c === '}' && testDepth > 0) testDepth--;
    const keep = (text, at) => testDepth === 0 && out.push({ line: at, text });
    if (c === '\n') line++;
    else if (c === '/' && src[i + 1] === '/') while (i + 1 < src.length && src[i + 1] !== '\n') i++;
    else if (c === "'") {
      const m = /^'(\\.|[^'\\])'/.exec(src.slice(i, i + 6)); // a char literal, not a lifetime
      if (m) i += m[0].length - 1;
    } else if (c === 'r' && /^r#*"/.test(src.slice(i, i + 4)) && !/\w/.test(src[i - 1] ?? '')) {
      const hashes = /^r(#*)"/.exec(src.slice(i))[1];
      const end = src.indexOf('"' + hashes, i + 2 + hashes.length);
      const text = src.slice(i + 2 + hashes.length, end);
      keep(text, line);
      line += text.split('\n').length - 1;
      i = end + hashes.length;
    } else if (c === '"') {
      const start = line;
      let text = '';
      for (i++; i < src.length && src[i] !== '"'; i++) {
        if (src[i] === '\n') line++;
        if (src[i] === '\\') {
          if (src[i + 1] === '\n') line++;
          text += src[i] + src[++i];
        } else text += src[i];
      }
      keep(text, start);
    }
  }
  return out;
}

test('rustStrings() reads literals outside tests, with escapes, raw strings and chars', () => {
  const src = 'let a = "jeden \\"x\\"";\nlet c = \'"\';\nlet r = r#"dwa "b""#;\n// "komentarz"\n' +
    'fn f<\'a>() {}\n#[cfg(test)]\nmod small { fn x() { "w teście {" } }\nlet b = "po";\n' +
    '#[cfg(test)]\npub(crate) mod tests { "test" }';
  assert.deepEqual(rustStrings(src).map((s) => s.text), ['jeden \\"x\\"', 'dwa "b"', 'po']);
});

test('every key used by the backend (tr!) exists in locales/en.json', () => {
  const en = groups(JSON.parse(readFileSync(join(LOCALES, 'en.json'), 'utf8')));
  const used = rustSources(RUST).filter((f) => !f.endsWith("i18n.rs")).flatMap((f) =>
    [...readFileSync(f, 'utf8').matchAll(/\btr!\(\s*"([^"]+)"/g)].map((m) => [m[1], f.slice(RUST.length)]),
  );
  assert.ok(used.length > 0);
  assert.deepEqual(used.filter(([k]) => !en.has(k)).map(([k, f]) => `${k} in ${f}`), []);
});

// Polish the backend keeps on purpose: it reads it (older data, model output), never shows it.
const RUST_POLISH = [
  "UPDATE sessions SET forked = 1 WHERE title LIKE '% · gałąź'", // branches made before `forked`
  'Tytuł:', // a label models put before a title (title.rs strips it in any language)
  'jest', // the test runner's name (project_mode.rs), a Polish word to this check
];

test('no Polish text is left in the backend — it goes to locales/<code>.json', () => {
  const left = rustSources(RUST).flatMap((f) =>
    rustStrings(readFileSync(f, 'utf8'))
      .filter(({ text }) => POLISH.test(text) && !RUST_POLISH.includes(text))
      .map(({ line, text }) => `${f.slice(RUST.length).replace(/\\/g, '/')}:${line}: ${text.slice(0, 90)}`),
  );
  assert.deepEqual(left, []);
});
