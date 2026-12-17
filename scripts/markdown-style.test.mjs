// Rendered replies (mockup "Czat v21 · formatowanie odpowiedzi"): unit tests load no global
// CSS, so this checks the compiled `_markdown.scss` for the rules the mockup asks for.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../frontend/package.json', import.meta.url));
const sass = require('sass');
const file = fileURLToPath(new URL('../frontend/src/styles/_markdown.scss', import.meta.url));
const css = sass.compile(file, { style: 'expanded' }).css;

/** Declarations of every rule whose selector list contains exactly `selector`. */
function rule(selector) {
  const decls = {};
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selectors = m[1].split(',').map((s) => s.trim().replace(/\s+/g, ' '));
    if (!selectors.includes(selector)) continue;
    for (const d of m[2].split(';')) {
      const i = d.indexOf(':');
      if (i > 0) decls[d.slice(0, i).trim()] = d.slice(i + 1).trim();
    }
  }
  return decls;
}

test('headings: sizes from the mockup, the first one without a top gap', () => {
  assert.equal(rule('.msg-content h1')['font-size'], '20px');
  assert.equal(rule('.msg-content h2')['font-size'], '18px');
  assert.equal(rule('.msg-content h3')['font-size'], '15px');
  assert.equal(rule('.msg-content h2')['font-weight'], '600');
  assert.equal(rule('.msg-content > :first-child')['margin-top'], '0');
});

test('a reply being written keeps the gaps of the finished one between its parts', () => {
  assert.equal(rule('.msg-content > .live-block:first-child > :first-child')['margin-top'], '0');
  assert.equal(rule('.msg-content > .live-block:last-child > :last-child')['margin-bottom'], '0');
  const gap = rule('.msg-content > .live-block:not(:last-child) > p:last-child')['margin-bottom'];
  assert.match(rule('.msg-content p').margin, new RegExp(`${gap}$`));
});

test('tables: framed, header on the raised background, zebra rows, words never cut', () => {
  const table = rule('.msg-content table');
  assert.equal(table['border-radius'], '8px');
  assert.match(table.border, /var\(--border\)/);
  assert.equal(rule('.msg-content th')['background'], 'var(--bg-raised)');
  const cell = rule('.msg-content td');
  assert.equal(cell.padding, '7px 12px');
  assert.equal(cell['overflow-wrap'], 'normal', 'no "Oprocentowani/e" split mid-word');
  assert.ok(rule('.msg-content tbody tr:nth-child(even)')['background']);
});

test('inline code, lists, blockquote and the rule line', () => {
  assert.equal(rule('.msg-content :not(pre) > code')['background'], 'var(--code-bg)');
  assert.equal(rule('.msg-content ul')['padding-left'], '22px');
  assert.equal(rule('.msg-content li::marker')['color'], 'var(--text-muted)');
  assert.match(rule('.msg-content blockquote')['border-left'], /3px solid var\(--accent\)/);
  assert.match(rule('.msg-content hr')['border-top'], /1px solid var\(--border\)/);
});

test('links use the accent color (the browser blue is unreadable on the dark theme)', () => {
  assert.equal(rule('.msg-content a')['color'], 'var(--accent)');
  assert.ok(rule('.msg-content a')['text-decoration']);
});

test('table columns keep the alignment from the Markdown', () => {
  assert.equal(rule('.msg-content td[align=right]')['text-align'], 'right');
  assert.equal(rule('.msg-content th[align=center]')['text-align'], 'center');
});
