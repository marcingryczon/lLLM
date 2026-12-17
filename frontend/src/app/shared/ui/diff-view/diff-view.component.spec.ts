import { expect, test } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { loadRichText } from '../../../core/rich-text';
import { DiffViewComponent } from './diff-view.component';

const NL = String.fromCharCode(10);

test('diff: nagłówki pliku pominięte, linie oznaczone jako dodane, usunięte i kontekst', async () => {
  const diff = ['--- a', '+++ b', '@@ -1,2 +1,2 @@', ' SELECT 1', '-FROM a', '+FROM b'].join(NL);
  await render(DiffViewComponent, { inputs: { diff } });
  const region = screen.getByRole('region', { name: 'Podgląd zmian' });
  const lines = [...region.children].map((l) => [l.className, l.textContent]);
  expect(lines).toEqual([
    ['hunk', '@@ -1,2 +1,2 @@'],
    ['ctx', ' SELECT 1'],
    ['del', '-FROM a'],
    ['add', '+FROM b'],
  ]);
});

test('diff pliku o znanym języku ma pokolorowaną treść, a znaki + i - zostają', async () => {
  await loadRichText();
  const diff = ['@@ -1 +1 @@', '-let a = 1;', '+let b = "<i>";'].join(NL);
  const view = await render(DiffViewComponent, { inputs: { diff, path: 'D:\\x\\main.rs' } });
  const add = view.container.querySelector('.add')!;
  expect(add.textContent).toBe('+let b = "<i>";');
  expect(add.querySelector('.hljs-string')?.textContent).toBe('"<i>"');
  expect(view.container.querySelector('.hunk')?.textContent).toBe('@@ -1 +1 @@');
});
