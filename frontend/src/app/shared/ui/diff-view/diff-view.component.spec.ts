import { expect, test } from 'vitest';
import { render, screen } from '@testing-library/angular';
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
