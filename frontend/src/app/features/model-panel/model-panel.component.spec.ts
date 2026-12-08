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

const profile = (
  name: string,
  apiBase: string,
  model: string,
  maxTokens: number | null = null,
) => ({
  name,
  apiBase,
  apiKey: 'k-' + name,
  model,
  maxTokens,
  contextLength: null,
});

test('zapisane połączenia: aktywne zaznaczone, klik w inne przełącza serwer i model od razu', async () => {
  const { tauri, saved, state } = setup();
  state.setSettings({
    apiBase: 'http://localhost:5000',
    model: 'Qwen',
    profiles: [
      profile('Tabby', 'http://localhost:5000', 'Qwen'),
      profile('LM Studio', 'http://127.0.0.1:1234', 'gemma-4', 8192),
    ],
  } as unknown as AppSettings);
  const { fixture } = await render(ModelPanelComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const changed = vi.fn();
  fixture.componentInstance.changed.subscribe(changed);
  const active = await screen.findByRole('button', { name: /Tabby/ });
  expect(active.getAttribute('aria-current')).toBe('true');
  expect(active.textContent).toContain('aktywne');
  const other = screen.getByRole('button', { name: /LM Studio/ });
  expect(other.textContent).toContain('127.0.0.1:1234 · gemma-4');
  other.click();
  await waitFor(() =>
    expect(saved).toContainEqual({
      apiBase: 'http://127.0.0.1:1234',
      apiKey: 'k-LM Studio',
      model: 'gemma-4',
      maxTokens: 8192,
    }),
  );
  await waitFor(() => expect(state.model()).toBe('gemma-4'));
  expect(state.settings()?.apiBase).toBe('http://127.0.0.1:1234');
  expect(changed).toHaveBeenCalledWith('gemma-4');
});

test('bez pola klucza administratora — link prowadzi do Ustawienia → Połączenie', async () => {
  const { tauri, state } = setup();
  await render(ModelPanelComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  await screen.findByText('załadowany');
  expect(screen.queryByLabelText(/klucz administratora/i)).toBeNull();
  expect(screen.queryByText('Zapisane połączenia'), 'no profiles, no section').toBeNull();
  screen.getByRole('button', { name: 'Ustawienia połączeń i klucz administratora…' }).click();
  expect(state.settingsSection()).toBe('connection');
});
