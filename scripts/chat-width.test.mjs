// The model's answers and tool cards fill the chat column, edge to edge with the message box:
// laid out in a real browser with the compiled styles, because unit tests load no global CSS.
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

/** A chat `height` px high, as in the template. */
const page = (height) => `<!doctype html><html><style>${css}</style>
<body style="margin:0"><div class="chat" style="height:${height}px">
<div class="chat-feed">
  <div class="msg msg-user">${'Długie pytanie użytkownika. '.repeat(20)}</div>
  <div id="tool" style="display:block">read_file</div>
  <div class="msg msg-assistant" id="short">Tak.</div>
  <div class="msg msg-assistant" id="long">${'Długa odpowiedź modelu. '.repeat(40)}</div>
  <div class="msg msg-assistant live typing-bubble" id="live">…</div>
</div>
<div class="composer-dock"><form class="chat-composer"><textarea class="chat-input"></textarea></form></div>
</div></body></html>`;

let browser;
let tab;
before(async () => {
  // The scroll bar takes its place in the app, so it must here too.
  browser = await chromium.launch({ ignoreDefaultArgs: ['--hide-scrollbars'] });
  tab = await browser.newPage();
});
after(() => browser?.close());

for (const width of [1200, 760, 420])
  for (const [bar, height] of [
    ['with', 260],
    ['without', 1400],
  ])
    test(`answers are as wide as the message box: ${width} px, ${bar} a scroll bar`, async () => {
      await tab.setViewportSize({ width, height: 1400 });
      await tab.setContent(page(height));
      const at = await tab.evaluate(() => {
        const edges = (s) => {
          const { left, right } = document.querySelector(s).getBoundingClientRect();
          return [Math.round(left), Math.round(right)];
        };
        const feed = document.querySelector('.chat-feed');
        return {
          scrolls: feed.scrollHeight > feed.clientHeight,
          box: edges('.composer-dock'),
          cards: ['#tool', '#short', '#long', '#live'].map(edges),
          user: edges('.msg-user'),
        };
      });
      assert.equal(at.scrolls, bar === 'with');
      for (const card of at.cards) assert.deepEqual(card, at.box);
      // The question stays a bubble on the right.
      assert.equal(at.user[1], at.box[1]);
      assert.ok(at.user[0] > at.box[0] + 20);
    });
