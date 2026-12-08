import { expect, test } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { PlanPanelComponent } from './plan-panel.component';

const items = [
  { text: 'Przeczytaj strukturę projektu', status: 'done' as const },
  { text: 'Znajdź komponent formularza', status: 'done' as const },
  { text: 'Dodaj walidację formularza', status: 'in_progress' as const },
  { text: 'Uruchom testy (npm test)', status: 'pending' as const },
  { text: 'Podsumuj zmiany', status: 'pending' as const },
];

test('plan: postęp, kroki ze stanem; zwinięty pokazuje bieżący krok', async () => {
  await render(PlanPanelComponent, { inputs: { items } });
  const region = screen.getByRole('region', { name: 'Plan agenta' });
  const toggle = screen.getByRole('button', { name: /plan/i });
  expect(toggle.getAttribute('aria-expanded')).toBe('true');
  // the global `.toggle` (settings switch, _forms.scss) adds a 14px bottom margin and skews the header
  expect(toggle.classList.contains('toggle'), 'no global class names').toBe(false);
  expect(region.textContent).toContain('2 z 5');
  const bar = screen.getByRole('progressbar');
  expect(bar.getAttribute('aria-valuenow')).toBe('2');
  expect(bar.getAttribute('aria-valuemax')).toBe('5');
  const steps = Array.from(region.querySelectorAll('li'));
  expect(steps.map((s) => s.className)).toEqual([
    'done',
    'done',
    'in_progress',
    'pending',
    'pending',
  ]);
  expect(steps[0].textContent).toContain('(zrobione)');
  expect(steps[2].textContent).toContain('(w toku)');
  expect(steps[2].getAttribute('aria-current')).toBe('step');

  toggle.click();
  await waitFor(() => expect(region.querySelector('ol')).toBeNull());
  expect(toggle.getAttribute('aria-expanded')).toBe('false');
  expect(region.textContent).toContain('Teraz: Dodaj walidację formularza');
});

test('ukończony plan', async () => {
  await render(PlanPanelComponent, {
    inputs: { items: items.map((i) => ({ ...i, status: 'done' as const })) },
  });
  screen.getByRole('button', { name: /plan/i }).click();
  await waitFor(() => expect(screen.getByRole('region').textContent).toContain('Gotowe'));
});
