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
  language: 'system',
  model: '',
  mcpServers: [],
  maxTokens: 4096,
  contextLength: 0,
  maxAgentSteps: 8,
  autoTitle: true,
  notifications: true,
  tray: true,
  closeToTray: false,
  quickAskShortcut: 'Ctrl+Alt+Q',
  dbBackup: true,
  dbBackupKeep: 7,
  backupMode: 'interval',
  backupEveryHours: 24,
  backupDir: '',
  toolRules: [],
  adminKey: '',
  minP: 0,
  repetitionPenalty: 1,
  webSearch: false,
  searxngUrl: '',
  speechUrl: '',
  speechModel: '',
  speechLanguage: '',
  speechVoice: '',
  computerUse: false,
  computerBlockedApps: [],
  updateCheck: true,
  updateUrl: '',
  memoryEnabled: true,
  mcpOnDemand: true,
  autoCompact: true,
  profiles: [],
  recentModels: [],
  modelChecks: [],
  prompts: [],
  assistants: [],
  reasoningEffort: '',
  modelEfforts: [],
  reconnectIntervalMs: 5000,
  reconnectMaxS: 300,
  seed: null,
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
  tauri.saveSettings = (p: unknown) => {
    calls.push(p);
    return Promise.resolve(baseSettings);
  };
  const m = new SettingsModel(tauri, { set: vi.fn() } as unknown as ThemeService);
  await m.load();
  m.setApiBase('http://192.168.0.5:5000/v1');
  m.setApiKey('sekret');
  m.setTemperature(1.1);
  await m.save();
  expect(calls).toHaveLength(1);
  expect(calls[0]).toMatchObject({
    apiBase: 'http://192.168.0.5:5000/v1',
    apiKey: 'sekret',
    temperature: 1.1,
  });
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

test('limit kroków agenta: 1–200, puste albo 0 = bez limitu', async () => {
  const m = makeServices();
  await m.load();
  m.setMaxAgentSteps(20);
  expect(m.form()!.maxAgentSteps).toBe(20);
  m.setMaxAgentSteps(0);
  expect(m.form()!.maxAgentSteps).toBe(0);
  m.setMaxAgentSteps(Number.NaN);
  expect(m.form()!.maxAgentSteps).toBe(0);
  m.setMaxAgentSteps(999);
  expect(m.form()!.maxAgentSteps).toBe(200);
});

test('kontekst modelu: liczba tokenów, 0 = automatycznie', async () => {
  const m = makeServices();
  await m.load();
  m.setContextLength(32768.7);
  expect(m.form()!.contextLength).toBe(32768);
  m.setContextLength(-5);
  expect(m.form()!.contextLength).toBe(0);
});

test('automatyczne tytuły sesji można wyłączyć', async () => {
  const m = makeServices();
  await m.load();
  m.setAutoTitle(false);
  expect(m.form()!.autoTitle).toBe(false);
});

test('powiadomienia systemowe można wyłączyć', async () => {
  const m = makeServices();
  await m.load();
  m.setNotifications(false);
  expect(m.form()!.notifications).toBe(false);
});

test('zasobnik, chowanie do zasobnika i skrót szybkiego pytania trafiają do formularza', async () => {
  const m = makeServices();
  await m.load();
  m.setTray(false);
  m.setCloseToTray(true);
  m.setQuickAskShortcut('Ctrl+Shift+L');
  expect(m.form()!.tray).toBe(false);
  expect(m.form()!.closeToTray).toBe(true);
  expect(m.form()!.quickAskShortcut).toBe('Ctrl+Shift+L');
});

test('reguły uprawnień: dodawanie, zmiana i usuwanie', async () => {
  const m = makeServices();
  await m.load();
  m.addRule();
  expect(m.form()!.toolRules).toEqual([{ action: 'allow', tool: 'run_command', pattern: '' }]);
  m.updateRule(0, { pattern: 'cargo test*' });
  m.addRule();
  m.updateRule(1, { action: 'deny', pattern: '*del *' });
  m.removeRule(0);
  expect(m.form()!.toolRules).toEqual([{ action: 'deny', tool: 'run_command', pattern: '*del *' }]);
  expect(m.saved()).toBe(false);
});

test('sampler: min P, repetition penalty i seed (puste = losowy)', async () => {
  const m = makeServices();
  await m.load();
  m.setMinP(0.05);
  m.setRepetitionPenalty(1.1);
  m.setSeed('42');
  expect(m.form()!.minP).toBe(0.05);
  expect(m.form()!.repetitionPenalty).toBe(1.1);
  expect(m.form()!.seed).toBe(42);
  m.setSeed('  ');
  expect(m.form()!.seed).toBeNull();
  m.setMinP(-1);
  expect(m.form()!.minP).toBe(0);
});

test('przełączenie profilu zapisuje od razu adres, klucz i model — inne niezapisane zmiany czekają na „Zapisz”', async () => {
  const m = makeServices({
    apiBase: 'http://pc:5000/v1',
    apiKey: 'k1',
    model: 'qwen',
    temperature: 0.7,
  });
  const sent: unknown[] = [];
  const tauri = (m as unknown as { tauri: TauriService }).tauri;
  const original = tauri.saveSettings;
  tauri.saveSettings = (p: never) => {
    sent.push(p);
    return original(p);
  };
  await m.load();
  m.setTemperature(1.3);
  const saved = await m.switchProfile({
    name: 'L',
    apiBase: 'http://laptop:1234/v1',
    apiKey: '',
    model: 'gemma',
    maxTokens: null,
    contextLength: null,
  });
  expect(sent).toEqual([{ apiBase: 'http://laptop:1234/v1', apiKey: '', model: 'gemma' }]);
  expect(saved?.apiBase).toBe('http://laptop:1234/v1');
  expect([m.form()!.apiBase, m.form()!.apiKey, m.form()!.model]).toEqual([
    'http://laptop:1234/v1',
    '',
    'gemma',
  ]);
  expect(m.form()!.temperature, 'the unsaved edit stays in the form').toBe(1.3);
  expect(saved?.temperature, '…and is not saved by the switch').toBe(0.7);
});

test('profil ma własną długość odpowiedzi i kontekst: przełączenie je ustawia, starszy profil (bez nich) zostawia bieżące', async () => {
  const m = makeServices({
    apiBase: 'http://pc:5000/v1',
    apiKey: 'k1',
    model: 'qwen',
    maxTokens: 32768,
    contextLength: 262144,
  });
  const sent: unknown[] = [];
  const tauri = (m as unknown as { tauri: TauriService }).tauri;
  const original = tauri.saveSettings;
  tauri.saveSettings = (p: never) => {
    sent.push(p);
    return original(p);
  };
  await m.load();
  await m.switchProfile({
    name: 'L',
    apiBase: 'http://laptop:1234/v1',
    apiKey: '',
    model: 'gemma',
    maxTokens: 4096,
    contextLength: 0,
  });
  expect(sent[0]).toEqual({
    apiBase: 'http://laptop:1234/v1',
    apiKey: '',
    model: 'gemma',
    maxTokens: 4096,
    contextLength: 0,
  });
  expect([m.form()!.maxTokens, m.form()!.contextLength]).toEqual([4096, 0]);
  await m.switchProfile({
    name: 'Stary',
    apiBase: 'http://pc:5000/v1',
    apiKey: 'k1',
    model: 'qwen',
    maxTokens: null,
    contextLength: null,
  });
  expect(sent[1]).toEqual({ apiBase: 'http://pc:5000/v1', apiKey: 'k1', model: 'qwen' });
  expect([m.form()!.maxTokens, m.form()!.contextLength]).toEqual([4096, 0]);
});

test('zmiana długości odpowiedzi lub kontekstu trafia też do aktywnego profilu (tego, który pasuje do połączenia)', async () => {
  const pc = {
    name: 'PC',
    apiBase: 'http://pc:5000/v1',
    apiKey: 'k1',
    model: 'qwen',
    maxTokens: 32768,
    contextLength: 262144,
  };
  const lap = {
    name: 'Laptop',
    apiBase: 'http://laptop:1234/v1',
    apiKey: '',
    model: 'gemma',
    maxTokens: 4096,
    contextLength: 8192,
  };
  const m = makeServices({
    apiBase: 'http://pc:5000/v1/',
    apiKey: 'k1',
    model: 'qwen',
    profiles: [pc, lap],
  });
  await m.load();
  m.setMaxTokens(16384);
  m.setContextLength(131072);
  expect(m.form()!.maxTokens).toBe(16384);
  expect(m.form()!.profiles).toEqual([{ ...pc, maxTokens: 16384, contextLength: 131072 }, lap]);
  expect(m.activeProfile()).toBe('PC');
});

test('profil połączenia: zapis z bieżącego formularza, wybór wypełnia formularz, usunięcie', async () => {
  const m = makeServices({ apiBase: 'http://pc:5000/v1', apiKey: 'k1', model: 'qwen' });
  await m.load();
  await m.saveProfile('  Tabby · PC ');
  expect(m.form()!.profiles).toEqual([
    {
      name: 'Tabby · PC',
      apiBase: 'http://pc:5000/v1',
      apiKey: 'k1',
      model: 'qwen',
      maxTokens: 4096,
      contextLength: 0,
    },
  ]);
  expect(m.saved()).toBe(true);
  m.setApiBase('http://127.0.0.1:1234/v1');
  m.setApiKey('');
  m.setModel('gemma');
  await m.saveProfile('Tabby · PC');
  expect(m.form()!.profiles).toHaveLength(1);
  expect(m.form()!.profiles[0].model).toBe('gemma');
  m.applyProfile({
    name: 'X',
    apiBase: 'http://x:1/v1',
    apiKey: 'kx',
    model: 'mx',
    maxTokens: null,
    contextLength: null,
  });
  expect([m.form()!.apiBase, m.form()!.apiKey, m.form()!.model]).toEqual([
    'http://x:1/v1',
    'kx',
    'mx',
  ]);
  await m.removeProfile('Tabby · PC');
  expect(m.form()!.profiles).toEqual([]);
});

test('edycja profilu: zmienia go na miejscu, odrzuca pustą i zajętą nazwę, aktywny przełącza połączenie', async () => {
  const pc = {
    name: 'PC',
    apiBase: 'http://pc:5000/v1',
    apiKey: 'k1',
    model: 'qwen',
    maxTokens: 4096,
    contextLength: 8192,
  };
  const lap = { ...pc, name: 'Laptop', apiBase: 'http://lap:1234/v1', apiKey: '', model: 'gemma' };
  const m = makeServices({
    apiBase: 'http://pc:5000/v1',
    apiKey: 'k1',
    model: 'qwen',
    profiles: [pc, lap],
  });
  await m.load();
  expect(m.activeProfile()).toBe('PC');

  expect(await m.updateProfile('Laptop', { ...lap, name: '  ' })).toBe('Podaj nazwę profilu.');
  expect(await m.updateProfile('Laptop', { ...lap, name: 'PC' })).toBe(
    'Profil o nazwie „PC” już istnieje.',
  );
  expect(m.form()!.profiles).toEqual([pc, lap]);

  expect(
    await m.updateProfile('Laptop', { ...lap, name: ' Laptop · LM ', model: 'gemma-4' }),
  ).toBeNull();
  expect(m.form()!.profiles).toEqual([pc, { ...lap, name: 'Laptop · LM', model: 'gemma-4' }]);
  expect(m.form()!.apiBase, 'an inactive profile leaves the connection alone').toBe(
    'http://pc:5000/v1',
  );
  expect(m.saved()).toBe(true);

  expect(
    await m.updateProfile('PC', { ...pc, apiBase: 'http://pc:5001/v1', model: 'qwen-2' }),
  ).toBeNull();
  expect([m.form()!.apiBase, m.form()!.model]).toEqual(['http://pc:5001/v1', 'qwen-2']);
  expect(m.activeProfile(), 'the edited active profile stays active').toBe('PC');
});

test('ostatnio używany model można usunąć z listy', async () => {
  const m = makeServices({ recentModels: ['a', 'b'] });
  await m.load();
  await m.removeRecentModel('a');
  expect(m.form()!.recentModels).toEqual(['b']);
  expect(m.saved()).toBe(true);
});

test('klucz administratora TabbyAPI ustawia się z formularza połączenia', async () => {
  const m = makeServices();
  await m.load();
  m.setAdminKey('  admin-sekret ');
  expect(m.form()!.adminKey).toBe('admin-sekret');
});

test('prompty pod /: dodanie, zmiana nazwy (bez ukośnika i spacji) i treści, usunięcie', async () => {
  const m = makeServices({ prompts: [{ name: 'recenzja', text: 'Przejrzyj kod.' }] });
  await m.load();
  m.addPrompt();
  expect(m.form()!.prompts).toHaveLength(2);
  m.updatePrompt(1, { name: '/moje testy' });
  m.updatePrompt(1, { text: 'Napisz testy.' });
  expect(m.form()!.prompts[1]).toEqual({ name: 'moje-testy', text: 'Napisz testy.' });
  m.removePrompt(0);
  expect(m.form()!.prompts.map((p) => p.name)).toEqual(['moje-testy']);
});

test('listy poziomów myślenia per model: dodanie, wzorzec, poziomy z tekstu, usunięcie', async () => {
  const m = makeServices();
  await m.load();
  m.addModelEfforts();
  m.updateModelEfforts(0, { model: 'gpt-oss*' });
  m.updateModelEfforts(0, { levels: ' Low, medium high,,HIGH ' });
  expect(m.form()!.modelEfforts).toEqual([
    { model: 'gpt-oss*', levels: ['low', 'medium', 'high'] },
  ]);
  m.removeModelEfforts(0);
  expect(m.form()!.modelEfforts).toEqual([]);
});

test('„Sprawdź teraz” zapisuje po cichu tylko adres serwera aktualizacji', async () => {
  const m = makeServices({ updateUrl: '' });
  const calls: unknown[] = [];
  await m.load();
  (m as unknown as { tauri: TauriService }).tauri.saveSettings = (p: unknown) => {
    calls.push(p);
    return Promise.resolve({ ...baseSettings, ...(p as object) } as AppSettings);
  };
  m.setUpdateUrl(' http://pc:8080 ');
  m.setTemperature(1.5);
  await m.saveUpdateUrl();
  expect(calls).toEqual([{ updateUrl: 'http://pc:8080' }]);
  expect(m.saved()).toBe(false);
  expect(m.form()!.temperature).toBe(1.5);
});

test('wyczyszczony adres aktualizacji wraca w polu jako domyślny', async () => {
  const m = makeServices({ updateUrl: 'http://pc:8080' });
  await m.load();
  (m as unknown as { tauri: TauriService }).tauri.saveSettings = () =>
    Promise.resolve({ ...baseSettings, updateUrl: 'https://domyslny' } as AppSettings);
  m.setUpdateUrl('');
  await m.saveUpdateUrl();
  expect(m.form()!.updateUrl).toBe('https://domyslny');
});

test('ponawianie połączenia: 0 albo puste = wyłączone / bez limitu, granice jak w backendzie', async () => {
  const m = makeServices();
  await m.load();
  m.setReconnectInterval(100);
  m.setReconnectMax(999999);
  expect([m.form()!.reconnectIntervalMs, m.form()!.reconnectMaxS]).toEqual([500, 86400]);
  m.setReconnectInterval(0);
  m.setReconnectMax(NaN);
  expect([m.form()!.reconnectIntervalMs, m.form()!.reconnectMaxS]).toEqual([0, 0]);
});

test('kopia bazy: przełącznik i liczba kopii (co najmniej 1, całkowita)', async () => {
  const m = makeServices();
  await m.load();
  m.setDbBackup(false);
  m.setDbBackupKeep(3.7);
  expect([m.form()!.dbBackup, m.form()!.dbBackupKeep]).toEqual([false, 3]);
  m.setDbBackupKeep(0);
  expect(m.form()!.dbBackupKeep).toBe(1);
});

test('spóźniona lista modeli poprzedniego serwera nie zastępuje nowej ani nie zgłasza błędu', async () => {
  const m = makeServices();
  await m.load();
  const tauri = (m as unknown as { tauri: TauriService }).tauri;
  const answers: { ok: (l: string[]) => void; fail: (e: unknown) => void }[] = [];
  tauri.refreshModels = () => new Promise((ok, fail) => answers.push({ ok, fail }));
  const fromA = m.refreshModels();
  const fromB = m.refreshModels();
  answers[1].ok(['model-b']);
  await fromB;
  answers[0].fail('Połączenie zmieniło się w czasie pobierania listy modeli');
  await fromA;
  expect(m.availableModels()).toEqual(['model-b']);
  expect(m.error()).toBeNull();
});

test('zapis profilu pod istniejącą nazwą zostawia jego identyfikator (rozmowy na nim zostają)', async () => {
  const pc = {
    id: 'pc-1',
    name: 'PC',
    apiBase: 'http://pc:5000/v1',
    apiKey: '',
    model: 'qwen',
    maxTokens: null,
    contextLength: null,
  };
  const m = makeServices({ apiBase: 'http://pc:5000/v1', model: 'qwen3', profiles: [pc] });
  await m.load();
  await m.saveProfile('PC');
  expect(m.form()!.profiles).toHaveLength(1);
  expect(m.form()!.profiles[0]).toMatchObject({ id: 'pc-1', model: 'qwen3' });
});
