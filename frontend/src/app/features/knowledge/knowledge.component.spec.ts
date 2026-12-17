import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { KnowledgeComponent } from './knowledge.component';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import type { KnowledgeBase, KnowledgeProgress } from '../../core/types';

const base = (id: string, name: string, sources: string[] = []): KnowledgeBase => ({
  id,
  name,
  sources,
  docs: sources.length,
  chars: 1200,
  problems: [],
});

async function setup(list: KnowledgeBase[]) {
  let bases = [...list];
  const tauri = new TauriService();
  let progress: (p: KnowledgeProgress) => void = () => {};
  tauri.onKnowledgeProgress = async (handler) => {
    progress = handler;
    return () => {};
  };
  tauri.knowledgeBases = vi.fn(async () => [...bases]);
  tauri.saveKnowledgeBase = vi.fn(async (id, name) => {
    if (!id) bases = [...bases, base('nowa', name)];
    else bases = bases.map((b) => (b.id === id ? { ...b, name } : b));
    return id || 'nowa';
  });
  tauri.addKnowledgeFiles = vi.fn(async (id) => {
    bases = bases.map((b) => (b.id === id ? { ...b, sources: ['D:/Umowy'], docs: 3 } : b));
    return true;
  });
  tauri.removeKnowledgeSource = vi.fn(async (id) => {
    bases = bases.map((b) => (b.id === id ? { ...b, sources: [], docs: 0 } : b));
  });
  tauri.deleteKnowledgeBase = vi.fn(async (id) => {
    bases = bases.filter((b) => b.id !== id);
  });
  const state = new AppState();
  await render(KnowledgeComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  return { tauri, state, progress: (p: KnowledgeProgress) => progress(p) };
}

test('dodanie folderu do nowej bazy tworzy ją i czyta pliki', async () => {
  const { tauri, state } = await setup([]);
  screen.getByRole('button', { name: /dodaj folder/i }).click();
  expect(await screen.findByRole('button', { name: /usuń.*umowy/i })).toBeTruthy();
  expect(tauri.saveKnowledgeBase).toHaveBeenCalledWith('', expect.stringMatching(/\S/));
  expect(tauri.addKnowledgeFiles).toHaveBeenCalledWith('nowa', true);
  expect(screen.getByText(/3 pliki/)).toBeTruthy();
  expect(state.knowledgeBases(), 'the mode menu sees it at once').toHaveLength(1);
});

test('widać postęp czytania; w tym czasie nie da się zacząć drugiego', async () => {
  const { tauri, progress } = await setup([base('a', 'Kadry', ['D:/Kadry'])]);
  let finish = () => {};
  tauri.refreshKnowledge = vi.fn(() => new Promise<void>((r) => (finish = r)));
  const refresh = await screen.findByRole('button', { name: 'Odśwież' });
  await waitFor(() => expect((refresh as HTMLButtonElement).disabled).toBe(false));
  refresh.click();
  await screen.findByText(/czytam pliki/i);
  progress({ id: 'a', done: 2, total: 9 });
  expect(await screen.findByText(/2 z 9/)).toBeTruthy();
  expect((refresh as HTMLButtonElement).disabled).toBe(true);
  finish();
  await waitFor(() => expect(screen.queryByText(/czytam pliki/i)).toBeNull());
});

test('zmiana nazwy i usunięcie bazy po potwierdzeniu', async () => {
  const { tauri } = await setup([base('a', 'Kadry'), base('b', 'Umowy')]);
  const name = screen.getByRole<HTMLInputElement>('textbox', { name: /nazwa/i });
  await waitFor(() => expect(name.value).toBe('Kadry'));
  name.value = 'Kadry 2026';
  name.dispatchEvent(new Event('input'));
  name.dispatchEvent(new Event('change'));
  expect(await screen.findByRole('button', { name: /kadry 2026/i })).toBeTruthy();
  screen.getByRole('button', { name: 'Usuń bazę' }).click();
  const dialog = await screen.findByRole('dialog');
  expect(dialog.textContent).toContain('Kadry 2026');
  [...dialog.querySelectorAll('button')].find((b) => /usuń/i.test(b.textContent ?? ''))!.click();
  await waitFor(() => expect(name.value).toBe('Umowy'));
  expect(tauri.deleteKnowledgeBase).toHaveBeenCalledWith('a');
});
