import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { ErrorBannerComponent } from './error-banner.component';

test('pokazuje komunikat jako alert, bez „Ponów” gdy nikt nie obsługuje ponowienia', async () => {
  await render(ErrorBannerComponent, { inputs: { message: 'Model zwrócił błąd 500' } });
  expect(screen.getByRole('alert').textContent).toContain('Model zwrócił błąd 500');
  expect(screen.queryByRole('button', { name: /ponów/i })).toBeNull();
});

test('„Ponów” emituje retry, gdy baner jest ponawialny', async () => {
  const retry = vi.fn();
  await render(ErrorBannerComponent, {
    inputs: { message: 'Przekroczono czas', retryable: true },
    on: { retry },
  });
  (await screen.findByRole('button', { name: /ponów/i })).click();
  expect(retry).toHaveBeenCalledTimes(1);
});

test('długi ciąg bez spacji zawija się w banerze zamiast go poszerzać', async () => {
  const { container } = await render(ErrorBannerComponent, {
    inputs: { message: 'x'.repeat(2000), retryable: true },
  });
  const banner = container.querySelector<HTMLElement>('.banner')!;
  banner.style.width = '400px';
  expect(banner.scrollWidth).toBeLessThanOrEqual(400);
});
