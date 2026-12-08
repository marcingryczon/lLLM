import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { Router } from '@angular/router';
import { SearchPaletteComponent } from './search-palette.component';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import type { MessageHit, MessageSearch, Session } from '../../core/types';

const SESSIONS: Session[] = [
  {
    id: 's1',
    title: 'Serwer TabbyAPI w kontenerze',
    createdAt: 1,
    updatedAt: 300,
    projectDir: 'D:/srv',
    model: 'qwen',
    agent: true,
  },
  { id: 's2', title: 'Backup bazy Postgres', createdAt: 1, updatedAt: 200, projectDir: null },
  { id: 's3', title: 'Notatki z wdrożenia', createdAt: 1, updatedAt: 100, projectDir: null },
];

const hit = (
  sessionId: string,
  messageId: number | null,
  role: string,
  before: string,
  matched: string,
  after: string,
): MessageHit => ({
  sessionId,
  title: SESSIONS.find((s) => s.id === sessionId)!.title,
  messageId,
  role,
  before,
  matched,
  after,
  at: 100,
});

async function setup(results: MessageSearch = { hits: [], total: 0 }) {
  const tauri = new TauriService();
  tauri.listSessions = () => Promise.resolve(SESSIONS);
  tauri.searchMessages = vi.fn(() => Promise.resolve(results));
  const state = new AppState();
  state.searchOpen.set(true);
  const navigate = vi.fn(() => Promise.resolve(true));
  await render(SearchPaletteComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
      { provide: Router, useValue: { navigate } },
    ],
  });
  const input = (await screen.findByRole('combobox', {
    name: 'Szukaj w rozmowach',
  })) as HTMLInputElement;
  return { tauri, state, navigate, input };
}

function type(input: HTMLInputElement, text: string) {
  input.value = text;
  input.dispatchEvent(new Event('input'));
}

function key(input: HTMLInputElement, k: string) {
  input.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
}

test('puste pole: okno z fokusem pokazuje ostatnie rozmowy; Enter otwiera zaznaczoną', async () => {
  const { state, navigate, input } = await setup();
  expect(
    screen.getByRole('dialog', { name: 'Szukaj w rozmowach' }).getAttribute('aria-modal'),
  ).toBe('true');
  await waitFor(() => expect(document.activeElement).toBe(input));
  const list = await screen.findByRole('listbox', { name: 'Ostatnie rozmowy' });
  const options = [...list.querySelectorAll('[role=option]')];
  await waitFor(() => expect(options.length).toBe(3));
  expect(options[0].textContent).toContain('Serwer TabbyAPI w kontenerze');
  expect(options[0].getAttribute('aria-selected')).toBe('true');
  expect(input.getAttribute('aria-activedescendant')).toBe(options[0].id);
  key(input, 'ArrowDown');
  key(input, 'Enter');
  await waitFor(() => expect(state.sessionId()).toBe('s2'));
  expect(navigate).toHaveBeenCalledWith(['/chat']);
  expect(state.searchOpen()).toBe(false);
});

test('wyniki: tytuł i wiadomości z podświetleniem, rola, licznik; strzałki chodzą w kółko; wybór otwiera rozmowę przy wiadomości', async () => {
  const { tauri, state, input } = await setup({
    hits: [
      hit('s1', null, '', 'Serwer TabbyAPI w ', 'kontener', 'ze'),
      hit('s1', 12, 'assistant', '… najprościej w ', 'kontener', 'ze: przygotuj plik…'),
      hit('s3', 4, 'user', 'Który ', 'kontener', ' trzyma cache modeli?'),
    ],
    total: 3,
  });
  type(input, 'kontener');
  const list = await screen.findByRole('listbox', { name: 'Wyniki' });
  await waitFor(() => expect(list.querySelectorAll('[role=option]').length).toBe(3));
  expect(tauri.searchMessages).toHaveBeenCalledWith('kontener');
  const options = [...list.querySelectorAll<HTMLElement>('[role=option]')];
  expect(options[0].querySelector('mark')?.textContent).toBe('kontener');
  expect(options[1].textContent).toContain('Asystent');
  expect(
    options[1].querySelector('.palette-excerpt')?.textContent?.replace(/\s+/g, ' ').trim(),
  ).toBe('Asystent … najprościej w kontenerze: przygotuj plik…');
  expect(screen.getByText('3 wyniki')).toBeTruthy();

  key(input, 'ArrowUp');
  await waitFor(() =>
    expect(options[2].getAttribute('aria-selected'), 'up from the first wraps to the last').toBe(
      'true',
    ),
  );
  key(input, 'ArrowDown');
  key(input, 'ArrowDown');
  await waitFor(() => expect(options[1].getAttribute('aria-selected')).toBe('true'));
  expect(input.getAttribute('aria-activedescendant')).toBe(options[1].id);
  key(input, 'Enter');
  await waitFor(() => expect(state.sessionId()).toBe('s1'));
  expect(state.focusMessage()).toEqual({ sessionId: 's1', messageId: 12 });
  expect(state.model(), 'the session works with its own model').toBe('qwen');
  expect(state.project()).toBe('D:/srv');
});

test('brak wyników ma komunikat; Esc zamyka okno i nie dociera dalej', async () => {
  const { state, input } = await setup({ hits: [], total: 0 });
  type(input, 'zzz');
  expect(await screen.findByText('Nic nie pasuje do „zzz”.')).toBeTruthy();
  const outside = vi.fn();
  document.addEventListener('keydown', outside);
  key(input, 'Escape');
  document.removeEventListener('keydown', outside);
  expect(state.searchOpen()).toBe(false);
  expect(outside).not.toHaveBeenCalled();
});

test('starsza odpowiedź backendu nie nadpisuje nowszego zapytania', async () => {
  const { tauri, input } = await setup();
  let release!: (r: MessageSearch) => void;
  tauri.searchMessages = vi.fn((q: string) =>
    q === 'ko'
      ? new Promise<MessageSearch>((r) => (release = r))
      : Promise.resolve({ hits: [hit('s3', 4, 'user', '', 'kontener', '')], total: 1 }),
  );
  type(input, 'ko');
  await waitFor(() => expect(tauri.searchMessages).toHaveBeenCalledWith('ko'));
  type(input, 'kontener');
  await waitFor(() => expect(screen.getByText('1 wynik')).toBeTruthy());
  release({ hits: [hit('s2', 1, 'user', '', 'ko', '')], total: 1 });
  await new Promise((r) => setTimeout(r, 50));
  const options = screen.getByRole('listbox', { name: 'Wyniki' }).querySelectorAll('[role=option]');
  expect(options[0].textContent).toContain('Notatki z wdrożenia');
});
