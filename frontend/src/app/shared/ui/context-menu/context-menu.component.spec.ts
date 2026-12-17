import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { ContextMenuComponent } from './context-menu.component';

const item = (label: string, more = {}) => ({ label, run: vi.fn(), ...more });

test('menu obsługuje klawiaturę; wyłączona pozycja nic nie robi; Esc nie idzie dalej', async () => {
  const closed = vi.fn();
  const entries = [item('Otwórz'), item('Wytnij', { disabled: true }), null, item('Usuń')];
  await render(ContextMenuComponent, { inputs: { x: 20, y: 30, entries }, on: { closed } });
  const menu = await screen.findByRole('menu');
  await vi.waitFor(() => expect(document.activeElement).toBe(menu));
  expect(menu.getBoundingClientRect().left).toBe(20);
  expect(menu.getBoundingClientRect().top).toBe(30);
  const items = screen.getAllByRole('menuitem');
  const key = (k: string) =>
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true }));
  key('ArrowDown');
  expect(document.activeElement).toBe(items[0]);
  key('ArrowUp');
  expect(document.activeElement).toBe(items[2]);
  key('Home');
  key('ArrowDown');
  expect(document.activeElement).toBe(items[1]);
  items[1].click();
  expect(closed).not.toHaveBeenCalled();
  items[2].click();
  expect(closed).toHaveBeenLastCalledWith(entries[3]);
  const outside = vi.fn();
  document.addEventListener('keydown', outside);
  key('Escape');
  document.removeEventListener('keydown', outside);
  expect(closed).toHaveBeenLastCalledWith(undefined);
  expect(outside).not.toHaveBeenCalled();
});

test('przy krawędzi okna menu mieści się w całości', async () => {
  await render(ContextMenuComponent, {
    inputs: {
      x: window.innerWidth - 3,
      y: window.innerHeight - 3,
      entries: [item('Pierwsza'), item('Druga')],
    },
  });
  const menu = await screen.findByRole('menu');
  await vi.waitFor(() => {
    const box = menu.getBoundingClientRect();
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
    expect(box.bottom).toBeLessThanOrEqual(window.innerHeight);
    expect(box.left).toBeGreaterThan(0);
  });
});
