import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { ContextMeterComponent } from './context-meter.component';

test('pierścień pokazuje zajęty kontekst; liczby i „Kompaktuj” są pod kliknięciem', async () => {
  const compact = vi.fn();
  const { fixture } = await render(ContextMeterComponent, {
    inputs: { percent: 21, short: '48k / 229k', exact: '48 213 z 229 376 tokenów (21%)' },
    on: { compact },
  });
  const chip = screen.getByRole('button', { name: /kontekst.*48 213 z 229 376/i });
  expect(chip.textContent?.trim(), 'quiet while there is room').toBe('');
  expect(chip.querySelector('.ctx-ring-fill')?.getAttribute('stroke-dasharray')).toBe('21 100');
  chip.click();
  const panel = await screen.findByRole('dialog');
  expect(panel.textContent).toContain('48 213 z 229 376 tokenów (21%)');
  const button = screen.getByRole('button', { name: 'Kompaktuj rozmowę' }) as HTMLButtonElement;
  expect(button.disabled, 'nothing to summarize yet').toBe(true);
  fixture.componentRef.setInput('canCompact', true);
  await waitFor(() => expect(button.disabled).toBe(false));
  button.click();
  expect(compact).toHaveBeenCalledOnce();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
});

test('mało miejsca: procent widać od razu; nieznany limit: liczba tokenów zamiast pierścienia', async () => {
  const { fixture } = await render(ContextMeterComponent, {
    inputs: { percent: 84, short: '190k / 229k', exact: 'x' },
  });
  const chip = screen.getByRole('button');
  expect(chip.classList).toContain('warn');
  expect(chip.textContent).toContain('84%');
  fixture.componentRef.setInput('percent', null);
  fixture.componentRef.setInput('short', '1,2k');
  await waitFor(() => expect(chip.textContent).toContain('1,2k'));
  expect(chip.querySelector('.ctx-ring')).toBeNull();
});
