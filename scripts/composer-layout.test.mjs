// The rows around the message box must survive new controls: unit tests load no global CSS, so this
// lays the two rows out in a real browser with the compiled styles and measures them.
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../frontend/package.json', import.meta.url));
const sass = require('sass');
const { chromium } = require('playwright');
const path = (p) => fileURLToPath(new URL(`../frontend/src/${p}`, import.meta.url));
const css =
  sass.compile(path('styles.scss')).css +
  sass.compile(path('app/features/chat/chat.component.scss')).css;

const FOLDER = 'sklep-internetowy-frontend';
const svg = '<svg width="13" height="13"></svg>';
const chip = (name, kind = 'branch-chip') =>
  `<span class="pop-host"><button class="web-chip ${kind}">${svg}<span class="chip-name">${name}</span></button></span>`;

/** The composer as in the template, with everything on; `extra` = chips added later. */
const page = ({ extra = 0, folder = FOLDER, branch = 'funkcja/koszyk-v2', mode = 'Recenzent kodu' } = {}) => `<!doctype html>
<html data-theme="dark"><style>${css}</style><body style="margin:0"><div class="composer-dock">
<form class="chat-composer">
  <textarea class="chat-input" rows="2"></textarea>
  <div class="composer-bar">
    <button class="icon-btn attach">${svg}</button>
    <div class="risk-note">${svg}<span>Agent działa bez pytania o zgodę</span></div>
    <button class="btn-ghost chat-stop"><span class="stop-icon"></span><kbd>Esc</kbd></button>
  </div>
</form>
<div class="composer-context">
  <app-folders-menu class="pop-host"><button class="web-chip folder-chip">${svg}<span class="chip-name">${folder}</span><span class="chip-more">+2</span></button></app-folders-menu>
  <app-branch-menu class="pop-host"><button class="web-chip branch-chip">${svg}<span class="chip-name">${branch}</span></button></app-branch-menu>
  <span class="pop-host"><button class="web-chip"><span class="chip-label">Procesy</span> 1</button></span>
  ${chip('Nowa opcja').repeat(extra)}
  <div class="context-end">${chip(mode, 'mode-chip')}<span class="pop-host"><button class="web-chip ctx-chip">${svg}</button></span></div>
</div></div></body></html>`;

let browser;
let tab;
before(async () => {
  browser = await chromium.launch();
  tab = await browser.newPage();
});
after(() => browser?.close());

async function measure(width, options) {
  await tab.setViewportSize({ width, height: 600 });
  await tab.setContent(page(options));
  return tab.evaluate(() => {
    const box = (e) => e.getBoundingClientRect();
    const card = box(document.querySelector('.composer-dock'));
    const name = document.querySelector('.chip-name');
    const top = [...document.querySelectorAll('.composer-bar > *, .composer-context .web-chip')];
    const overlap = top.some((a, i) =>
      top.slice(i + 1).some((b) => {
        const [p, q] = [box(a), box(b)];
        return (
          p.left < q.right - 0.5 &&
          q.left < p.right - 0.5 &&
          p.top < q.bottom - 0.5 &&
          q.top < p.bottom - 0.5
        );
      }),
    );
    return {
      outside: top.filter((e) => box(e).right > card.right + 0.5 || box(e).left < card.left - 0.5)
        .length,
      squeezed: top.filter((e) => e.scrollWidth > e.clientWidth + 1).length,
      overlap,
      nameWidth: box(name).width,
      nameWhole: name.scrollWidth <= name.clientWidth,
      rows: new Set(top.map((e) => Math.round(box(e).top + box(e).height / 2))).size,
    };
  });
}

test('with everything on, a normal window shows two rows and the whole folder name', async () => {
  const m = await measure(760);
  assert.deepEqual(
    { ...m, nameWidth: 0 },
    {
      outside: 0,
      squeezed: 0,
      overlap: false,
      nameWidth: 0,
      nameWhole: true,
      rows: 2,
    },
  );
});

for (const width of [300, 360, 480, 600, 760]) {
  test(`${width}px: nothing is cut or overlaps, also with controls added later`, async () => {
    for (const extra of [0, 4]) {
      const m = await measure(width, { extra });
      assert.deepEqual(
        [m.outside, m.squeezed, m.overlap],
        [0, 0, false],
        `extra ${extra}: ${JSON.stringify(m)}`,
      );
      // In a wide row the names give way to chips added later, but stay readable.
      if (extra === 0 || width < 600)
        assert.ok(m.nameWhole, `extra ${extra}: the folder name is cut to ${m.nameWidth}px`);
      else assert.ok(m.nameWidth >= 80, `extra ${extra}: ${m.nameWidth}px`);
    }
  });
}

test('a very long folder name ends with an ellipsis and leaves the rest of the row in place', async () => {
  const m = await measure(760, {
    folder: 'bardzo-dluga-nazwa-folderu-'.repeat(6),
  });
  assert.ok(m.nameWidth >= 180, `${m.nameWidth}px`);
  assert.deepEqual([m.outside, m.overlap, m.rows], [0, false, 2]);
});

// A project copy has long names, and the mode says "in the project": the row stays one row, the
// names give way instead of pushing the mode to a line of its own.
for (const width of [700, 760]) {
  test(`${width}px: long folder and branch names share the row with the mode`, async () => {
    const m = await measure(width, {
      folder: 'm2-projekt-2026-12-24-013351',
      branch: 'projekt-2026-12-24-013351-dlugi-opis-galezi',
      mode: 'Autonomiczny w projekcie',
    });
    assert.deepEqual([m.outside, m.overlap, m.rows], [0, false, 2], JSON.stringify(m));
    assert.ok(m.nameWidth >= 100, `${m.nameWidth}px`);
  });
}
