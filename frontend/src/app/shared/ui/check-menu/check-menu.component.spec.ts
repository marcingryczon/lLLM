import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { CheckMenuComponent } from './check-menu.component';

const setup = async (command: string, enabled: boolean) => {
  const saved = vi.fn();
  const opened = vi.fn();
  const check = { command, enabled, suggestions: ['npm run lint', 'npm run test'] };
  const view = await render(CheckMenuComponent, { inputs: { check }, on: { saved, opened } });
  screen.getByRole('button', { name: /sprawdzanie po zmianach/i }).click();
  view.detectChanges();
  return { saved, opened };
};

test('wybrana lub wpisana komenda od razu się włącza, pusta wyłącza sprawdzanie', async () => {
  const { saved, opened } = await setup('npm run lint', true);
  expect(opened).toHaveBeenCalledOnce();
  expect(screen.queryByRole('button', { name: 'npm run lint' }), 'already set').toBeNull();
  screen.getByRole('button', { name: 'npm run test' }).click();
  expect(saved).toHaveBeenLastCalledWith({ command: 'npm run test', enabled: true });
  const field = screen.getByRole<HTMLInputElement>('textbox', { name: /polecenie/i });
  field.value = '  cargo test ';
  field.dispatchEvent(new Event('change'));
  expect(saved).toHaveBeenLastCalledWith({ command: 'cargo test', enabled: true });
  field.value = '';
  field.dispatchEvent(new Event('change'));
  expect(saved).toHaveBeenLastCalledWith({ command: '', enabled: false });
});

test('przełącznik wyłącza komendę bez jej kasowania; bez komendy nic nie włącza', async () => {
  const { saved } = await setup('npm run lint', true);
  screen.getByRole('switch').click();
  expect(saved).toHaveBeenLastCalledWith({ command: 'npm run lint', enabled: false });
});

test('bez komendy przełącznik jest nieaktywny', async () => {
  const { saved } = await setup('', false);
  const toggle = screen.getByRole('switch');
  expect(toggle.getAttribute('aria-disabled')).toBe('true');
  toggle.click();
  expect(saved).not.toHaveBeenCalled();
});
