import { afterEach, expect, test } from 'vitest';
import { centerInView } from './scroll';

afterEach(() => document.body.replaceChildren());

test('centerInView: wiadomość z szacowaną wysokością (content-visibility) trafia na środek', async () => {
  const box = document.createElement('div');
  box.style.cssText = 'height: 400px; overflow-y: auto';
  for (let i = 0; i < 80; i++) {
    const card = document.createElement('div');
    card.style.cssText = 'content-visibility: auto; contain-intrinsic-height: auto 40px';
    card.innerHTML = '<p>tekst</p>'.repeat(4 + (i % 9));
    box.append(card);
  }
  document.body.append(box);
  box.scrollTop = box.scrollHeight;
  await new Promise(requestAnimationFrame);
  const target = box.children[30];
  await centerInView(target);
  const { top, bottom } = target.getBoundingClientRect();
  const view = box.getBoundingClientRect();
  expect(Math.abs((top + bottom) / 2 - (view.top + view.bottom) / 2)).toBeLessThan(5);
});
