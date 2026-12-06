import { expect, test } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { FileChangesComponent } from './file-changes.component';
import type { FileChange } from '../../../core/types';

const NL = String.fromCharCode(10);
const changes: FileChange[] = [
  { path: 'D:/Dane/orders.sql', status: 'modified', added: 2, removed: 1, diff: ['@@ -1 +1,2 @@', '-FROM a', '+FROM b', '+WHERE x'].join(NL) },
  { path: 'D:/Dane/indeksy.md', status: 'created', added: 14, removed: 0, diff: '@@ -0,0 +1 @@' + NL + '+# Indeksy' },
  { path: 'D:/Dane/logo.png', status: 'modified', added: 0, removed: 0, diff: null },
];

test('każdy plik ma status i liczby linii; pierwszy jest rozwinięty', async () => {
  await render(FileChangesComponent, { inputs: { changes } });
  const first = screen.getByRole('button', { name: /orders\.sql/ });
  expect(first.getAttribute('aria-expanded')).toBe('true');
  expect(first.textContent).toContain('zmieniony');
  expect(first.textContent).toContain('+2');
  expect(first.textContent).toContain('−1');
  expect(screen.getByRole('button', { name: /indeksy\.md/ }).textContent).toContain('nowy');
  expect(screen.getAllByRole('region', { name: 'Podgląd zmian' })).toHaveLength(1);
  expect(screen.getByText('+WHERE x')).toBeTruthy();
});

test('kliknięcie pliku rozwija i zwija jego diff; plik binarny nie ma podglądu', async () => {
  await render(FileChangesComponent, { inputs: { changes } });
  const second = screen.getByRole('button', { name: /indeksy\.md/ });
  second.click();
  await waitFor(() => expect(second.getAttribute('aria-expanded')).toBe('true'));
  expect(screen.getByText('+# Indeksy')).toBeTruthy();
  screen.getByRole('button', { name: /orders\.sql/ }).click();
  await waitFor(() => expect(screen.queryByText('+WHERE x')).toBeNull());
  screen.getByRole('button', { name: /logo\.png/ }).click();
  expect(await screen.findByText(/plik binarny/i)).toBeTruthy();
});
