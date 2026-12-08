import { expect, test } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { ReasoningBlockComponent } from './reasoning-block.component';

test('zakończone rozumowanie jest zwinięte, z czasem w etykiecie', async () => {
  await render(ReasoningBlockComponent, { inputs: { text: 'Najpierw indeks.', durationMs: 6200 } });
  const toggle = screen.getByRole('button', { name: /rozumowanie · 6,2 s/i });
  expect(toggle.getAttribute('aria-expanded')).toBe('false');
  expect(screen.queryByText('Najpierw indeks.')).toBeNull();
  toggle.click();
  expect(await screen.findByText('Najpierw indeks.')).toBeTruthy();
  expect(toggle.getAttribute('aria-expanded')).toBe('true');
});

test('bez zmierzonego czasu etykieta to samo „Rozumowanie”', async () => {
  await render(ReasoningBlockComponent, { inputs: { text: 'x', durationMs: null } });
  expect(screen.getByRole('button').textContent?.trim()).toBe('Rozumowanie');
});

test('rozumowanie na żywo jest rozwinięte', async () => {
  await render(ReasoningBlockComponent, { inputs: { text: 'Myślę…', live: true } });
  expect(screen.getByRole('button', { name: /rozumowanie…/i }).getAttribute('aria-expanded')).toBe(
    'true',
  );
  expect(screen.getByText('Myślę…')).toBeTruthy();
});
