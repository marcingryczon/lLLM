// A row of the session list: its buttons must not take width from the title. Unit tests load no
// global CSS, so this lays one row out in a real browser with the compiled styles.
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
  sass.compile(path('app/features/sessions/sessions.component.scss')).css;

const button = '<button class="icon-btn"><svg width="14" height="14"></svg></button>';
const html = `<!doctype html><html data-theme="dark"><style>${css}</style><body style="margin:0;width:283px">
<ul class="group-items"><li class="item">
  <button class="title"><span class="title-text">Bardzo długi tytuł rozmowy, który nie mieści się w wierszu</span>
  <span class="time">24 gru, 12:00 · qwen3.5:9b · projekt</span></button>
  <span class="row-actions">${button.repeat(4)}</span>
</li></ul>`;

let browser;
let tab;
before(async () => {
  browser = await chromium.launch();
  tab = await browser.newPage();
  await tab.setContent(html);
});
after(() => browser?.close());

const measure = () =>
  tab.evaluate(() => {
    const box = (s) => document.querySelector(s).getBoundingClientRect();
    const [title, actions, row] = [box('.title-text'), box('.row-actions'), box('.item')];
    return {
      title: title.width,
      actions: actions.width,
      overTitle: actions.width > 0 && actions.top < title.bottom - 0.5,
      inside: actions.right <= row.right + 0.5 && actions.bottom <= row.bottom + 0.5,
    };
  });

test('the buttons show without shortening the title', async () => {
  const resting = await measure();
  assert.equal(resting.actions, 0);
  await tab.hover('.item');
  const hovered = await measure();
  assert.ok(hovered.actions >= 80, `${hovered.actions}px of buttons`);
  assert.deepEqual(
    [hovered.title, hovered.overTitle, hovered.inside],
    [resting.title, false, true],
    JSON.stringify({ resting, hovered }),
  );
});
