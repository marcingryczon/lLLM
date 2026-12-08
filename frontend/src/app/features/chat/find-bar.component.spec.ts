import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { FindBarComponent } from './find-bar.component';

function feed(): HTMLElement {
  const el = document.createElement('div');
  el.innerHTML = `
    <div class="msg-content"><p>Jak postawić TabbyAPI w kontenerze?</p></div>
    <div class="msg-content"><p>Najprościej w <b>kontenerze</b>: docker compose.</p></div>
    <div class="msg-content"><p>A jak przekazać GPU do Kontenera?</p></div>`;
  document.body.appendChild(el);
  return el;
}

const highlight = (name: string) => CSS.highlights.get(name)?.size ?? 0;

async function setup() {
  const root = feed();
  const closed = vi.fn();
  const view = await render(FindBarComponent, { inputs: { root, version: 1 }, on: { closed } });
  const input = screen.getByRole('searchbox', { name: 'Szukaj w rozmowie' }) as HTMLInputElement;
  const type = (q: string) => {
    input.value = q;
    input.dispatchEvent(new Event('input'));
  };
  const key = (k: string, shiftKey = false) =>
    input.dispatchEvent(new KeyboardEvent('keydown', { key: k, shiftKey, bubbles: true }));
  return { root, closed, view, input, type, key };
}

test('wpisane słowo: licznik „1 z 3”, bieżące trafienie i pozostałe podświetlone', async () => {
  const { type } = await setup();
  expect(document.activeElement?.getAttribute('aria-label')).toBe('Szukaj w rozmowie');
  type('kontener');
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('1 z 3'));
  expect(highlight('find-current')).toBe(1);
  expect(highlight('find')).toBe(2);
});

test('Enter / Shift+Enter i przyciski przechodzą między trafieniami (w kółko)', async () => {
  const { type, key } = await setup();
  type('kontener');
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('1 z 3'));
  key('Enter');
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('2 z 3'));
  key('Enter', true);
  key('Enter', true);
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('3 z 3'));
  screen.getByRole('button', { name: 'Następne trafienie' }).click();
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('1 z 3'));
  screen.getByRole('button', { name: 'Poprzednie trafienie' }).click();
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('3 z 3'));
});

test('brak trafień; nowe wiadomości (version) liczą się od nowa', async () => {
  const { type, root, view } = await setup();
  type('zebra');
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('Brak trafień'));
  expect(highlight('find-current')).toBe(0);
  root.insertAdjacentHTML('beforeend', '<div class="msg-content">Zebra w kontenerze</div>');
  view.fixture.componentRef.setInput('version', 2);
  await waitFor(() => expect(screen.getByRole('status').textContent?.trim()).toBe('1 z 1'));
});

test('Esc i „Zamknij” zamykają pasek; po zamknięciu podświetlenia znikają', async () => {
  const { type, key, closed, view } = await setup();
  type('kontener');
  await waitFor(() => expect(highlight('find')).toBe(2));
  key('Escape');
  expect(closed).toHaveBeenCalledTimes(1);
  screen.getByRole('button', { name: 'Zamknij wyszukiwanie' }).click();
  expect(closed).toHaveBeenCalledTimes(2);
  view.fixture.destroy();
  expect(highlight('find') + highlight('find-current')).toBe(0);
});
