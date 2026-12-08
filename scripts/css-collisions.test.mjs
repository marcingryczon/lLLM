import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

const SRC = new URL('../frontend/src/', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1');

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap(e => {
    const p = join(dir, e.name);
    return e.isDirectory() ? files(p) : [p];
  });
}

const strip = css => css.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:])\/\/[^\n]*/g, '$1');

/** Classes a global stylesheet styles on their own, at the top level (`.profiles { … }`). */
function topLevelClasses(css) {
  const out = new Set();
  let depth = 0;
  let selector = '';
  for (const ch of strip(css)) {
    if (ch === '{') {
      if (depth === 0) {
        for (const s of selector.split(',')) {
          const m = s.trim().match(/^\.([a-z][\w-]*)/i);
          if (m) out.add(m[1]);
        }
      }
      depth++;
      selector = '';
    } else if (ch === '}') {
      depth--;
      selector = '';
    } else if (ch === ';') {
      selector = '';
    } else {
      selector += ch;
    }
  }
  return out;
}

const classesIn = css => new Set([...strip(css).matchAll(/(?<![\w-])\.([a-z][\w-]*)(?=[^{};]*\{)/gi)].map(m => m[1]));

function componentCss(file) {
  if (file.endsWith('.component.scss')) return readFileSync(file, 'utf8');
  if (file.endsWith('.component.ts')) return readFileSync(file, 'utf8').match(/styles:\s*`([\s\S]*?)`/)?.[1] ?? '';
  return '';
}

// Shared on purpose: building blocks from styles/ that a component extends, or the component's
// own rules moved to a global partial because of the 4 kB style budget.
const SHARED = {
  'app/features/chat/chat.component.scss': ['chat-feed', 'chat-composer', 'ctx', 'project-chip', 'project-pick'],
  'app/features/chat/find-bar.component.scss': ['icon-btn'],
  'app/features/mcp/mcp.component.scss': ['segmented'],
  'app/features/memory/memory.component.scss': ['toggle'],
  'app/features/model-panel/model-panel.component.ts': ['link-btn'],
  'app/features/sessions/sessions.component.scss': ['item', 'icon-btn'],
  'app/features/settings/data-panel.component.scss': ['toggle-hint'],
  'app/features/settings/settings.component.scss': ['btn-ghost', 'icon-btn', 'rule', 'segmented-btn'],
};

// A component class that a global stylesheet also styles gets both rule sets. Unit tests load no
// global CSS, so such a clash shows only in the app — e.g. the model menu's saved connections
// took `.profiles { flex-wrap: wrap }` and `.profile-name { width: 180px }` from Ustawienia.
test('component classes do not collide with global stylesheets by accident', () => {
  const global = new Set(
    files(join(SRC, 'styles')).flatMap(f => [...topLevelClasses(readFileSync(f, 'utf8'))]),
  );
  const clashes = files(join(SRC, 'app'))
    .filter(f => !f.endsWith('.spec.ts'))
    .flatMap(f => {
      const name = relative(SRC, f).replaceAll('\\', '/');
      const allowed = SHARED[name] ?? [];
      return [...classesIn(componentCss(f))]
        .filter(c => global.has(c) && !allowed.includes(c))
        .map(c => `.${c} in ${name}`);
    });
  assert.deepEqual(clashes, []);
});
