import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { SettingsComponent } from './settings.component';
import { SettingsModel } from './settings.model';
import { AppState } from '../../core/app-state';
import { ConnectionModel } from '../../core/connection.model';
import { TauriService } from '../../core/tauri.service';

function makeModel() {
  const m = new SettingsModel();
  m.form.set({
    apiBase: 'http://localhost:5000/v1',
    apiKey: 'klucz123',
    models: ['qwen3-8b', 'gemma-4-12b'],
    temperature: 0.7,
    topP: 0.95,
    stream: true,
    agentEnabled: false,
    theme: 'dark',
    model: '',
    mcpServers: [],
    maxTokens: 4096,
    systemPrompt: '',
    allowedDirs: [],
  });
  m.availableModels.set(['qwen3-8b', 'gemma-4-12b']);
  return m;
}

async function renderView() {
  const model = makeModel();
  const spyOnSave = vi.spyOn(model, 'save').mockResolvedValue(undefined);
  const tauri = new TauriService();
  tauri.testConnection = vi.fn(() =>
    Promise.resolve({ ok: true, message: 'Połączono · 2 modele · 40 ms', models: ['qwen3-27b', 'x'], status: 200, latencyMs: 40 }),
  );
  const connection = new ConnectionModel(tauri);
  const state = new AppState();
  await render(SettingsComponent, {
    providers: [
      { provide: SettingsModel, useValue: model },
      { provide: AppState, useValue: state },
      { provide: ConnectionModel, useValue: connection },
    ],
  });
  return { model, spyOnSave, tauri, state };
}

test('skneruje formularz z wartosciami (dostepne pola)', async () => {
  await renderView();
  await waitFor(() => expect(screen.queryAllByRole('textbox').length).toBeGreaterThanOrEqual(1));
  const urlInput = screen.getByRole('textbox', { name: /^url api/i }) as HTMLInputElement;
  expect(urlInput.value).toBe('http://localhost:5000/v1');
  const range = screen.getByRole('spinbutton', { name: /temperatura/i }) as HTMLInputElement;
  expect(range.value).toBe('0.7');
});

test('zmiana wartosci i zapis wywoluja model.save z poprawnym patchem', async () => {
  const { model, spyOnSave } = await renderView();
  const urlInput = screen.getByRole('textbox', { name: /^url api/i }) as HTMLInputElement;
  urlInput.value = 'http://192.168.0.5:5000/v1';
  urlInput.dispatchEvent(new Event('input'));
  const save = (await screen.findByRole('button', { name: /zapisz/i })) as HTMLButtonElement;
  save.click();
  await waitFor(() => expect(spyOnSave).toHaveBeenCalled());
  expect(spyOnSave).toHaveBeenCalledAfter;
  expect(model.form()!.apiBase).toBe('http://192.168.0.5:5000/v1');
});

test('„Testuj połączenie” sprawdza wartości z formularza i pokazuje wynik', async () => {
  const { tauri, model } = await renderView();
  const btn = (await screen.findByRole('button', { name: /testuj połączenie/i })) as HTMLButtonElement;
  btn.click();
  await waitFor(() =>
    expect(tauri.testConnection).toHaveBeenCalledWith({ apiBase: 'http://localhost:5000/v1', apiKey: 'klucz123' }),
  );
  expect(await screen.findByText(/połączono · 2 modele/i)).toBeTruthy();
  // modele z udanego testu zasilają listę podpowiedzi
  expect(model.availableModels()).toEqual(['qwen3-27b', 'x']);
});

test('max tokens, prompt systemowy i ręcznie wpisany model trafiają do formularza', async () => {
  const { model } = await renderView();
  const max = screen.getByRole('spinbutton', { name: /max tokens/i }) as HTMLInputElement;
  max.value = '2048';
  max.dispatchEvent(new Event('input'));
  const prompt = screen.getByRole('textbox', { name: /prompt systemowy/i }) as HTMLTextAreaElement;
  prompt.value = 'Bądź zwięzły.';
  prompt.dispatchEvent(new Event('input'));
  const modelInput = screen.getByRole('combobox', { name: /^model/i }) as HTMLInputElement;
  modelInput.value = 'moj-wlasny-model';
  modelInput.dispatchEvent(new Event('input'));
  expect(model.form()!.maxTokens).toBe(2048);
  expect(model.form()!.systemPrompt).toBe('Bądź zwięzły.');
  expect(model.form()!.model).toBe('moj-wlasny-model');
});

test('klucz API można odsłonić', async () => {
  await renderView();
  const key = document.getElementById('api-key') as HTMLInputElement;
  expect(key.type).toBe('password');
  (await screen.findByRole('button', { name: /pokaż klucz/i })).click();
  await waitFor(() => expect(key.type).toBe('text'));
});

test('zapisane ustawienia trafiają do stanu aplikacji (np. tryb agenta dla czatu)', async () => {
  const { model, state } = await renderView();
  model.setAgentEnabled(true);
  model.saved.set(true);
  await waitFor(() => expect(state.settings()?.agentEnabled).toBe(true));
});

test('dozwolone katalogi agenta edytuje się w ustawieniach', async () => {
  const { model } = await renderView();
  const dirs = screen.getByRole('textbox', { name: /dozwolone katalogi/i }) as HTMLTextAreaElement;
  dirs.value = 'D:\\Dane\nC:\\Projekty';
  dirs.dispatchEvent(new Event('input'));
  expect(model.form()!.allowedDirs).toEqual(['D:\\Dane', 'C:\\Projekty']);
});

test('dostawca ustawia adres API; etykieta nie jest przypisana do TabbyAPI', async () => {
  const { model } = await renderView();
  expect(screen.getByLabelText(/^url api$/i)).toBeTruthy();
  const preset = screen.getByRole('radio', { name: 'LM Studio' });
  preset.click();
  await waitFor(() => expect(model.form()!.apiBase).toBe('http://127.0.0.1:1234/v1'));
  expect(screen.getByRole('radio', { name: 'LM Studio' }).getAttribute('aria-checked')).toBe('true');
  screen.getByRole('radio', { name: 'OpenAI' }).click();
  await waitFor(() => expect(model.form()!.apiBase).toBe('https://api.openai.com/v1'));
  // a hand-typed address that matches no preset marks "Własny"
  const url = screen.getByLabelText(/^url api$/i) as HTMLInputElement;
  url.value = 'http://192.168.0.7:8080/v1';
  url.dispatchEvent(new Event('input'));
  await waitFor(() =>
    expect(screen.getByRole('radio', { name: 'Własny' }).getAttribute('aria-checked')).toBe('true'),
  );
});
