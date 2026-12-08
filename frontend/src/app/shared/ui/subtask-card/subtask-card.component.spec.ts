import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { SubtaskCardComponent, SubtaskStatus } from './subtask-card.component';

async function setup(status: SubtaskStatus, extra: Record<string, unknown> = {}) {
  const open = vi.fn();
  const stop = vi.fn();
  const view = await render(SubtaskCardComponent, {
    inputs: {
      title: 'Przegląd testów',
      task: 'Przejrzyj testy w src/orders.',
      write: false,
      status,
      label: 'krok 4 · read_file',
      ...extra,
    },
    on: { open, stop },
  });
  return { ...view, open, stop };
}

test('w toku: tytuł, zadanie (tylko odczyt), krok; „Otwórz obok” i „Zatrzymaj”', async () => {
  const { container, open, stop } = await setup('running', { canOpen: true });
  expect(screen.getByRole('group', { name: 'Podzadanie: Przegląd testów' })).toBeTruthy();
  expect(container.textContent).toContain('Zadanie: Przejrzyj testy w src/orders. Tylko odczyt.');
  expect(container.querySelector('.badge')?.textContent?.trim()).toBe('krok 4 · read_file');
  screen.getByRole('button', { name: 'Otwórz obok' }).click();
  screen.getByRole('button', { name: 'Zatrzymaj podzadanie' }).click();
  expect(open).toHaveBeenCalled();
  expect(stop).toHaveBeenCalled();
});

test('czeka na zgodę: ostrzeżenie i jeden przycisk prowadzący do panelu podzadania', async () => {
  const { container, open } = await setup('pending', {
    write: true,
    canOpen: true,
    label: 'czeka na zgodę',
    tool: 'edit_file',
  });
  expect(container.textContent).toContain('(zapis dozwolony)');
  expect(container.textContent).toContain(
    'Podzadanie chce uruchomić: edit_file — zdecyduj w jego panelu.',
  );
  expect(screen.queryByRole('button', { name: 'Zatrzymaj podzadanie' })).toBeNull();
  screen.getByRole('button', { name: 'Otwórz obok i zdecyduj' }).click();
  expect(open).toHaveBeenCalled();
});

test('gotowe: wynik zwinięty z liczbą znaków, „Otwórz rozmowę” gdy rozmowa jest znana', async () => {
  const { container, open } = await setup('done', {
    label: 'gotowe',
    output: 'Wynik podzadania „Testy”:\n\nBrakuje 3 przypadków.',
    canOpen: true,
  });
  const summary = container.querySelector('summary')!;
  expect(summary.textContent).toContain('Wynik');
  expect(container.querySelector('details')?.open).toBe(false);
  summary.click();
  expect(container.querySelector('.result')?.textContent).toContain('Brakuje 3 przypadków.');
  screen.getByRole('button', { name: 'Otwórz rozmowę' }).click();
  expect(open).toHaveBeenCalled();
});

test('bez znanej rozmowy (np. usunięta) nie ma przycisków otwierania', async () => {
  await setup('done', { label: 'gotowe', output: 'x', canOpen: false });
  expect(screen.queryByRole('button', { name: /Otwórz/ })).toBeNull();
});
