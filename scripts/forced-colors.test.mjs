// Windows high contrast ("forced colors"): the system picks every colour and drops the app's
// backgrounds and shadows. Whatever shows a state only by a fill — a switch, a chosen row, a status
// dot, the focus of a text field — must still be told apart. Checked in a real browser with the
// compiled global styles and high contrast emulated.
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../frontend/package.json', import.meta.url));
const sass = require('sass');
const { chromium } = require('playwright');
const path = (p) => fileURLToPath(new URL(`../frontend/src/${p}`, import.meta.url));
const css = ['styles.scss', 'app/app.scss', 'app/features/sessions/sessions.component.scss']
  .map((f) => sass.compile(path(f)).css)
  .join('\n');

const page = `<!doctype html><html><style>${css}</style><body>
<button id="off" class="toggle-control" role="switch" aria-checked="false"></button>
<button id="on" class="toggle-control on" role="switch" aria-checked="true"></button>
<input id="field" />
<app-root><span class="conn-status ok"><span id="ok" class="conn-dot"></span></span>
<span class="conn-status error"><span id="err" class="conn-dot"></span></span></app-root>
<app-sessions><span id="busy" class="busy-dot"></span>
<ul><li id="row" class="item">Zwykła</li><li id="chosen" class="item selected">Wybrana</li></ul></app-sessions>
<div class="segmented"><button id="seg" class="segmented-btn">A</button><button id="seg-on" class="segmented-btn active">B</button></div>
<button id="pill" class="pop-level">x</button><button id="pill-on" class="pop-level" aria-checked="true">y</button>
<button id="primary" class="btn-primary">Zapisz</button>
</body></html>`;

let browser;
let tab;
before(async () => {
  browser = await chromium.launch();
  tab = await browser.newPage();
  await tab.emulateMedia({ forcedColors: 'active', colorScheme: 'dark' });
  await tab.setContent(page);
});
after(() => browser?.close());

/** Computed style values of an element (or its pseudo-element). */
const look = (id, props, pseudo = null) =>
  tab.evaluate(
    ([id, props, pseudo]) => {
      const s = getComputedStyle(document.getElementById(id), pseudo);
      return Object.fromEntries(props.map((p) => [p, s.getPropertyValue(p)]));
    },
    [id, props, pseudo],
  );
const canvas = () => tab.evaluate(() => getComputedStyle(document.body).backgroundColor);
const seen = (color, against) => color !== against && !/rgba\(.*, 0\)$/.test(color);

test('a switch shows on and off, and its knob stays visible', async () => {
  const off = await look('off', ['background-color', 'border-top-width']);
  const on = await look('on', ['background-color']);
  assert.notEqual(on['background-color'], off['background-color']);
  assert.notEqual(off['border-top-width'], '0px', 'the off switch has an outline');
  const knob = await look('on', ['background-color'], '::after');
  assert.ok(seen(knob['background-color'], on['background-color']), JSON.stringify(knob));
});

test('a text field shows keyboard focus with an outline', async () => {
  await tab.focus('#field');
  await tab.keyboard.press('Shift'); // keyboard focus: :focus-visible
  const f = await look('field', ['outline-style', 'outline-width']);
  assert.notEqual(f['outline-style'], 'none', JSON.stringify(f));
});

test('status dots are drawn, and "connected" differs from an error', async () => {
  const bg = await canvas();
  const ok = await look('ok', ['background-color', 'border-top-width']);
  const err = await look('err', ['background-color', 'border-top-width']);
  const busy = await look('busy', ['background-color']);
  assert.ok(seen(ok['background-color'], bg), JSON.stringify(ok));
  assert.ok(seen(busy['background-color'], bg), JSON.stringify(busy));
  assert.notDeepEqual(ok, err);
});

test('a chosen row or option stands out from the others', async () => {
  for (const [plain, chosen] of [
    ['row', 'chosen'],
    ['seg', 'seg-on'],
    ['pill', 'pill-on'],
  ]) {
    const a = await look(plain, ['background-color', 'color']);
    const b = await look(chosen, ['background-color', 'color']);
    assert.notDeepEqual(a, b, `${chosen} looks like ${plain}`);
  }
});

test('a button drawn by its fill keeps a border', async () => {
  const b = await look('primary', ['border-top-width', 'border-top-style']);
  assert.notEqual(b['border-top-width'], '0px');
  assert.notEqual(b['border-top-style'], 'none');
});
