import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { MemoryComponent } from './memory.component';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import type { AppSettings, MemoryEntry } from '../../core/types';

function mockTauri(list: MemoryEntry[]) {
  let entries = [...list];
  const tauri = new TauriService();
  tauri.listMemories = vi.fn(async () => [...entries]);
  tauri.updateMemory = vi.fn(async (id, title, content) => {
    const e = { id, title, content, updatedMs: Date.now() };
    entries = [e, ...entries.filter((x) => x.id !== id)];
    return e;
  });
  tauri.createMemory = vi.fn(async (title, content) => ({
    id: 'nowy',
    title,
    content,
    updatedMs: Date.now(),
  }));
  tauri.deleteMemory = vi.fn(async (id) => {
    entries = entries.filter((x) => x.id !== id);
  });
  tauri.openMemoryFolder = vi.fn(async () => {});
  tauri.saveSettings = vi.fn(async (patch) => ({ memoryEnabled: true, ...patch }) as AppSettings);
  return tauri;
}

/** „Zapisz” turns on once the edit re-renders the view. */
async function clickSave(): Promise<void> {
  const save = screen.getByRole('button', { name: 'Zapisz' }) as HTMLButtonElement;
  await waitFor(() => expect(save.disabled).toBe(false));
  save.click();
}

async function renderView(
  list: MemoryEntry[] = [
    { id: 'kot', title: 'Kot', content: 'Ma na imię Filemon', updatedMs: 1 },
    { id: 'projekt', title: 'Projekt', content: 'lLLM', updatedMs: 0 },
  ],
) {
  const tauri = mockTauri(list);
  const state = new AppState();
  state.setSettings({ memoryEnabled: true } as AppSettings);
  await render(MemoryComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  return { tauri, state };
}

test('lista wpisów pamięci; pierwszy otwiera się w edytorze', async () => {
  await renderView();
  expect(await screen.findByRole('button', { name: /kot/i })).toBeTruthy();
  expect(screen.getByRole('button', { name: /projekt/i })).toBeTruthy();
  const title = screen.getByRole('textbox', { name: 'Tytuł' }) as HTMLInputElement;
  await waitFor(() => expect(title.value).toBe('Kot'));
  expect((screen.getByRole('textbox', { name: /treść/i }) as HTMLTextAreaElement).value).toBe(
    'Ma na imię Filemon',
  );
});

test('edycja i „Zapisz” zmieniają wpis', async () => {
  const { tauri } = await renderView();
  const content = (await screen.findByRole('textbox', { name: /treść/i })) as HTMLTextAreaElement;
  await waitFor(() => expect(content.value).toBe('Ma na imię Filemon'));
  content.value = 'Filemon, rudy kot';
  content.dispatchEvent(new Event('input'));
  await clickSave();
  await waitFor(() =>
    expect(tauri.updateMemory).toHaveBeenCalledWith('kot', 'Kot', 'Filemon, rudy kot'),
  );
});

test('„Usuń” pyta o potwierdzenie i usuwa wpis', async () => {
  const { tauri } = await renderView();
  (await screen.findByRole('button', { name: 'Usuń' })).click();
  (await screen.findByRole('button', { name: 'Usuń wpis' })).click();
  await waitFor(() => expect(tauri.deleteMemory).toHaveBeenCalledWith('kot'));
  await waitFor(() => expect(screen.queryByRole('button', { name: /kot/i })).toBeNull());
});

test('pusta pamięć podpowiada, jak ją zapełnić; „Nowy wpis” i folder', async () => {
  const { tauri } = await renderView([]);
  expect(await screen.findByText(/zapamiętaj, że/i)).toBeTruthy();
  screen.getByRole('button', { name: /otwórz folder/i }).click();
  expect(tauri.openMemoryFolder).toHaveBeenCalled();
  screen.getByRole('button', { name: /nowy wpis/i }).click();
  const title = screen.getByRole('textbox', { name: 'Tytuł' }) as HTMLInputElement;
  title.value = 'Projekt';
  title.dispatchEvent(new Event('input'));
  const content = screen.getByRole('textbox', { name: /treść/i }) as HTMLTextAreaElement;
  content.value = 'lLLM Desktop';
  content.dispatchEvent(new Event('input'));
  await clickSave();
  await waitFor(() => expect(tauri.createMemory).toHaveBeenCalledWith('Projekt', 'lLLM Desktop'));
});

test('przełącznik „Używaj w rozmowach” zapisuje ustawienie', async () => {
  const { tauri, state } = await renderView();
  const sw = await screen.findByRole('switch', { name: /używaj w rozmowach/i });
  expect(sw.getAttribute('aria-checked')).toBe('true');
  sw.click();
  await waitFor(() => expect(tauri.saveSettings).toHaveBeenCalledWith({ memoryEnabled: false }));
  await waitFor(() => expect(sw.getAttribute('aria-checked')).toBe('false'));
  expect(state.settings()?.memoryEnabled).toBe(false);
});
