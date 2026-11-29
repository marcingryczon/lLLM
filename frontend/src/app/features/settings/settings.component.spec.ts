import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { SettingsComponent } from './settings.component';
import { SettingsModel } from './settings.model';
import { AppState } from '../../core/app-state';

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
  });
  m.availableModels.set(['qwen3-8b', 'gemma-4-12b']);
  return m;
}

async function renderView() {
  const model = makeModel();
  const spyOnSave = vi.spyOn(model, 'save').mockResolvedValue(undefined);
  await render(SettingsComponent, {
    providers: [
      { provide: SettingsModel, useValue: model },
      { provide: AppState, useFactory: () => new AppState() },
    ],
  });
  return { model, spyOnSave };
}

test('skneruje formularz z wartosciami (dostepne pola)', async () => {
  await renderView();
  await waitFor(() => expect(screen.queryAllByRole('textbox').length).toBeGreaterThanOrEqual(1));
  const urlInput = screen.getByRole('textbox', { name: /^url api/i }) as HTMLInputElement;
  expect(urlInput.value).toBe('http://localhost:5000/v1');
  const range = screen.getByRole('spinbutton') as HTMLInputElement;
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