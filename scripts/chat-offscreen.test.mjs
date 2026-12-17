// A long conversation draws only what is on screen (`content-visibility`): opening it is faster and
// the window takes half the memory. The rule must not break following the end, jumping to a
// message and the tooltips, so it runs here in a real browser with the compiled styles.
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

const answer = (i) => `<div class="msg msg-assistant" data-msg-id="${i}"><div class="msg-content">
<p>Odpowiedź ${i}</p>${'<p>Akapit z tekstem, który zajmuje kilka linii na ekranie. </p>'.repeat(3 + (i % 9))}</div>
<div class="msg-actions"><button class="msg-icon" data-tip="Kopiuj">k</button></div></div>`;
const page = `<!doctype html><html><style>${css}</style><body style="margin:0">
<div class="chat" style="height:700px"><div class="chat-feed">${Array.from(
  { length: 80 },
  (_, i) =>
    `<div class="msg msg-user">Pytanie ${i}</div><app-tool-call-card style="display:block">plik ${i}</app-tool-call-card>${answer(i)}`,
).join('')}</div></div></body></html>`;

let browser;
let tab;
before(async () => {
  browser = await chromium.launch();
  tab = await browser.newPage({ viewport: { width: 1000, height: 700 } });
  await tab.setContent(page);
  await tab.evaluate(() => {
    window.feed = document.querySelector('.chat-feed');
    window.settled = async () => {
      for (let i = 0; i < 5; i++) await new Promise(requestAnimationFrame);
    };
    window.drawn = (s) =>
      document.querySelector(s).checkVisibility({ contentVisibilityAuto: true });
  });
});
after(() => browser?.close());

test('answers and tool cards far from the screen are not drawn', async () => {
  const at = await tab.evaluate(async () => {
    feed.scrollTo({ top: 0 });
    await settled();
    return {
      first: drawn('[data-msg-id="0"] p'),
      far: drawn('[data-msg-id="40"] p'),
      // The newest ones always have their real height: following the end depends on it.
      last: drawn('[data-msg-id="79"] p'),
    };
  });
  assert.deepEqual(at, { first: true, far: false, last: true });
});

test('the end stays the end and a jump lands on its message', async () => {
  const at = await tab.evaluate(async () => {
    feed.scrollTo({ top: feed.scrollHeight });
    await settled();
    const left = feed.scrollHeight - feed.scrollTop - feed.clientHeight;
    // As core/scroll.ts `centerInView` does: again, until the message stays put.
    const target = document.querySelector('[data-msg-id="33"]');
    let last;
    for (let i = 0; i < 6 && target.getBoundingClientRect().top !== last; i++) {
      last = target.getBoundingClientRect().top;
      target.scrollIntoView({ block: 'center' });
      await new Promise(requestAnimationFrame);
    }
    const { top, bottom } = document.querySelector('[data-msg-id="33"]').getBoundingClientRect();
    return { left, middle: (top + bottom) / 2 };
  });
  assert.ok(at.left <= 1, `${at.left} px left under the end`);
  assert.ok(at.middle > 200 && at.middle < 500, `the message is at ${at.middle} px of 700`);
});

test('reading upwards does not jump', async () => {
  const worst = await tab.evaluate(async () => {
    feed.scrollTo({ top: feed.scrollHeight });
    await settled();
    let worst = 0;
    for (let i = 0; i < 60; i++) {
      const seen = [...document.querySelectorAll('.msg')].find(
        (m) => m.getBoundingClientRect().bottom > 150,
      );
      const before = seen.getBoundingClientRect().bottom;
      feed.scrollBy({ top: -120 });
      await settled();
      worst = Math.max(worst, Math.abs(seen.getBoundingClientRect().bottom - before - 120));
    }
    return worst;
  });
  assert.ok(worst <= 2, `the text moved by ${worst} px more than the scroll`);
});

test('a card under the pointer or with the focus shows its tooltips and menus whole', async () => {
  await tab.evaluate(async () => {
    document.querySelector('[data-msg-id="20"]').scrollIntoView({ block: 'center' });
    await settled();
  });
  const card = tab.locator('[data-msg-id="20"]');
  const rule = () => card.evaluate((e) => getComputedStyle(e).contentVisibility);
  assert.equal(await rule(), 'auto');
  await card.hover();
  assert.equal(await rule(), 'visible');
  await tab.mouse.move(0, 0);
  await card.locator('button').focus();
  assert.equal(await rule(), 'visible');
});
