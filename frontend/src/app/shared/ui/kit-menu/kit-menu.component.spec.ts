import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { KitMenuComponent } from './kit-menu.component';
import type { KitItem } from '../../../core/types';

const item = (kind: KitItem['kind'], name: string, enabled: boolean): KitItem => ({
  kind,
  name,
  enabled,
  description: 'opis',
  path: `.agents/${name}.md`,
  text: '',
});

test('pliki w grupach, każdy z własnym przełącznikiem; drugi klik zwija listę', async () => {
  const toggled = vi.fn();
  const opened = vi.fn();
  const items = [item('rule', 'styl', true), item('skill', 'pdf', false)];
  await render(KitMenuComponent, { inputs: { items }, on: { toggled, opened } });
  const chip = screen.getByRole('button', { name: /1 z 2/ });
  chip.click();
  await screen.findByRole('group', { name: /folder .agents/i });
  expect(opened).toHaveBeenCalledOnce();
  expect(screen.getByRole('group', { name: /zasady/i }).textContent).toContain('styl');
  const pdf = screen.getByRole('switch', { name: 'pdf' });
  expect(pdf.getAttribute('aria-checked')).toBe('false');
  pdf.click();
  expect(toggled).toHaveBeenCalledWith(items[1]);
  chip.click();
  await waitFor(() => expect(screen.queryByRole('switch')).toBeNull());
  expect(opened, 'read again only when it opens').toHaveBeenCalledOnce();
});

test('bez plików panel mówi, co gdzie włożyć, i tworzy folder', async () => {
  const openFolder = vi.fn();
  await render(KitMenuComponent, { inputs: { items: [] }, on: { openFolder } });
  screen.getByRole('button', { name: /folder .agents/i }).click();
  expect((await screen.findByRole('group', { name: /folder .agents/i })).textContent).toContain(
    'SKILL.md',
  );
  screen.getByRole('button', { name: /utwórz/i }).click();
  expect(openFolder).toHaveBeenCalledOnce();
});
