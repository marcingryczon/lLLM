import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { FileChangesComponent } from './file-changes.component';
import type { DiffHunk, FileChange } from '../../../core/types';

/** A line of a diff by its whole text (its sign and colored words are separate elements). */
const diffLine = (text: string) => (_: string, el: Element | null) =>
  el?.parentElement?.className === 'diff' && el.textContent === text;

const NL = String.fromCharCode(10);
const hunk = (header: string, lines: string[], added: number, removed: number): DiffHunk => ({
  header,
  diff: [header, ...lines].join(NL) + NL,
  added,
  removed,
});
const H1 = hunk('@@ -1,2 +1,3 @@', [' SELECT 1', '-FROM a', '+FROM b', '+WHERE x'], 2, 1);
const H2 = hunk('@@ -12,2 +13,2 @@', [' -- raport', '-GROUP BY d', '+GROUP BY d, s'], 1, 1);
const orders: FileChange = {
  path: 'D:/Dane/orders.sql',
  status: 'modified',
  added: 3,
  removed: 2,
  diff: [H1.diff, H2.diff].join(''),
  hunks: [H1, H2],
};
const changes: FileChange[] = [
  orders,
  {
    path: 'D:/Dane/indeksy.md',
    status: 'created',
    added: 1,
    removed: 0,
    diff: '@@ -0,0 +1 @@' + NL + '+# Indeksy',
    hunks: [hunk('@@ -0,0 +1 @@', ['+# Indeksy'], 1, 0)],
  },
  { path: 'D:/Dane/logo.png', status: 'modified', added: 0, removed: 0, diff: null, hunks: [] },
];

const row = (file: string) =>
  screen.getByRole('button', { name: new RegExp('^(?!Cofnij).*' + file.replace('.', '[.]')) });

function setup(over: { revertHunk?: (p: string, h: string) => Promise<FileChange> } = {}) {
  const revertHunk = vi.fn((_path: string, _header: string) =>
    Promise.resolve({ ...orders, added: 2, removed: 1, hunks: [H1] }),
  );
  const revertFile = vi.fn((path: string) =>
    Promise.resolve({
      path,
      status: 'unchanged',
      added: 0,
      removed: 0,
      diff: null,
      hunks: [],
    } as FileChange),
  );
  return { revertHunk, revertFile, inputs: { changes, revertHunk, revertFile, ...over } };
}

test('każdy plik ma status i liczby linii; pierwszy jest rozwinięty, jego diff podzielony na fragmenty', async () => {
  await render(FileChangesComponent, { inputs: setup().inputs });
  const first = row('orders.sql');
  expect(first.getAttribute('aria-expanded')).toBe('true');
  expect(first.textContent).toContain('zmieniony');
  expect(first.textContent).toContain('+3');
  expect(first.textContent).toContain('−2');
  expect(row('indeksy.md').textContent).toContain('nowy');
  expect(screen.getAllByRole('group', { name: /^Fragment @@/ })).toHaveLength(2);
  expect(screen.getByText(diffLine('+WHERE x'))).toBeTruthy();
  expect(screen.getAllByRole('button', { name: /^Zachowaj fragment/ })).toHaveLength(2);
  expect(screen.getAllByRole('button', { name: /^Cofnij fragment/ })).toHaveLength(2);
  expect(screen.getByRole('button', { name: 'Cofnij plik D:/Dane/orders.sql' })).toBeTruthy();
});

test('kliknięcie pliku rozwija i zwija jego diff; plik binarny nie ma podglądu', async () => {
  await render(FileChangesComponent, { inputs: setup().inputs });
  const second = row('indeksy.md');
  second.click();
  await waitFor(() => expect(second.getAttribute('aria-expanded')).toBe('true'));
  expect(screen.getByText(diffLine('+# Indeksy'))).toBeTruthy();
  row('orders.sql').click();
  await waitFor(() => expect(screen.queryByText(diffLine('+WHERE x'))).toBeNull());
  row('logo.png').click();
  expect(await screen.findByText(/plik binarny/i)).toBeTruthy();
});

test('„Zachowaj” oznacza fragment jako zachowany (bez zmian w pliku)', async () => {
  const s = setup();
  await render(FileChangesComponent, { inputs: s.inputs });
  screen.getByRole('button', { name: 'Zachowaj fragment @@ -1,2 +1,3 @@' }).click();
  const group = await screen.findByRole('group', { name: 'Fragment @@ -1,2 +1,3 @@' });
  await waitFor(() => expect(group.textContent).toContain('zachowany'));
  expect(screen.queryByRole('button', { name: 'Zachowaj fragment @@ -1,2 +1,3 @@' })).toBeNull();
  expect(s.revertHunk).not.toHaveBeenCalled();
});

test('„Cofnij” cofa tylko ten fragment: zostaje znacznik w jego miejscu, fokus idzie dalej', async () => {
  const s = setup();
  await render(FileChangesComponent, { inputs: s.inputs });
  screen.getByRole('button', { name: 'Cofnij fragment @@ -12,2 +13,2 @@' }).click();
  await waitFor(() =>
    expect(s.revertHunk).toHaveBeenCalledWith('D:/Dane/orders.sql', '@@ -12,2 +13,2 @@'),
  );
  expect(await screen.findByText(/cofnięty — plik jak przed odpowiedzią/)).toBeTruthy();
  expect(screen.queryByText(diffLine('+GROUP BY d, s'))).toBeNull();
  expect(row('orders.sql').textContent).toContain('+2');
  // the first hunk is still there
  expect(screen.getByText(diffLine('+WHERE x'))).toBeTruthy();
});

test('błąd cofania (plik zmienił się w międzyczasie) pokazuje komunikat', async () => {
  const s = setup({
    revertHunk: vi.fn(() => Promise.reject('Plik zmienił się od pokazania zmian.')),
  });
  await render(FileChangesComponent, { inputs: s.inputs });
  screen.getByRole('button', { name: 'Cofnij fragment @@ -1,2 +1,3 @@' }).click();
  expect((await screen.findByRole('alert')).textContent).toContain('Plik zmienił się');
});

test('„Cofnij plik” przywraca cały plik', async () => {
  const s = setup();
  await render(FileChangesComponent, { inputs: s.inputs });
  screen.getByRole('button', { name: 'Cofnij plik D:/Dane/orders.sql' }).click();
  await waitFor(() => expect(s.revertFile).toHaveBeenCalledWith('D:/Dane/orders.sql'));
  await waitFor(() => expect(row('orders.sql').textContent).toContain('bez zmian'));
  expect(screen.queryByRole('button', { name: 'Cofnij plik D:/Dane/orders.sql' })).toBeNull();
});

test('długa ścieżka skraca się w folderze, a nazwa pliku zostaje widoczna', async () => {
  const path = 'C:/Users/ktos/' + 'bardzo-dlugi-folder/'.repeat(12) + 'raport.md';
  const s = setup();
  const { container } = await render(FileChangesComponent, {
    inputs: { ...s.inputs, changes: [{ ...orders, path }] },
  });
  container.style.width = '480px';
  const label = container.querySelector<HTMLElement>('.path')!;
  expect(label.title).toBe(path);
  const name = label.querySelector<HTMLElement>('.name')!;
  expect(name.textContent).toBe('raport.md');
  expect(name.getBoundingClientRect().right).toBeLessThanOrEqual(
    label.getBoundingClientRect().right + 1,
  );
  expect(name.scrollWidth).toBeLessThanOrEqual(name.clientWidth);
});
