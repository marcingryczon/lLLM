import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { BranchMenuComponent } from './branch-menu.component';
import type { GitBranches } from '../../../core/types';

const repo = (over: Partial<GitBranches> = {}): GitBranches => ({
  current: 'main',
  detached: false,
  local: ['funkcja/koszyk', 'main'],
  remote: ['wydanie'],
  copyOf: null,
  ...over,
});

test('chip pokazuje gałąź; wybór innej przełącza, a po przełączeniu menu się zamyka', async () => {
  const switched = vi.fn();
  const opened = vi.fn();
  const copyName = vi.fn();
  const { fixture } = await render(BranchMenuComponent, {
    inputs: { branches: repo() },
    on: { switched, opened, copyName },
  });
  const chip = screen.getByRole('button', { name: 'Gałąź git: main' });
  chip.click();
  expect(opened).toHaveBeenCalledOnce();
  await screen.findByRole('dialog');
  const current = screen.getByRole('button', { name: 'main' });
  expect(current.getAttribute('aria-current')).toBe('true');
  current.click();
  expect(switched, 'already there').not.toHaveBeenCalled();
  screen.getByRole('button', { name: /kopiuj nazwę.*koszyk/i }).click();
  expect(copyName).toHaveBeenCalledExactlyOnceWith('funkcja/koszyk');
  expect(within(screen.getByRole('group', { name: /zdalne/i })).getByText('wydanie')).toBeTruthy();
  screen.getByRole('button', { name: 'funkcja/koszyk' }).click();
  expect(switched).toHaveBeenCalledExactlyOnceWith('funkcja/koszyk');
  fixture.componentRef.setInput('branches', repo({ current: 'funkcja/koszyk' }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement).toBe(chip);
});

test('odmowa gita zostaje w menu; gdy agent pracuje, gałęzi nie da się przełączyć', async () => {
  const switched = vi.fn();
  await render(BranchMenuComponent, {
    inputs: { branches: repo(), error: 'Git: a.txt zostałby nadpisany', locked: true },
    on: { switched },
  });
  screen.getByRole('button', { name: /gałąź git/i }).click();
  expect((await screen.findByRole('alert')).textContent).toContain('a.txt');
  const other = screen.getByRole('button', { name: 'funkcja/koszyk' });
  expect(other.getAttribute('aria-disabled')).toBe('true');
  other.click();
  expect(switched).not.toHaveBeenCalled();
  expect(screen.getByRole('dialog').textContent).toMatch(/agent pracuje/i);
});

test('wiele gałęzi: pole filtruje listę; bez repozytorium nie ma chipa', async () => {
  const local = Array.from({ length: 12 }, (_, i) => `zadanie-${i}`);
  const { fixture } = await render(BranchMenuComponent, { inputs: { branches: repo({ local }) } });
  screen.getByRole('button', { name: /gałąź git/i }).click();
  const filter = (await screen.findByRole('textbox')) as HTMLInputElement;
  filter.value = 'ZADANIE-1';
  filter.dispatchEvent(new Event('input'));
  await waitFor(() => expect(screen.queryByRole('button', { name: 'zadanie-2' })).toBeNull());
  expect(screen.getAllByRole('listitem').length).toBe(3);
  filter.value = 'nie ma';
  filter.dispatchEvent(new Event('input'));
  expect(await screen.findByText(/brak gałęzi/i)).toBeTruthy();
  fixture.componentRef.setInput('branches', null);
  await waitFor(() => expect(screen.queryByRole('button')).toBeNull());
});

test('osobna kopia projektu: nazwa gałęzi do poprawienia, potem scalenie i usunięcie', async () => {
  const createCopy = vi.fn();
  const merge = vi.fn();
  const removeCopy = vi.fn();
  const { fixture } = await render(BranchMenuComponent, {
    inputs: { branches: repo(), suggestedCopy: 'nowy-ekran' },
    on: { createCopy, merge, removeCopy },
  });
  screen.getByRole('button', { name: 'Gałąź git: main' }).click();
  expect(screen.queryByRole('button', { name: /scal/i }), 'not a copy').toBeNull();
  (await screen.findByRole('button', { name: /osobna kopia/i })).click();
  const field = await screen.findByRole<HTMLInputElement>('textbox', { name: /gałąź/i });
  expect(field.value).toBe('nowy-ekran');
  field.value = 'koszyk-v2';
  screen.getByRole('button', { name: 'Utwórz kopię' }).click();
  expect(createCopy).toHaveBeenCalledExactlyOnceWith('koszyk-v2');
  const copy = repo({ current: 'koszyk-v2', copyOf: 'D:/sklep' });
  fixture.componentRef.setInput('branches', copy);
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

  screen.getByRole('button', { name: 'Gałąź git: koszyk-v2' }).click();
  expect((await screen.findByRole('dialog')).textContent).toContain('sklep');
  screen.getByRole('button', { name: /scal/i }).click();
  screen.getByRole('button', { name: /usuń kopię/i }).click();
  expect(merge).toHaveBeenCalledOnce();
  expect(removeCopy).toHaveBeenCalledOnce();
});
