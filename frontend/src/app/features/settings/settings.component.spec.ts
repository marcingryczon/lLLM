import { expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { SettingsComponent } from './settings.component';
import { SettingsModel } from './settings.model';
import { AppState } from '../../core/app-state';
import { ConnectionModel } from '../../core/connection.model';
import type { ModelEfforts } from '../../core/types';
import { TauriService } from '../../core/tauri.service';
import { UpdateModel } from '../../core/update.model';
import { TestBed } from '@angular/core/testing';
import { I18nService } from '../../core/i18n/i18n';
import { setPlatform } from '../../core/platform';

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
  });
  m.availableModels.set(['qwen3-8b', 'gemma-4-12b']);
  return m;
}

async function renderView(extra: unknown[] = [], section?: string) {
  const model = makeModel();
  const spyOnSave = vi.spyOn(model, 'save').mockResolvedValue(undefined);
  const tauri = new TauriService();
  tauri.modelCapabilities = (_model: string, _session?: string, lists?: ModelEfforts[]) =>
    Promise.resolve({
      thinking: {
        control: 'levels' as const,
        levels: lists?.[0]?.levels ?? ['none', 'low', 'medium', 'high'],
        source: 'default' as const,
      },
      streamUsage: { supported: true, source: 'default' as const },
      tools: { supported: true, source: 'default' as const },
      vision: { supported: true, source: 'default' as const },
      confirmed: [],
    });
  tauri.probeModel = vi.fn(() =>
    Promise.resolve([
      {
        part: 'answer' as const,
        sent: 'zwykłe pytanie',
        observed: '„Zielony”',
        verdict: 'works' as const,
      },
      {
        part: 'tools' as const,
        sent: 'tools: lllm_test_value',
        observed: 'odmowa',
        verdict: 'fails' as const,
      },
    ]),
  );
  tauri.setModelCheck = vi.fn(() => Promise.resolve({} as never));
  tauri.testConnection = vi.fn(() =>
    Promise.resolve({
      ok: true,
      message: 'Połączono · 2 modele · 40 ms',
      models: ['qwen3-27b', 'x'],
      status: 200,
      latencyMs: 40,
    }),
  );
  tauri.checkUpdate = vi.fn(() =>
    Promise.resolve({
      currentVersion: '0.1.0',
      available: { version: '0.2.0', notes: 'Kolejka wiadomości', date: null },
    }),
  );
  tauri.appVersion = vi.fn(() => Promise.resolve('0.1.0'));
  tauri.installUpdate = vi.fn(() => new Promise<void>(() => {}));
  tauri.downloadUpdate = vi.fn(() => Promise.resolve('0.2.0'));
  tauri.installDownloadedUpdate = vi.fn(() => new Promise<void>(() => {}));
  tauri.onUpdateProgress = vi.fn(() => Promise.resolve(() => {}));
  tauri.onKnowledgeProgress = () => Promise.resolve(() => {});
  tauri.onTasksChanged = () => Promise.resolve(() => {});
  tauri.knowledgeBases = () => Promise.resolve([]);
  tauri.scheduledTasks = () => Promise.resolve([]);
  const connection = new ConnectionModel(tauri);
  const update = new UpdateModel(tauri);
  const state = new AppState();
  state.openSettings(section as never);
  tauri.listMcpServers = vi.fn(() => Promise.resolve([]));
  tauri.listMemories = vi.fn(() => Promise.resolve([]));
  await render(SettingsComponent, {
    providers: [
      { provide: SettingsModel, useValue: model },
      { provide: AppState, useValue: state },
      { provide: ConnectionModel, useValue: connection },
      { provide: UpdateModel, useValue: update },
      { provide: TauriService, useValue: tauri },
      ...(extra as never[]),
    ],
  });
  return { model, spyOnSave, tauri, state, update };
}

/** Switches the settings view to a section (tabs on the left). */
async function openTab(name: RegExp): Promise<void> {
  (await screen.findByRole('tab', { name })).click();
  await waitFor(() =>
    expect(screen.getByRole('tab', { name }).getAttribute('aria-selected')).toBe('true'),
  );
}

test('sekcje są zakładkami: widać jedną naraz, „Zapisz” jest zawsze dostępne', async () => {
  await renderView();
  const tabs = await screen.findAllByRole('tab');
  expect(tabs.map((t) => t.textContent?.trim()).at(-1)).toBe('Aktualizacje');
  expect(screen.getByRole('tab', { name: /połączenie/i }).getAttribute('aria-selected')).toBe(
    'true',
  );
  expect(screen.getByRole('textbox', { name: /^url api/i })).toBeTruthy();
  expect(screen.queryByRole('spinbutton', { name: /maks. długość odpowiedzi/i })).toBeNull();

  await openTab(/generowanie/i);
  expect(screen.getByRole('spinbutton', { name: /maks. długość odpowiedzi/i })).toBeTruthy();
  expect(screen.queryByRole('textbox', { name: /^url api/i })).toBeNull();
  expect(screen.getByRole('tabpanel').getAttribute('aria-labelledby')).toBe(
    screen.getByRole('tab', { name: /generowanie/i }).id,
  );
  expect(screen.getByRole('button', { name: /^zapisz$/i })).toBeTruthy();

  await openTab(/interfejs/i);
  expect(screen.getByRole('button', { name: 'Ciemny' })).toBeTruthy();
});

test('Interfejs: przełącznik „Powiadomienia systemowe” z opisem, kiedy się pojawiają', async () => {
  await renderView();
  await openTab(/interfejs/i);
  const sw = screen.getByRole('switch', { name: 'Powiadomienia systemowe' });
  expect(sw.getAttribute('aria-checked')).toBe('true');
  expect(screen.getByText(/okno lLLM jest w tle/)).toBeTruthy();
  sw.click();
  await waitFor(() => expect(sw.getAttribute('aria-checked')).toBe('false'));
  // a real button: Space and Enter work from the keyboard
  expect(sw.tagName).toBe('BUTTON');
  sw.focus();
  await userEvent.keyboard(' ');
  await waitFor(() => expect(sw.getAttribute('aria-checked')).toBe('true'));
  await userEvent.keyboard('{Enter}');
  await waitFor(() => expect(sw.getAttribute('aria-checked')).toBe('false'));
});

test('Interfejs: ikona w zasobniku, chowanie do zasobnika (tylko z ikoną) i skrót szybkiego pytania', async () => {
  await renderView();
  await openTab(/interfejs/i);
  const tray = screen.getByRole('switch', { name: 'Ikona w zasobniku systemowym' });
  const hide = screen.getByRole('switch', { name: 'Zamknięcie okna chowa je do zasobnika' });
  expect(tray.getAttribute('aria-checked')).toBe('true');
  expect(hide.getAttribute('aria-checked')).toBe('false');
  hide.click();
  await waitFor(() => expect(hide.getAttribute('aria-checked')).toBe('true'));
  tray.click();
  await waitFor(() =>
    expect(hide.getAttribute('aria-disabled'), 'no tray = nothing to hide to').toBe('true'),
  );
  const field = screen.getByRole('textbox', {
    name: 'Skrót szybkiego pytania',
  }) as HTMLInputElement;
  expect(field.value).toBe('Ctrl+Alt+Q');
  expect(screen.getByText(/Puste pole — bez skrótu/)).toBeTruthy();
});

test('każdy przełącznik w każdej zakładce to przycisk (Tab, Spacja, Enter)', async () => {
  await renderView();
  const tabs = screen.getAllByRole('tab').map((t) => t.textContent!.trim());
  let switches = 0;
  for (const name of tabs) {
    await openTab(new RegExp(name));
    for (const sw of screen.queryAllByRole('switch')) {
      switches++;
      expect(sw.tagName, name + ': ' + sw.getAttribute('aria-label')).toBe('BUTTON');
      expect(sw.getAttribute('type')).toBe('button');
    }
  }
  expect(switches).toBeGreaterThanOrEqual(7);
});

test('strzałki w liście zakładek przechodzą między sekcjami', async () => {
  await renderView();
  const first = await screen.findByRole('tab', { name: /połączenie/i });
  first.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
  await waitFor(() =>
    expect(screen.getByRole('tab', { name: /generowanie/i }).getAttribute('aria-selected')).toBe(
      'true',
    ),
  );
  await waitFor(() =>
    expect(document.activeElement).toBe(screen.getByRole('tab', { name: /generowanie/i })),
  );
  screen
    .getByRole('tab', { name: /generowanie/i })
    .dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
  await waitFor(() => expect(first.getAttribute('aria-selected')).toBe('true'));
});

test('widok ustawień nie przewija się przy minimalnym oknie (900×560)', async () => {
  // The window is position: fixed, so it sizes itself to the viewport: set the real minimum.
  await page.viewport(900, 560);
  // Sizes depend on the system's font: the layout of the system the test runs on.
  setPlatform(navigator.userAgent);
  await renderView();
  await screen.findAllByRole('tab');
  const view = document.querySelector('.settings-card') as HTMLElement;
  for (const tab of [
    /połączenie/i,
    /generowanie/i,
    /agent/i,
    /uprawnienia/i,
    /prompty/i,
    /myślenie/i,
    /interfejs/i,
    /aktualizacje/i,
  ]) {
    await openTab(tab);
    const panel = screen.getByRole('tabpanel');
    expect(panel.scrollHeight, String(tab)).toBeLessThanOrEqual(panel.clientHeight + 1);
    expect(view.scrollHeight, String(tab)).toBeLessThanOrEqual(view.clientHeight + 1);
  }
  await page.viewport(414, 896);
});

test('przewijana lista reguł ma odstęp od paska przewijania', async () => {
  await page.viewport(900, 560);
  const { model } = await renderView();
  model.form.update((f) => ({
    ...f!,
    toolRules: Array.from({ length: 14 }, (_, i) => ({
      action: 'allow',
      tool: 'run_command',
      pattern: `polecenie ${i}`,
    })),
  }));
  await openTab(/uprawnienia/i);
  const list = await waitFor(() => {
    const el = document.querySelector('.rules') as HTMLElement;
    expect(el.scrollHeight).toBeGreaterThan(el.clientHeight);
    return el;
  });
  // clientWidth ends where the scrollbar starts: the delete buttons must not touch it.
  const scrollbarLeft = list.getBoundingClientRect().left + list.clientLeft + list.clientWidth;
  for (const row of Array.from(list.querySelectorAll('.rule'))) {
    expect(scrollbarLeft - row.getBoundingClientRect().right).toBeGreaterThanOrEqual(6);
  }
  await page.viewport(414, 896);
});

test('skneruje formularz z wartosciami (dostepne pola)', async () => {
  await renderView();
  await waitFor(() => expect(screen.queryAllByRole('textbox').length).toBeGreaterThanOrEqual(1));
  const urlInput = screen.getByRole('textbox', { name: /^url api/i }) as HTMLInputElement;
  expect(urlInput.value).toBe('http://localhost:5000/v1');
  await openTab(/generowanie/i);
  const range = screen.getByRole('spinbutton', { name: /temperatura/i }) as HTMLInputElement;
  expect(range.value).toBe('0.7');
});

test('zmiana wartosci i zapis wywoluja model.save z poprawnym patchem', async () => {
  const { model, spyOnSave } = await renderView();
  const urlInput = screen.getByRole('textbox', { name: /^url api/i }) as HTMLInputElement;
  urlInput.value = 'http://192.168.0.5:5000/v1';
  urlInput.dispatchEvent(new Event('input'));
  const save = (await screen.findByRole('button', { name: /^zapisz$/i })) as HTMLButtonElement;
  save.click();
  await waitFor(() => expect(spyOnSave).toHaveBeenCalled());
  expect(spyOnSave).toHaveBeenCalledAfter;
  expect(model.form()!.apiBase).toBe('http://192.168.0.5:5000/v1');
});

test('„Testuj połączenie” sprawdza wartości z formularza i pokazuje wynik', async () => {
  const { tauri, model } = await renderView();
  const btn = (await screen.findByRole('button', {
    name: /testuj połączenie/i,
  })) as HTMLButtonElement;
  btn.click();
  await waitFor(() =>
    expect(tauri.testConnection).toHaveBeenCalledWith({
      apiBase: 'http://localhost:5000/v1',
      apiKey: 'klucz123',
    }),
  );
  expect(await screen.findByText(/połączono · 2 modele/i)).toBeTruthy();
  // modele z udanego testu zasilają listę podpowiedzi
  expect(model.availableModels()).toEqual(['qwen3-27b', 'x']);
});

test('max tokens, prompt systemowy i ręcznie wpisany model trafiają do formularza', async () => {
  const { model } = await renderView();
  await openTab(/generowanie/i);
  const max = screen.getByRole('spinbutton', {
    name: /maks. długość odpowiedzi/i,
  }) as HTMLInputElement;
  max.value = '2048';
  max.dispatchEvent(new Event('input'));
  const prompt = screen.getByRole('textbox', { name: /prompt systemowy/i }) as HTMLTextAreaElement;
  prompt.value = 'Bądź zwięzły.';
  prompt.dispatchEvent(new Event('input'));
  await openTab(/połączenie/i);
  const modelInput = screen.getByRole('textbox', { name: /^model/i }) as HTMLInputElement;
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
  await openTab(/agent/i);
  const dirs = screen.getByRole('textbox', { name: /dozwolone katalogi/i }) as HTMLTextAreaElement;
  dirs.value = 'D:\\Dane\nC:\\Projekty';
  dirs.dispatchEvent(new Event('input'));
  expect(model.form()!.allowedDirs).toEqual(['D:\\Dane', 'C:\\Projekty']);
});

test('profile połączenia: klik przełącza od razu (zapis + stan aplikacji), „Zapisz jako profil” dodaje, × usuwa', async () => {
  const { model, tauri, state } = await renderView();
  tauri.saveSettings = vi.fn((p: unknown) => Promise.resolve(p as never));
  const switched = vi.spyOn(model, 'switchProfile').mockImplementation(async (p) => {
    model.form.update((f) => ({ ...f!, apiBase: p.apiBase, apiKey: p.apiKey, model: p.model }));
    return model.form();
  });
  model.form.update((f) => ({
    ...f!,
    profiles: [
      {
        name: 'LM Studio · laptop',
        apiBase: 'http://127.0.0.1:1234/v1',
        apiKey: '',
        model: 'gemma-4-12b',
        maxTokens: null,
        contextLength: null,
      },
    ],
  }));
  const chip = await screen.findByRole('button', { name: 'LM Studio · laptop' });
  expect(chip.getAttribute('aria-pressed')).toBe('false');
  chip.click();
  await waitFor(() => expect(model.form()!.apiBase).toBe('http://127.0.0.1:1234/v1'));
  expect(switched).toHaveBeenCalledOnce();
  expect(model.form()!.model).toBe('gemma-4-12b');
  await waitFor(() =>
    expect(state.settings()?.apiBase, 'the app uses the new server at once').toBe(
      'http://127.0.0.1:1234/v1',
    ),
  );
  await waitFor(() => expect(chip.getAttribute('aria-pressed')).toBe('true'));

  screen.getByRole('button', { name: /zapisz jako profil/i }).click();
  const name = (await screen.findByRole('textbox', { name: /nazwa profilu/i })) as HTMLInputElement;
  name.value = 'Tabby · PC';
  name.dispatchEvent(new Event('input'));
  screen.getByRole('button', { name: /^zapisz profil$/i }).click();
  await waitFor(() =>
    expect(model.form()!.profiles.map((p) => p.name)).toEqual(['LM Studio · laptop', 'Tabby · PC']),
  );

  screen.getByRole('button', { name: /usuń profil lm studio · laptop/i }).click();
  const confirm = await screen.findByRole('dialog', {
    name: /usunąć połączenie „lm studio · laptop”/i,
  });
  within(confirm).getByRole('button', { name: 'Anuluj' }).click();
  await waitFor(() =>
    expect(screen.queryByRole('dialog', { name: /usunąć połączenie/i })).toBeNull(),
  );
  expect(model.form()!.profiles, 'Anuluj keeps the profile').toHaveLength(2);

  screen.getByRole('button', { name: /usuń profil lm studio · laptop/i }).click();
  const again = await screen.findByRole('dialog', { name: /usunąć połączenie/i });
  within(again).getByRole('button', { name: 'Usuń' }).click();
  await waitFor(() => expect(model.form()!.profiles.map((p) => p.name)).toEqual(['Tabby · PC']));
  expect(screen.queryByRole('dialog', { name: /usunąć połączenie/i })).toBeNull();
  expect(screen.queryByRole('radio', { name: 'Ollama' })).toBeNull();
});

test('edycja zapisanego połączenia (makieta Ustawienia v23): ołówek otwiera formularz, „Zapisz zmiany” zapisuje, błąd nazwy widać', async () => {
  const { model, tauri } = await renderView();
  tauri.saveSettings = vi.fn((p: unknown) => Promise.resolve(p as never));
  const base = { apiKey: '', maxTokens: null, contextLength: null };
  model.form.update((f) => ({
    ...f!,
    profiles: [
      { ...base, name: 'Tabby · PC', apiBase: 'http://pc:5000/v1', model: 'qwen' },
      { ...base, name: 'Laptop', apiBase: 'http://lap:1234/v1', model: 'gemma' },
    ],
  }));
  const pencil = await screen.findByRole('button', { name: 'Edytuj profil Laptop' });
  pencil.click();
  const box = await screen.findByRole('group', { name: 'Edytujesz: Laptop' });
  expect(pencil.getAttribute('aria-expanded')).toBe('true');
  const nameField = within(box).getByRole('textbox', { name: 'Nazwa' }) as HTMLInputElement;
  await waitFor(() => expect(document.activeElement).toBe(nameField));
  expect((within(box).getByRole('textbox', { name: 'URL API' }) as HTMLInputElement).value).toBe(
    'http://lap:1234/v1',
  );

  nameField.value = 'Tabby · PC';
  nameField.dispatchEvent(new Event('input'));
  within(box).getByRole('button', { name: 'Zapisz zmiany' }).click();
  expect((await within(box).findByRole('alert')).textContent).toContain('już istnieje');

  nameField.value = 'Laptop · LM';
  nameField.dispatchEvent(new Event('input'));
  const modelField = within(box).getByRole('textbox', { name: 'Model' }) as HTMLInputElement;
  modelField.value = 'gemma-4';
  modelField.dispatchEvent(new Event('input'));
  within(box).getByRole('button', { name: 'Zapisz zmiany' }).click();
  await waitFor(() =>
    expect(model.form()!.profiles[1]).toMatchObject({ name: 'Laptop · LM', model: 'gemma-4' }),
  );
  await waitFor(() => expect(screen.queryByRole('group', { name: /edytujesz/i })).toBeNull());
  await waitFor(() =>
    expect(document.activeElement).toBe(
      screen.getByRole('button', { name: 'Edytuj profil Laptop · LM' }),
    ),
  );

  screen.getByRole('button', { name: 'Edytuj profil Laptop · LM' }).click();
  const box2 = await screen.findByRole('group', { name: /edytujesz/i });
  (within(box2).getByRole('textbox', { name: 'Nazwa' }) as HTMLInputElement).dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
  );
  await waitFor(() => expect(screen.queryByRole('group', { name: /edytujesz/i })).toBeNull());
  expect(model.form()!.profiles[1].name, 'Esc cancels the edit').toBe('Laptop · LM');
});

test('lista modeli: modele z serwera i ostatnio używane (usuwalne), wybór wpisuje nazwę', async () => {
  const { model, tauri } = await renderView();
  tauri.saveSettings = vi.fn((p: unknown) => Promise.resolve(p as never));
  model.form.update((f) => ({
    ...f!,
    model: 'qwen3-8b',
    recentModels: ['Mistral-Small-4', 'qwen3-8b'],
  }));
  screen.getByRole('button', { name: /pokaż listę modeli/i }).click();
  const list = await screen.findByRole('listbox', { name: 'Modele' });
  const server = screen.getByRole('group', { name: 'Na serwerze' });
  expect(server.textContent).toContain('gemma-4-12b');
  const recent = screen.getByRole('group', { name: 'Ostatnio używane' });
  expect(recent.textContent).toContain('Mistral-Small-4');
  expect(list).toBeTruthy();
  screen.getByRole('button', { name: 'Usuń z ostatnich: Mistral-Small-4' }).click();
  await waitFor(() => expect(model.form()!.recentModels).toEqual(['qwen3-8b']));
  screen.getByRole('option', { name: 'gemma-4-12b' }).click();
  await waitFor(() => expect(model.form()!.model).toBe('gemma-4-12b'));
  await waitFor(() => expect(screen.queryByRole('listbox', { name: 'Modele' })).toBeNull());
});

test('zakładka Uprawnienia: lista reguł z akcją, narzędziem i wzorcem', async () => {
  const { model } = await renderView();
  model.addRule();
  model.updateRule(0, { pattern: 'cargo test*' });
  await openTab(/uprawnienia/i);
  const pattern = (await screen.findByRole('textbox', {
    name: 'Wzorzec reguły 1',
  })) as HTMLInputElement;
  expect(pattern.value).toBe('cargo test*');
  screen.getByRole('radio', { name: 'Blokuj' }).click();
  await waitFor(() => expect(model.form()!.toolRules[0].action).toBe('deny'));
  const tool = screen.getByRole('combobox', { name: 'Narzędzie reguły 1' }) as HTMLInputElement;
  tool.value = 'mcp__github__*';
  tool.dispatchEvent(new Event('input'));
  expect(model.form()!.toolRules[0].tool).toBe('mcp__github__*');
  // own list in the app's style (no native datalist): ▾ opens it, picking fills the field
  expect(tool.getAttribute('list')).toBeNull();
  screen.getByRole('button', { name: 'Pokaż narzędzia reguły 1' }).click();
  const list = await screen.findByRole('listbox', { name: 'Narzędzia' });
  const options = Array.from(list.querySelectorAll('[role=option]')).map((o) =>
    o.textContent?.trim(),
  );
  expect(options).toContain('run_command');
  expect(options).toContain('start_process');
  expect(options).toContain('mcp__*');
  (
    Array.from(list.querySelectorAll('[role=option]')).find(
      (o) => o.textContent?.trim() === 'write_file',
    ) as HTMLElement
  ).click();
  await waitFor(() => expect(model.form()!.toolRules[0].tool).toBe('write_file'));
  await waitFor(() => expect(screen.queryByRole('listbox', { name: 'Narzędzia' })).toBeNull());
  // the list's scrollbar keeps its own lane, so it never covers the × buttons
  expect(getComputedStyle(document.querySelector('.rules')!).scrollbarGutter).toBe('stable');
  screen.getByRole('button', { name: /dodaj regułę/i }).click();
  await waitFor(() => expect(model.form()!.toolRules.length).toBe(2));
  screen.getByRole('button', { name: 'Usuń regułę 1' }).click();
  await waitFor(() => expect(model.form()!.toolRules.map((r) => r.tool)).toEqual(['run_command']));
});

test('Generowanie: pola Min P, Repetition penalty i Seed', async () => {
  const { model } = await renderView();
  await openTab(/generowanie/i);
  const seed = screen.getByRole('textbox', { name: /seed/i }) as HTMLInputElement;
  seed.value = '7';
  seed.dispatchEvent(new Event('input'));
  const minP = screen.getByRole('spinbutton', { name: /min p/i }) as HTMLInputElement;
  minP.value = '0.1';
  minP.dispatchEvent(new Event('input'));
  expect(model.form()!.seed).toBe(7);
  expect(model.form()!.minP).toBe(0.1);
  expect(screen.getByRole('spinbutton', { name: /repetition penalty/i })).toBeTruthy();
});

test('zakładka Agent: dostęp do internetu i adres SearXNG', async () => {
  const { model } = await renderView();
  await openTab(/agent/i);
  const web = screen.getByRole('switch', { name: /dostęp do internetu/i });
  expect(web.getAttribute('aria-checked')).toBe('false');
  web.click();
  await waitFor(() => expect(web.getAttribute('aria-checked')).toBe('true'));
  expect(model.form()!.webSearch).toBe(true);
  const sx = screen.getByRole('textbox', { name: /adres searxng/i }) as HTMLInputElement;
  sx.value = ' http://localhost:8080 ';
  sx.dispatchEvent(new Event('input'));
  expect(model.form()!.searxngUrl).toBe('http://localhost:8080');
});

test('zakładka Agent: sterowanie komputerem (domyślnie wyłączone) i zablokowane programy', async () => {
  const { model } = await renderView();
  await openTab(/agent/i);
  const computer = screen.getByRole('switch', { name: /sterowanie komputerem/i });
  expect(computer.getAttribute('aria-checked')).toBe('false');
  computer.click();
  await waitFor(() => expect(computer.getAttribute('aria-checked')).toBe('true'));
  expect(model.form()!.computerUse).toBe(true);
  const apps = screen.getByRole('textbox', {
    name: /zablokowane programy/i,
  }) as HTMLTextAreaElement;
  apps.value = ' KeePass.exe , ,bank.exe';
  apps.dispatchEvent(new Event('input'));
  expect(model.form()!.computerBlockedApps).toEqual(['keepass.exe', 'bank.exe']);
});

test('Generowanie: kompaktowanie przy limicie kontekstu można wyłączyć', async () => {
  const { model } = await renderView();
  await openTab(/generowanie/i);
  const auto = screen.getByRole('switch', { name: /kompaktuj automatycznie/i });
  expect(auto.getAttribute('aria-checked')).toBe('true');
  auto.click();
  await waitFor(() => expect(auto.getAttribute('aria-checked')).toBe('false'));
  expect(model.form()!.autoCompact).toBe(false);
});

test('zakładka Aktualizacje: sprawdzanie przy starcie i adres serwera', async () => {
  const { model } = await renderView();
  await openTab(/aktualizacje/i);
  const auto = screen.getByRole('switch', { name: /sprawdzaj aktualizacje przy starcie/i });
  expect(auto.getAttribute('aria-checked')).toBe('true');
  auto.click();
  await waitFor(() => expect(auto.getAttribute('aria-checked')).toBe('false'));
  expect(model.form()!.updateCheck).toBe(false);
  const url = screen.getByRole('textbox', {
    name: /adres serwera aktualizacji/i,
  }) as HTMLInputElement;
  url.value = ' https://nas.local/lllm/ ';
  url.dispatchEvent(new Event('input'));
  expect(model.form()!.updateUrl).toBe('https://nas.local/lllm/');
});

test('„Sprawdź teraz” zapisuje adres (bez „Zapisano”), pokazuje nową wersję i pozwala ją zainstalować', async () => {
  const { tauri, spyOnSave, model } = await renderView();
  const quiet = vi.spyOn(model, 'saveUpdateUrl').mockResolvedValue(undefined);
  await openTab(/aktualizacje/i);
  screen.getByRole('button', { name: /sprawdź teraz/i }).click();
  expect(await screen.findByText(/dostępna wersja 0\.2\.0/i)).toBeTruthy();
  expect(quiet).toHaveBeenCalled();
  expect(spyOnSave).not.toHaveBeenCalled();
  expect(tauri.checkUpdate).toHaveBeenCalled();
  expect(screen.getByText('Kolejka wiadomości')).toBeTruthy();
  expect(screen.getByText('0.1.0')).toBeTruthy();
  screen.getByRole('button', { name: /zainstaluj i uruchom ponownie/i }).click();
  await waitFor(() => expect(tauri.installUpdate).toHaveBeenCalled());
  expect(await screen.findByText(/pobieranie/i)).toBeTruthy();
});

test('„Pobierz” ściąga aktualizację bez instalacji; instaluje dopiero kliknięcie „Zainstaluj”', async () => {
  const { tauri, model } = await renderView();
  vi.spyOn(model, 'saveUpdateUrl').mockResolvedValue(undefined);
  await openTab(/aktualizacje/i);
  screen.getByRole('button', { name: /sprawdź teraz/i }).click();
  (await screen.findByRole('button', { name: /^pobierz$/i })).click();
  expect(await screen.findByText(/pobrano wersję 0\.2\.0/i)).toBeTruthy();
  expect(tauri.downloadUpdate).toHaveBeenCalled();
  expect(tauri.installDownloadedUpdate).not.toHaveBeenCalled();
  expect(screen.queryByRole('button', { name: /^pobierz$/i })).toBeNull();
  screen.getByRole('button', { name: /zainstaluj i uruchom ponownie/i }).click();
  await waitFor(() => expect(tauri.installDownloadedUpdate).toHaveBeenCalled());
  expect(tauri.installUpdate).not.toHaveBeenCalled();
});

test('openSettings(sekcja) (np. chip aktualizacji w pasku) otwiera od razu tę sekcję', async () => {
  await renderView([], 'updates');
  const tab = await screen.findByRole('tab', { name: /aktualizacje/i });
  expect(tab.getAttribute('aria-selected')).toBe('true');
});

test('Ustawienia to okno modalne nad aplikacją; sekcje: Pamięć, MCP i Statystyki w środku, Aktualizacje na końcu', async () => {
  const { state } = await renderView();
  const dialog = await screen.findByRole('dialog', { name: 'Ustawienia' });
  expect(dialog.getAttribute('aria-modal')).toBe('true');
  const tabs = within(dialog)
    .getAllByRole('tab')
    .map((t) => t.textContent?.trim());
  expect(tabs).toEqual([
    'Połączenie',
    'Generowanie',
    'Myślenie',
    'Agent',
    'Uprawnienia',
    'MCP',
    'Pamięć',
    'Wiedza',
    'Zadania',
    'Prompty',
    'Asystenci',
    'Interfejs',
    'Mowa',
    'Statystyki',
    'Dane',
    'Aktualizacje',
  ]);
  await openTab(/^pamięć$/i);
  await waitFor(() => expect(state.settingsSection()).toBe('memory'));
  expect(document.querySelector('app-memory')).not.toBeNull();
  expect(document.querySelector('.btn-save'), 'Pamięć saves its own entries').toBeNull();
  await openTab(/^mcp$/i);
  expect(document.querySelector('app-mcp')).not.toBeNull();
  await openTab(/statystyki/i);
  expect(document.querySelector('app-stats')).not.toBeNull();
  await openTab(/połączenie/i);
  expect(screen.getByRole('button', { name: 'Zapisz' })).toBeTruthy();
});

test('każda sekcja ma pasek z nazwą i ✕ nad treścią — ✕ niczego nie zasłania (makieta v19)', async () => {
  await renderView();
  for (const [tab, name] of [
    [/połączenie/i, 'Połączenie'],
    [/aktualizacje/i, 'Aktualizacje'],
    [/^mcp$/i, 'MCP'],
    [/^pamięć$/i, 'Pamięć'],
    [/statystyki/i, 'Statystyki'],
  ] as const) {
    await openTab(tab);
    const heading = await screen.findByRole('heading', { level: 2, name });
    const head = heading.closest('.section-head') as HTMLElement;
    const close = screen.getByRole('button', { name: 'Zamknij ustawienia' });
    expect(head.contains(close), name).toBe(true);
    const panel = document.querySelector('.settings-card > [role=tabpanel]') as HTMLElement;
    expect(close.getBoundingClientRect().bottom, name).toBeLessThanOrEqual(
      panel.getBoundingClientRect().top,
    );
  }
  // MCP, Pamięć and Statystyki lay out their own columns: no extra padding around them.
  expect(getComputedStyle(document.querySelector('.settings-embed')!).paddingTop).toBe('0px');
  // The embedded sections no longer repeat their name in a heading of their own.
  expect(screen.queryAllByRole('heading', { name: 'Statystyki' }).length).toBe(1);
});

test('okno Ustawień zamyka ✕, Esc i klik w tło', async () => {
  const { state } = await renderView();
  (await screen.findByRole('button', { name: 'Zamknij ustawienia' })).click();
  expect(state.settingsSection()).toBeNull();

  state.openSettings();
  const dialog = await screen.findByRole('dialog', { name: 'Ustawienia' });
  dialog.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  expect(state.settingsSection()).toBeNull();

  state.openSettings();
  await screen.findByRole('dialog', { name: 'Ustawienia' });
  (document.querySelector('.settings-backdrop') as HTMLElement).click();
  expect(state.settingsSection()).toBeNull();
});

test('zainstalowana wersja jest widoczna od razu: pod sekcjami i w zakładce Aktualizacje', async () => {
  const { tauri } = await renderView();
  expect(await screen.findByText('lLLM 0.1.0')).toBeTruthy();
  await openTab(/aktualizacje/i);
  expect(screen.getByText(/zainstalowana wersja/i).textContent).toContain('0.1.0');
  expect(tauri.checkUpdate).not.toHaveBeenCalled();
});

test('notatki nowej wersji są pokazane jako Markdown, bez gwiazdek', async () => {
  const { tauri } = await renderView();
  tauri.checkUpdate = vi.fn(() =>
    Promise.resolve({
      currentVersion: '0.1.0',
      available: { version: '0.3.0', notes: '- **Kompaktowanie** rozmowy', date: null },
    }),
  );
  await openTab(/aktualizacje/i);
  screen.getByRole('button', { name: /sprawdź teraz/i }).click();
  const strong = await screen.findByText('Kompaktowanie');
  expect(strong.tagName).toBe('STRONG');
  expect(screen.queryByText(/\*\*/)).toBeNull();
});

test('Połączenie: opcjonalny klucz administratora TabbyAPI', async () => {
  const { model } = await renderView();
  const input = (await screen.findByLabelText(
    /klucz administratora tabbyapi/i,
  )) as HTMLInputElement;
  expect(input.type).toBe('password');
  input.value = 'adm';
  input.dispatchEvent(new Event('input'));
  expect(model.form()!.adminKey).toBe('adm');
});

test('zakładka Prompty: lista promptów, edycja, dodawanie i usuwanie', async () => {
  const { model } = await renderView();
  model.form.update((f) => ({ ...f!, prompts: [{ name: 'recenzja', text: 'Przejrzyj kod.' }] }));
  await openTab(/^prompty$/i);
  const name = (await screen.findByLabelText(/nazwa promptu 1/i)) as HTMLInputElement;
  expect(name.value).toBe('recenzja');
  const text = screen.getByLabelText(/treść promptu 1/i) as HTMLTextAreaElement;
  text.value = 'Inna treść';
  text.dispatchEvent(new Event('input'));
  expect(model.form()!.prompts[0].text).toBe('Inna treść');
  screen.getByRole('button', { name: /dodaj prompt/i }).click();
  await waitFor(() => expect(model.form()!.prompts).toHaveLength(2));
  screen.getByRole('button', { name: /usuń prompt recenzja/i }).click();
  await waitFor(() => expect(model.form()!.prompts).toHaveLength(1));
});

test('zakładka Asystenci: nazwa, model, tryb agenta i prompt; dodawanie i usuwanie', async () => {
  const { model } = await renderView();
  model.form.update((f) => ({
    ...f!,
    assistants: [
      { id: 'rec', name: 'Recenzent', prompt: 'Recenzuj kod.', model: '', effort: '', agent: true },
    ],
  }));
  await openTab(/asystenci/i);
  const name = (await screen.findByLabelText('Nazwa asystenta 1')) as HTMLInputElement;
  expect(name.value).toBe('Recenzent');
  const mdl = screen.getByLabelText('Model asystenta Recenzent') as HTMLInputElement;
  expect(mdl.placeholder).toBe('model rozmowy');
  mdl.value = 'qwen';
  mdl.dispatchEvent(new Event('change'));
  expect(model.form()!.assistants[0].model).toBe('qwen');
  const mode = screen.getByRole('radiogroup', { name: 'Tryb agenta asystenta Recenzent' });
  expect(within(mode).getByRole('radio', { name: 'wł.' }).getAttribute('aria-checked')).toBe(
    'true',
  );
  within(mode).getByRole('radio', { name: 'domyślnie' }).click();
  await waitFor(() => expect(model.form()!.assistants[0].agent).toBeUndefined());
  const prompt = screen.getByLabelText('Prompt asystenta Recenzent') as HTMLTextAreaElement;
  prompt.value = 'Krótko.';
  prompt.dispatchEvent(new Event('input'));
  expect(model.form()!.assistants[0].prompt).toBe('Krótko.');
  const temp = screen.getByLabelText('Temperatura asystenta Recenzent') as HTMLInputElement;
  temp.value = '0.2';
  temp.dispatchEvent(new Event('change'));
  const effort = screen.getByLabelText('Myślenie asystenta Recenzent') as HTMLSelectElement;
  // The levels come from the backend's description of the model.
  await waitFor(() => expect([...effort.options].map((o) => o.value)).toContain('high'));
  effort.value = 'high';
  effort.dispatchEvent(new Event('change'));
  expect(model.form()!.assistants[0]).toMatchObject({ temperature: 0.2, effort: 'high' });
  temp.value = '';
  temp.dispatchEvent(new Event('change'));
  expect(model.form()!.assistants[0].temperature).toBeUndefined();
  const tools = screen.getByLabelText('Narzędzia asystenta Recenzent') as HTMLSelectElement;
  expect(tools.value).toBe('');
  tools.value = 'lean';
  tools.dispatchEvent(new Event('change'));
  expect(model.form()!.assistants[0].leanTools).toBe(true);
  tools.value = 'all';
  tools.dispatchEvent(new Event('change'));
  expect(model.form()!.assistants[0].leanTools).toBe(false);
  tools.value = '';
  tools.dispatchEvent(new Event('change'));
  expect(model.form()!.assistants[0].leanTools).toBeUndefined();
  screen.getByRole('button', { name: /dodaj asystenta/i }).click();
  await waitFor(() => expect(model.form()!.assistants).toHaveLength(2));
  expect(model.form()!.assistants[1]).toEqual({
    id: '',
    name: '',
    prompt: '',
    model: '',
    effort: '',
  });
  screen.getByRole('button', { name: 'Usuń asystenta Recenzent' }).click();
  await waitFor(() => expect(model.form()!.assistants).toHaveLength(1));
});

test('zakładka Myślenie: własne poziomy dla modeli (wzorzec nazwy, poziomy po przecinku)', async () => {
  const { model } = await renderView();
  model.form.update((f) => ({
    ...f!,
    modelEfforts: [{ model: 'gpt-oss*', levels: ['low', 'high'] }],
  }));
  await openTab(/^myślenie$/i);
  const pattern = (await screen.findByLabelText(/wzorzec modelu 1/i)) as HTMLInputElement;
  expect(pattern.value).toBe('gpt-oss*');
  const levels = screen.getByLabelText(/poziomy modelu 1/i) as HTMLInputElement;
  expect(levels.value).toBe('low, high');
  levels.value = 'low, medium, xhigh';
  levels.dispatchEvent(new Event('change'));
  expect(model.form()!.modelEfforts[0].levels).toEqual(['low', 'medium', 'xhigh']);
  screen.getByRole('button', { name: /dodaj model/i }).click();
  await waitFor(() => expect(model.form()!.modelEfforts).toHaveLength(2));
  screen.getByRole('button', { name: /usuń listę gpt-oss\*/i }).click();
  await waitFor(() => expect(model.form()!.modelEfforts).toHaveLength(1));
});

test('Aktualizacje: „Co nowego w <wersja>” w miejscu opisu aktualizacji, „Wszystkie wersje…” w szerokim oknie', async () => {
  const { tauri } = await renderView();
  tauri.releaseHistory = vi.fn(() =>
    Promise.resolve([
      { version: '0.1.0', notes: '- **Myślenie** per model' },
      { version: '0.0.9', notes: '- Rozgałęź rozmowę' },
    ]),
  );
  await openTab(/aktualizacje/i);
  // the installed version's notes, right in the tab (no update available)
  const box = await screen.findByRole('region', { name: /co nowego w 0\.1\.0/i });
  await waitFor(() => expect(box.querySelector('strong')?.textContent).toBe('Myślenie'));
  expect(box.textContent).not.toContain('Rozgałęź');
  screen.getByRole('button', { name: /wszystkie wersje/i }).click();
  const dialog = await screen.findByRole('dialog', { name: /co nowego w lllm/i });
  expect(dialog.classList).toContain('wide');
  expect(dialog.textContent).toContain('0.0.9');
  expect(dialog.textContent).toContain('Rozgałęź rozmowę');
  screen.getByRole('button', { name: /^ok$/i }).click();
  await waitFor(() => expect(screen.queryByRole('dialog', { name: /co nowego/i })).toBeNull());
});

test('Połączenie: ponawianie po utracie połączenia — co ile ms i przez ile sekund (jeden wiersz)', async () => {
  const { model } = await renderView();
  await openTab(/połączenie/i);
  const every = (await screen.findByLabelText(/ponawiaj co \(ms\)/i)) as HTMLInputElement;
  expect(every.closest('.reconnect-row')?.textContent).toMatch(
    /po utracie połączenia ponawiaj co\s*ms przez\s*s/i,
  );
  const span = screen.getByLabelText(/przez \(s\)/i) as HTMLInputElement;
  expect([every.value, span.value]).toEqual(['5000', '300']);
  every.value = '2000';
  every.dispatchEvent(new Event('input'));
  span.value = '';
  span.dispatchEvent(new Event('input'));
  expect([model.form()!.reconnectIntervalMs, model.form()!.reconnectMaxS]).toEqual([2000, 0]);
});

test('Interfejs: „Język” (makieta Ustawienia v24) — systemowy z nazwą, wybór zmienia interfejs od razu', async () => {
  const { model } = await renderView();
  model.form.update((f) => ({ ...f!, language: 'system' }));
  await openTab(/interfejs/i);
  const select = (await screen.findByRole('combobox', { name: 'Język' })) as HTMLSelectElement;
  expect([...select.options].map((o) => [o.value, o.textContent?.trim()])).toEqual([
    ['system', 'Systemowy (Polski)'],
    ['en', 'English'],
    ['pl', 'Polski'],
  ]);
  expect(select.value).toBe('system');
  select.value = 'en';
  select.dispatchEvent(new Event('change'));
  expect(model.form()!.language).toBe('en');
  const i18n = TestBed.inject(I18nService);
  await waitFor(() => expect(i18n.lang()).toBe('en'));
  expect(await screen.findByRole('combobox', { name: 'Language' })).toBeTruthy();
  expect(screen.getByText(/uses English/)).toBeTruthy();
});

test('zakładka Dane: eksport, import i kopia bazy w panelu', async () => {
  const tauri = new TauriService();
  tauri.backupInfo = vi.fn(async () => ({ dir: 'D:/b', count: 0, bytes: 0, lastMs: null }));
  await renderView([{ provide: TauriService, useValue: tauri }]);
  await openTab(/dane/i);
  expect(screen.getByRole('button', { name: 'Eksportuj do pliku…' })).toBeTruthy();
  expect(screen.getByRole('switch', { name: 'Twórz kopie zapasowe' })).toBeTruthy();
  expect(await screen.findByText('Nie ma jeszcze żadnej kopii.')).toBeTruthy();
});

test('każdy zapisany profil ma własny kontekst i długość odpowiedzi; pole w Generowaniu mówi, czyje jest', async () => {
  const { model, tauri } = await renderView();
  tauri.saveSettings = vi.fn((p: unknown) => Promise.resolve(p as never));
  const base = { apiKey: '', maxTokens: null, contextLength: null };
  model.form.update((f) => ({
    ...f!,
    apiBase: 'http://pc:5000/v1',
    apiKey: '',
    model: 'qwen',
    contextLength: 32768,
    profiles: [
      {
        ...base,
        name: 'Tabby · PC',
        apiBase: 'http://pc:5000/v1',
        model: 'qwen',
        contextLength: 32768,
      },
      { ...base, name: 'Laptop', apiBase: 'http://lap:1234/v1', model: 'gemma' },
    ],
  }));
  // The profile not in use gets its own context in its edit box.
  (await screen.findByRole('button', { name: 'Edytuj profil Laptop' })).click();
  const box = await screen.findByRole('group', { name: 'Edytujesz: Laptop' });
  const ctx = within(box).getByRole('spinbutton', { name: 'Kontekst modelu' }) as HTMLInputElement;
  expect(ctx.value).toBe('');
  ctx.value = '8192';
  ctx.dispatchEvent(new Event('input'));
  const max = within(box).getByRole('spinbutton', {
    name: 'Maks. długość odpowiedzi',
  }) as HTMLInputElement;
  max.value = '2048';
  max.dispatchEvent(new Event('input'));
  within(box).getByRole('button', { name: 'Zapisz zmiany' }).click();
  await waitFor(() =>
    expect(model.form()!.profiles[1]).toMatchObject({ contextLength: 8192, maxTokens: 2048 }),
  );
  expect(model.form()!.contextLength, 'the connection in use keeps its own').toBe(32768);
});

test('Generowanie: kontekst i długość odpowiedzi podpisane profilem, do którego trafiają', async () => {
  const { model } = await renderView([], 'generation');
  const base = { apiKey: '', maxTokens: null, contextLength: null };
  model.form.update((f) => ({
    ...f!,
    apiBase: 'http://pc:5000/v1',
    apiKey: '',
    model: 'qwen',
    profiles: [{ ...base, name: 'Tabby · PC', apiBase: 'http://pc:5000/v1', model: 'qwen' }],
  }));
  expect(await screen.findByText(/dla profilu „Tabby · PC”/)).toBeTruthy();
  model.form.update((f) => ({ ...f!, model: 'inny-model' }));
  expect(await screen.findByText(/ogólne, bez profilu/)).toBeTruthy();
});

describe('SettingsComponent — model check', () => {
  it('checks the model, shows each row and keeps a verdict only when accepted', async () => {
    const { tauri, model } = await renderView([], 'connection');
    const button = await screen.findByRole('button', { name: 'Sprawdź model' });
    expect((button as HTMLButtonElement).disabled).toBe(true); // no model typed yet
    model.form.update((f) => ({ ...f!, model: 'qwen3-27b' }));
    await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
    await userEvent.click(button);
    expect(tauri.probeModel).toHaveBeenCalled();
    expect(await screen.findByText('Narzędzia')).toBeTruthy();
    expect(screen.getByText('tools: lllm_test_value')).toBeTruthy();
    expect(screen.getByRole('cell', { name: 'nie działa' })).toBeTruthy();
    expect(tauri.setModelCheck).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', { name: 'Przyjmij wynik: Narzędzia' }));
    expect(tauri.setModelCheck).toHaveBeenCalledWith(expect.any(String), 'tools', false);
    expect(screen.queryByRole('button', { name: /Przyjmij wynik: Zwykła/ })).toBeNull();
  });
});

test('po zamknięciu ustawień aplikacja widzi zapisane serwery MCP (lista narzędzi rozmowy)', async () => {
  const { tauri, state } = await renderView([], 'mcp');
  const servers = [{ id: 'm1', name: 'alfa', disabled: true }];
  tauri.getSettings = vi.fn(() => Promise.resolve({ mcpServers: servers } as never));
  TestBed.resetTestingModule(); // closes the window
  await waitFor(() => expect(state.settings()?.mcpServers).toEqual(servers));
});
