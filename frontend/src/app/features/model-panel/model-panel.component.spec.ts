import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { AppSettings, SettingsPatch } from '../../core/types';
import { ModelPanelComponent } from './model-panel.component';

function setup() {
  const tauri = new TauriService();
  let loaded: string | null = 'Qwen';
  tauri.serverModels = () => Promise.resolve({ loaded, available: ['Qwen', 'gemma'] });
  tauri.loadModel = vi.fn((name: string) => {
    loaded = name;
    return Promise.resolve();
  });
  tauri.unloadModel = () => Promise.resolve();
  const saved: SettingsPatch[] = [];
  tauri.saveSettings = (p: SettingsPatch) => {
    saved.push(p);
    return Promise.resolve({ ...(p as object) } as AppSettings);
  };
  const state = new AppState();
  state.setModel('Qwen');
  return { tauri, saved, state };
}

test('panel pokazuje załadowany model, a „Załaduj” ładuje inny i ustawia go w czacie', async () => {
  const { tauri, saved, state } = setup();
  await render(ModelPanelComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  expect(await screen.findByRole('dialog', { name: 'Model na serwerze' })).toBeTruthy();
  expect(await screen.findByText('załadowany')).toBeTruthy();
  (await screen.findByRole('button', { name: 'Załaduj gemma' })).click();
  await waitFor(() => expect(tauri.loadModel).toHaveBeenCalledWith('gemma'));
  await waitFor(() => expect(state.model()).toBe('gemma'));
  expect(saved).toContainEqual({ model: 'gemma' });
});

test('klucz administratora zapisuje się w ustawieniach', async () => {
  const { tauri, saved, state } = setup();
  await render(ModelPanelComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const key = (await screen.findByLabelText(/klucz administratora/i)) as HTMLInputElement;
  key.value = 'tajny-admin';
  key.dispatchEvent(new Event('input'));
  screen.getByRole('button', { name: 'Zapisz klucz' }).click();
  await waitFor(() => expect(saved).toContainEqual({ adminKey: 'tajny-admin' }));
});
