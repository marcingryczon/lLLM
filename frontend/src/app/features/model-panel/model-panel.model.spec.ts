import { expect, test, vi } from 'vitest';
import { TauriService } from '../../core/tauri.service';
import { ModelPanelModel } from './model-panel.model';

function tauri() {
  const t = new TauriService();
  let loaded: string | null = 'Qwen';
  t.serverModels = vi.fn(() => Promise.resolve({ loaded, available: ['Qwen', 'gemma'] }));
  t.loadModel = vi.fn((name: string) => {
    loaded = name;
    return Promise.resolve();
  });
  t.unloadModel = vi.fn(() => {
    loaded = null;
    return Promise.resolve();
  });
  return t;
}

test('wczytuje załadowany model i listę z serwera', async () => {
  const m = new ModelPanelModel(tauri());
  await m.refresh();
  expect(m.models()).toEqual({ loaded: 'Qwen', available: ['Qwen', 'gemma'] });
  expect(m.error()).toBeNull();
});

test('ładowanie pokazuje postęp, a potem odświeża stan i zwraca nazwę modelu', async () => {
  const t = tauri();
  const m = new ModelPanelModel(t);
  await m.refresh();
  const pending = m.load('gemma');
  expect(m.busy()).toBe('gemma');
  expect(await pending).toBe(true);
  expect(m.busy()).toBeNull();
  expect(m.models()?.loaded).toBe('gemma');
  await m.unload();
  expect(m.models()?.loaded).toBeNull();
});

test('serwer bez zarządzania modelami: komunikat zamiast listy', async () => {
  const t = new TauriService();
  t.serverModels = () =>
    Promise.reject('Ten serwer nie obsługuje zarządzania modelami (to funkcja TabbyAPI).');
  const m = new ModelPanelModel(t);
  await m.refresh();
  expect(m.models()).toBeNull();
  expect(m.error()).toContain('TabbyAPI');
});

test('błąd ładowania (np. brak klucza administratora) zostaje w panelu', async () => {
  const t = tauri();
  t.loadModel = () => Promise.reject('Brak uprawnień (403) — ustaw klucz administratora TabbyAPI.');
  const m = new ModelPanelModel(t);
  expect(await m.load('gemma')).toBe(false);
  expect(m.error()).toContain('klucz administratora');
  expect(m.busy()).toBeNull();
});
