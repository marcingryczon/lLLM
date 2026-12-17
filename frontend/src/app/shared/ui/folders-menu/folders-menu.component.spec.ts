import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { FoldersMenuComponent } from './folders-menu.component';

const FOLDERS = ['D:/Projekty/sklep', 'D:/Projekty/api'];

test('klik w chip otwiera menu: lista folderów z akcjami dla każdego i „Dodaj folder…”', async () => {
  const on = {
    add: vi.fn(),
    remove: vi.fn(),
    openFolder: vi.fn(),
    openTerminal: vi.fn(),
    copyName: vi.fn(),
  };
  await render(FoldersMenuComponent, { inputs: { folders: FOLDERS }, on });
  const chip = screen.getByRole('button', { name: 'Foldery projektu: sklep, api' });
  expect(chip.textContent).toContain('sklep');
  expect(chip.textContent).toContain('+1');
  chip.click();
  expect(on.add, 'no system window before the menu').not.toHaveBeenCalled();
  const rows = within(await screen.findByRole('dialog')).getAllByRole('listitem');
  expect(rows[0].textContent).toContain('główny');
  expect(rows[1].textContent).toContain('D:/Projekty/api');
  expect(rows[1].textContent).not.toContain('główny');
  const click = (name: RegExp) => within(rows[1]).getByRole('button', { name }).click();
  click(/eksploratorze.*api/i);
  click(/terminal.*api/i);
  click(/kopiuj nazwę.*api/i);
  click(/usuń.*api/i);
  for (const f of [on.openFolder, on.openTerminal, on.copyName, on.remove]) {
    expect(f).toHaveBeenCalledExactlyOnceWith('D:/Projekty/api');
  }
  expect(await within(rows[1]).findByRole('button', { name: /skopiowano/i })).toBeTruthy();
  screen.getByRole('button', { name: 'Dodaj folder…' }).click();
  expect(on.add).toHaveBeenCalledOnce();
});

test('bez folderów menu mówi, do czego służą; po usunięciu fokus zostaje w menu, Esc oddaje go chipowi', async () => {
  const { fixture } = await render(FoldersMenuComponent, { inputs: { folders: [FOLDERS[0]] } });
  const chip = screen.getByRole('button', { name: /foldery projektu/i });
  chip.click();
  const panel = await screen.findByRole('dialog');
  expect(panel.textContent, 'one folder needs no label').not.toContain('główny');
  screen.getByRole('button', { name: /usuń/i }).click();
  const add = screen.getByRole('button', { name: 'Dodaj folder…' });
  expect(document.activeElement).toBe(add);
  fixture.componentRef.setInput('folders', []);
  await waitFor(() => expect(panel.textContent).toContain('czyta'));
  expect(chip.textContent).toContain('Projekt');
  add.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement).toBe(chip);
});
