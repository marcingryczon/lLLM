import { expect, test } from 'vitest';
import { MarkdownService } from '../../core/markdown.service';
import { frameDelay, LiveBlocks } from './live-blocks';

const service = new MarkdownService();

const DOC = `# Tytuł

Akapit z **pogrubieniem**
w dwóch liniach.

Nagłówek
========

1. pierwszy

   dalszy ciąg

2. drugi
   - zagnieżdżony

   - luźny
3. trzeci

> cytat
dalej cytat

| a | b |
|---|---|
| 1 | 2 |

\`\`\`ts
const a = 1;

# to nie nagłówek
- ani lista
\`\`\`

    kod wcięty

    dalej kod

---

* inna
* lista

Koniec \`kodu\` i tyle.`;

test('tekst pisany po kawałku wygląda tak samo jak wyświetlony w całości', () => {
  const live = new LiveBlocks((md) => service.render(md));
  for (let end = 1; end <= DOC.length; end++) {
    const text = DOC.slice(0, end);
    expect(live.update(text).join(''), JSON.stringify(text.slice(-30))).toBe(service.render(text));
  }
});

test('gotowe bloki nie są przetwarzane drugi raz i zostają tymi samymi obiektami', () => {
  let chars = 0;
  const live = new LiveBlocks((md) => {
    chars += md.length;
    return { html: md };
  });
  const text = Array.from({ length: 200 }, (_, i) => `Akapit numer ${i}.\n\n`).join('');
  let first: unknown;
  for (let end = 50; end <= text.length; end += 10) {
    const blocks = live.update(text.slice(0, end));
    first ??= blocks[0];
    expect(blocks[0]).toBe(first);
  }
  expect(chars).toBeLessThan(text.length * 8);
});

test('inny tekst (nowa odpowiedź, ukryte wywołanie narzędzia) zaczyna od początku', () => {
  const live = new LiveBlocks((md) => md);
  live.update('Pierwszy.\n\nDrugi.\n\nTrzeci.\n');
  expect(live.update('Coś innego').join('')).toBe('Coś innego');
  expect(live.update('').join('')).toBe('');
});

test('surowy HTML zostaje w jednym kawałku, bo może się domknąć dopiero później', () => {
  const live = new LiveBlocks((md) => service.render(md));
  const text = 'Wstęp.\n\n<div>\n\nśrodek\n\n</div>\n\nPo.\n\nKoniec.';
  for (let end = 1; end <= text.length; end++) live.update(text.slice(0, end));
  expect(live.update(text).join('')).toBe(service.render(text));
});

test('długi niedomknięty blok (np. kod) odświeża się rzadziej', () => {
  expect(frameDelay(0)).toBe(33);
  expect(frameDelay(2000)).toBe(33);
  expect(frameDelay(15000)).toBe(150);
  expect(frameDelay(500000)).toBe(250);
});
