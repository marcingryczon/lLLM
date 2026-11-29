import { expect, test, vi } from 'vitest';
import { SettingsModel } from './settings.model';
import { TauriService } from '../../core/tauri.service';
import { ThemeService } from '../../core/theme.service';
import { AppSettings } from '../../core/types';

const baseSettings: AppSettings = {
  apiBase: 'http://localhost:5000/v1',
  apiKey: '',
  models: ['qwen3-8b'],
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
};

function makeServices(overrides: Partial<AppSettings> = {}, failSave = false) {
  const settings = { ...baseSettings, ...overrides };
  const tauri = new TauriService();
  tauri.getSettings = () => Promise.resolve(settings);
  tauri.saveSettings = (p: unknown) =>
    failSave
      ? Promise.reject(new Error('Błąd zapisu'))
      : Promise.resolve({ ...settings, ...(p as AppSettings) } as AppSettings);
  tauri.refreshModels = () => Promise.resolve(['gemma-4-12b', 'qwen3-8b']);
  const themeMock = { set: vi.fn() };
  return new SettingsModel(tauri, themeMock as unknown as ThemeService);
}

test('wczytuje ustawienia z backendu', async () => {
  const m = makeServices({ temperature: 1.2, apiKey: 'klucz' });
  await m.load();
  expect(m.form()!.temperature).toBe(1.2);
  expect(m.form()!.apiKey).toBe('klucz');
  expect(m.error()).toBeNull();
});

test('bruch bledu wczytywania trafia do error()', async () => {
  const tauri = new TauriService();
  tauri.getSettings = () => Promise.reject(new Error('Brak response'));
  const m = new SettingsModel(tauri, { set: vi.fn() } as unknown as ThemeService);
  await m.load();
  expect(m.error()).toContain('Brak');
});

test('save wysyla zmodyfikowane pola i potwierdza zapis', async () => {
  const calls: unknown[] = [];
  const tauri = new TauriService();
  tauri.getSettings = () => Promise.resolve(baseSettings);
  tauri.saveSettings = (p: unknown) => { calls.push(p); return Promise.resolve(baseSettings); };
  const m = new SettingsModel(tauri, { set: vi.fn() } as unknown as ThemeService);
  await m.load();
  m.setApiBase('http://192.168.0.5:5000/v1');
  m.setApiKey('sekret');
  m.setTemperature(1.1);
  await m.save();
  expect(calls).toHaveLength(1);
  expect(calls[0]).toMatchObject({ apiBase: 'http://192.168.0.5:5000/v1', apiKey: 'sekret', temperature: 1.1 });
  expect(m.saved()).toBe(true);
});

test('error zapisu ustawia error() i nie flaguje saved', async () => {
  const m = makeServices({}, true);
  await m.load();
  await m.save();
  expect(m.error()).toContain('Błąd zapisu');
  expect(m.saved()).toBe(false);
});

test('odswiezenie pobiera dostepne modele', async () => {
  const m = makeServices();
  await m.load();
  await m.refreshModels();
  expect(m.availableModels()).toEqual(['gemma-4-12b', 'qwen3-8b']);
});

test('zmina motywu odraz savinga i dociera do ThemeService', async () => {
  const themeMock = { set: vi.fn() };
  const tauri = new TauriService();
  tauri.getSettings = () => Promise.resolve(baseSettings);
  const m = new SettingsModel(tauri, themeMock as unknown as ThemeService);
  await m.load();
  m.setTheme('light');
  expect(m.form()!.theme).toBe('light');
  expect(themeMock.set).toHaveBeenCalledWith('light');
});

test('max tokens i prompt systemowy trafiają do formularza', async () => {
  const m = makeServices();
  await m.load();
  m.setMaxTokens(1024);
  m.setSystemPrompt('Odpowiadaj po polsku.');
  expect(m.form()!.maxTokens).toBe(1024);
  expect(m.form()!.systemPrompt).toBe('Odpowiadaj po polsku.');
  expect(m.saved()).toBe(false);
});

test('dozwolone katalogi: jeden na linię, puste linie pomijane', async () => {
  const m = makeServices();
  await m.load();
  m.setAllowedDirs(' D:\\Dane \n\nC:\\Projekty\n');
  expect(m.form()!.allowedDirs).toEqual(['D:\\Dane', 'C:\\Projekty']);
});

