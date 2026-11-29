import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { ConnectionWarningComponent } from './connection-warning.component';

test('karta pokazuje komunikat i obie akcje', async () => {
  const openSettings = vi.fn();
  const recheck = vi.fn();
  await render(ConnectionWarningComponent, {
    inputs: { message: 'Serwer wymaga klucza API.', checking: false },
    on: { openSettings, recheck },
  });
  expect(screen.getByRole('alert').textContent).toContain('Brak połączenia z modelem');
  expect(screen.getByText('Serwer wymaga klucza API.')).toBeTruthy();
  screen.getByRole('button', { name: /otwórz ustawienia/i }).click();
  screen.getByRole('button', { name: /sprawdź ponownie/i }).click();
  expect(openSettings).toHaveBeenCalledTimes(1);
  expect(recheck).toHaveBeenCalledTimes(1);
});

test('w trakcie sprawdzania przycisk jest zablokowany', async () => {
  await render(ConnectionWarningComponent, { inputs: { message: 'x', checking: true } });
  const btn = screen.getByRole('button', { name: /sprawdzanie/i }) as HTMLButtonElement;
  expect(btn.disabled).toBe(true);
});
