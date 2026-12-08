import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { ProcessesMenuComponent, elapsedLabel, processMeta } from './processes-menu.component';
import type { ProcessInfo } from '../../../core/types';

function proc(over: Partial<ProcessInfo>): ProcessInfo {
  return {
    id: 'p1',
    command: 'npm run dev',
    cwd: 'D:\\Projekty\\sklep',
    running: true,
    exitCode: null,
    elapsedMs: 185_000,
    lastLine: '  ➜  Local:   http://localhost:5173/',
    ...over,
  };
}

test('czas i opis procesu', () => {
  expect(elapsedLabel(12_400)).toBe('12 s');
  expect(elapsedLabel(185_000)).toBe('3 min');
  expect(elapsedLabel(3_900_000)).toBe('1 h 5 min');
  expect(processMeta(proc({}))).toBe('p1 · działa 3 min · D:\\Projekty\\sklep');
  expect(processMeta(proc({ id: 'p3', running: false, exitCode: 1, cwd: null }))).toBe(
    'p3 · zakończony, kod wyjścia 1',
  );
});

test('bez procesów nic nie widać', async () => {
  const { container } = await render(ProcessesMenuComponent, { inputs: { processes: [] } });
  expect(container.querySelector('button')).toBeNull();
});

test('chip „Procesy n” otwiera panel; Zatrzymaj przy działających; Esc zamyka', async () => {
  const stop = vi.fn();
  const openChange = vi.fn();
  await render(ProcessesMenuComponent, {
    inputs: {
      processes: [
        proc({}),
        proc({
          id: 'p2',
          command: 'cargo watch -x test',
          elapsedMs: 12_000,
          lastLine: 'test result: ok',
        }),
        proc({
          id: 'p3',
          command: 'npm run build',
          running: false,
          exitCode: 1,
          lastLine: "error TS2304: Cannot find name 'x'.",
        }),
      ],
    },
    on: { stop, openChange },
  });
  const chip = screen.getByRole('button', { name: 'Procesy w tle: 2 działają' });
  expect(chip.textContent).toContain('Procesy 2');
  expect(chip.getAttribute('aria-expanded')).toBe('false');
  chip.click();
  const panel = await screen.findByRole('dialog', { name: 'Procesy w tle' });
  expect(openChange).toHaveBeenCalledWith(true);
  expect(chip.getAttribute('aria-expanded')).toBe('true');
  const rows = panel.querySelectorAll('li');
  expect(rows.length).toBe(3);
  expect(rows[0].textContent).toContain('npm run dev');
  expect(rows[0].textContent).toContain('http://localhost:5173/');
  expect(rows[2].textContent).toContain('zakończony, kod wyjścia 1');
  expect(rows[2].classList).toContain('failed');
  const stops = screen.getAllByRole('button', { name: /^Zatrzymaj/ });
  expect(stops.map((b) => b.getAttribute('aria-label'))).toEqual([
    'Zatrzymaj npm run dev',
    'Zatrzymaj cargo watch -x test',
  ]);
  stops[1].click();
  expect(stop).toHaveBeenCalledWith('p2');

  panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(openChange).toHaveBeenLastCalledWith(false);
});

test('gdy nic już nie działa, chip pokazuje liczbę wszystkich bez zielonej kropki', async () => {
  await render(ProcessesMenuComponent, {
    inputs: { processes: [proc({ running: false, exitCode: 0 })] },
  });
  const chip = screen.getByRole('button', { name: 'Procesy w tle: 1 zakończony' });
  expect(chip.querySelector('.dot.live')).toBeNull();
});
