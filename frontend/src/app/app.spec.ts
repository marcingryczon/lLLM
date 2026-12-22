import type { SubtaskPayload } from './core/types';
import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { provideRouter, Router } from '@angular/router';
import { Component } from '@angular/core';
import { DeferBlockBehavior, TestBed } from '@angular/core/testing';
import { App } from './app';
import { I18nService } from './core/i18n/i18n';
import { TauriService } from './core/tauri.service';
import { AppSettings, Session } from './core/types';

const settings: AppSettings = {
  apiBase: 'http://localhost:5000/v1',
  apiKey: '',
  models: ['gemma-4-12b'],
  model: 'gemma-4-12b',
  temperature: 0.7,
  topP: 0.95,
  stream: true,
  agentEnabled: false,
  theme: 'dark',
  language: 'system',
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

function mockShellTauri(list: Session[] = []) {
  const tauri = new TauriService();
  tauri.getSettings = () => Promise.resolve(settings);
  tauri.listSessions = () => Promise.resolve(list);
  tauri.createSession = () =>
    Promise.resolve({
      id: 'n1',
      title: 'Nowa sesja',
      createdAt: 1,
      updatedAt: 1,
      projectDir: null,
    });
  tauri.deleteSession = (id: string) => Promise.resolve([id]);
  tauri.startupNotice = () => Promise.resolve(null);
  tauri.releaseNotes = () => Promise.resolve(null);
  tauri.testConnection = () =>
    Promise.resolve({
      ok: true,
      message: 'Połączono · 1 model · 12 ms',
      models: ['gemma-4-12b'],
      status: 200,
      latencyMs: 12,
    });
  return tauri;
}

test('okno pokazuje się dopiero po pierwszym narysowaniu aplikacji, raz', async () => {
  const tauri = mockShellTauri();
  const shown: boolean[] = [];
  tauri.windowReady = () => {
    shown.push(document.querySelector('.app-bar') !== null);
    return Promise.resolve();
  };
  const { fixture } = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await waitFor(() => expect(shown).toEqual([true]));
  fixture.detectChanges();
  await fixture.whenStable();
  expect(shown).toEqual([true]);
});

test('topbar pokazuje logo lLLM oraz badge aktywnego modelu', async () => {
  const tauri = mockShellTauri();
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await screen.findByText('lLLM');
  const mark = document.querySelector('.app-bar img.app-mark') as HTMLImageElement;
  expect(mark.getAttribute('src')).toBe('logo.svg');
  expect(mark.alt).toBe('');
  // badge odzwierciedla model przywrócony z zaktualizowanych ustawień
  await waitFor(() =>
    expect(document.querySelector('.app-bar .model-chip')?.textContent).toContain('gemma-4-12b'),
  );
  expect(fixture.fixture.componentInstance.state.model()).toBe('gemma-4-12b');
});

test('pasek tytułu: bez zakładek — koło zębate otwiera okno Ustawień', async () => {
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])],
  });
  const gear = await screen.findByRole('button', { name: 'Ustawienia (Ctrl+,)' });
  expect(document.querySelectorAll('.app-bar a, .nav-link').length).toBe(0);
  expect(gear.getAttribute('aria-haspopup')).toBe('dialog');
  gear.click();
  const state = fixture.fixture.componentInstance.state;
  expect(state.settingsSection()).toBe('connection');
  await waitFor(() => expect(gear.getAttribute('aria-expanded')).toBe('true'));
});

test('okno Ustawień otwiera się nad czatem; Esc je zamyka i oddaje fokus kołu zębatemu', async () => {
  const tauri = mockShellTauri();
  tauri.appVersion = () => Promise.resolve('1.0.0');
  tauri.refreshModels = () => Promise.resolve(['gemma-4-12b']);
  await render(App, {
    deferBlockBehavior: DeferBlockBehavior.Playthrough,
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const gear = await screen.findByRole('button', { name: 'Ustawienia (Ctrl+,)' });
  gear.focus();
  gear.click();
  const dialog = await screen.findByRole('dialog', { name: 'Ustawienia' });
  await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
  (document.activeElement as HTMLElement).dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
  );
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Ustawienia' })).toBeNull());
  expect(document.activeElement).toBe(gear);
});

test('renderuje scialke z lista sesji', async () => {
  const tauri = mockShellTauri();
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  expect(await screen.findByText(/Nowa sesja/i)).toBeTruthy();
});

test('utworzenie nowej sesji w boku ustawia aktualna sesje', async () => {
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])],
  });
  const button = (await screen.findByRole('button', { name: /nowa sesja/i })) as HTMLButtonElement;
  button.click();
  await waitFor(() => expect(fixture.fixture.componentInstance.state.sessionId()).toBe('n1'));
});

test('usunięcie aktualnej sesji czyści wybór', async () => {
  const tauri = mockShellTauri([
    { id: 's1', title: 'Do usuniecia', createdAt: 1, updatedAt: 1, projectDir: null },
  ]);
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const pick = (await screen.findByText('Do usuniecia')) as HTMLElement;
  pick.click();
  await waitFor(() => expect(fixture.fixture.componentInstance.state.sessionId()).toBe('s1'));
  const del = (await screen.findByRole('button', {
    name: /usuń sesję do usuniecia/i,
  })) as HTMLButtonElement;
  del.click();
  // deletion now waits for the confirmation dialog
  expect(fixture.fixture.componentInstance.state.sessionId()).toBe('s1');
  (await screen.findByRole('button', { name: /^usuń sesję$/i })).click();
  await waitFor(() => expect(fixture.fixture.componentInstance.state.sessionId()).toBeNull());
});

test('pasek tytułu pokazuje status połączenia sprawdzony przy starcie', async () => {
  const tauri = mockShellTauri();
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const status = await screen.findByText(/połączono/i);
  expect(status.closest('.conn-status')?.getAttribute('title')).toContain('1 model');
});

test('listę sesji można zwinąć i rozwinąć przyciskiem w pasku', async () => {
  await render(App, {
    providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])],
  });
  const hide = await screen.findByRole('button', { name: /ukryj listę sesji/i });
  expect(document.querySelector('app-sessions')).not.toBeNull();
  hide.click();
  await waitFor(() => expect(document.querySelector('app-sessions')).toBeNull());
  (await screen.findByRole('button', { name: /pokaż listę sesji/i })).click();
  await waitFor(() => expect(document.querySelector('app-sessions')).not.toBeNull());
});

test('problem ze startu backendu pokazuje się jako baner, który można zamknąć', async () => {
  const tauri = mockShellTauri();
  tauri.startupNotice = () => Promise.resolve('Baza historii była uszkodzona.');
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toContain('Baza historii była uszkodzona.');
  (await screen.findByRole('button', { name: 'Zamknij' })).click();
  await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
});

test('dane starszej kompilacji z folderu target: pyta o import, „Importuj” go zleca', async () => {
  const tauri = mockShellTauri();
  const legacy = {
    path: 'D:\\lLLM\\src-tauri\\target\\release',
    sessions: 12,
    messages: 340,
    attachments: 5,
    memories: 3,
  };
  tauri.legacyData = () => Promise.resolve(legacy);
  const asked: string[] = [];
  tauri.importLegacyData = (path: string) => (asked.push(path), Promise.resolve(false));
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const dialog = await screen.findByRole('dialog');
  expect(dialog.textContent).toContain(legacy.path);
  expect(dialog.textContent).toContain('12 rozmów');
  (await screen.findByRole('button', { name: 'Importuj' })).click();
  await waitFor(() => expect(asked).toEqual([legacy.path]));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  // A development build restarts by hand: the app says so.
  expect((await screen.findByRole('alert')).textContent).toContain('Uruchom lLLM ponownie');
});

test('„Nie teraz” zamyka pytanie o import i niczego nie zleca', async () => {
  const later = mockShellTauri();
  later.legacyData = () =>
    Promise.resolve({ path: 'D:\\x', sessions: 1, messages: 2, attachments: 0, memories: 0 });
  later.importLegacyData = () => Promise.reject(new Error('nie powinno'));
  await render(App, {
    providers: [{ provide: TauriService, useValue: later }, provideRouter([])],
  });
  (await screen.findByRole('button', { name: 'Nie teraz' })).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
});

test('bez starszych danych okno importu się nie pojawia', async () => {
  const tauri = mockShellTauri();
  tauri.legacyData = () => Promise.resolve(null);
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await screen.findByText('lLLM');
  await new Promise((r) => setTimeout(r, 50));
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('skróty: Ctrl+, otwiera ustawienia, Ctrl+N zaczyna nowy czat, Ctrl+K szuka sesji', async () => {
  const tauri = mockShellTauri();
  @Component({ template: '' })
  class Blank {}
  const fixture = await render(App, {
    providers: [
      { provide: TauriService, useValue: tauri },
      provideRouter([{ path: 'chat', component: Blank }]),
    ],
  });
  const router = TestBed.inject(Router);
  const state = fixture.fixture.componentInstance.state;
  await screen.findByText('lLLM');

  document.dispatchEvent(new KeyboardEvent('keydown', { key: ',', ctrlKey: true }));
  expect(state.settingsSection()).toBe('connection');

  state.setSessionId('s1');
  state.sessionAutonomous.set(true);
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'n', ctrlKey: true }));
  await waitFor(() => expect(router.url).toBe('/chat'));
  expect(state.sessionId()).toBeNull();
  expect(state.sessionAutonomous(), 'a new chat asks before every action again').toBe(false);
  expect(state.settingsSection(), 'a new chat closes the settings').toBeNull();

  // Ctrl+K: the search window over the whole app (the sidebar may stay hidden)
  if (state.sidebarOpen()) state.toggleSidebar();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true }));
  expect(state.searchOpen()).toBe(true);
  expect(await screen.findByRole('dialog', { name: 'Szukaj w rozmowach' })).toBeTruthy();
  expect(state.sidebarOpen()).toBe(false);
  state.closeSearch();

  // Ctrl+F: search in the open conversation — only in the chat view (the browser's own find is blocked).
  const find = new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, cancelable: true });
  document.dispatchEvent(find);
  expect(state.findRequest()).toBe(1);
  expect(find.defaultPrevented).toBe(true);
  state.openSettings();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', ctrlKey: true }));
  expect(state.findRequest(), 'not while Ustawienia are open').toBe(1);
  state.closeSettings();

  // macOS: Cmd does what Ctrl does
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', metaKey: true }));
  expect(state.searchOpen()).toBe(true);
});

test('chip modelu otwiera panel „Model na serwerze”, Esc go zamyka', async () => {
  const tauri = mockShellTauri();
  tauri.serverModels = () => Promise.resolve({ loaded: 'gemma-4-12b', available: ['gemma-4-12b'] });
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  (await screen.findByRole('button', { name: /model: gemma-4-12b/i })).click();
  expect(await screen.findByRole('dialog', { name: 'Model na serwerze' })).toBeTruthy();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  await waitFor(() =>
    expect(screen.queryByRole('dialog', { name: 'Model na serwerze' })).toBeNull(),
  );
});

test('przy starcie aplikacja sprawdza ostatnio wybrany model; zmiana modelu sprawdza go ponownie', async () => {
  const tauri = mockShellTauri();
  let loaded = 'qwen3-8b';
  tauri.serverModels = () => Promise.resolve({ loaded, available: ['gemma-4-12b', 'qwen3-8b'] });
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const status = await screen.findByText(/model nie jest załadowany/i);
  const box = status.closest('.conn-status')!;
  expect(box.classList).toContain('warn');
  expect(box.getAttribute('title')).toContain('qwen3-8b');

  loaded = 'gemma-4-12b';
  fixture.fixture.componentInstance.state.setModel('qwen3-8b');
  fixture.fixture.componentInstance.state.setModel('gemma-4-12b');
  await screen.findByText(/^\s*połączono\s*$/i);
});

test('załadowanie tego samego modelu z panelu zdejmuje ostrzeżenie „model nie jest załadowany”', async () => {
  const tauri = mockShellTauri();
  let loaded: string | null = null;
  tauri.serverModels = () => Promise.resolve({ loaded, available: ['gemma-4-12b'] });
  tauri.loadModel = () => {
    loaded = 'gemma-4-12b';
    return Promise.resolve();
  };
  tauri.saveSettings = () => Promise.resolve(settings);
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await screen.findByText(/model nie jest załadowany/i);
  (await screen.findByRole('button', { name: /model: gemma-4-12b/i })).click();
  (await screen.findByRole('button', { name: 'Załaduj gemma-4-12b' })).click();
  await screen.findByText(/^\s*połączono\s*$/i);
});

test('wpisana nazwa modelu nieznana serwerowi — aplikacja przejmuje nazwę załadowanego modelu i zapisuje ją', async () => {
  const tauri = mockShellTauri();
  const real = 'Qwen4-35B-A3B-exl3-4.17bpw';
  tauri.getSettings = () => Promise.resolve({ ...settings, model: 'qwen4-35b-a3b' });
  tauri.testConnection = () =>
    Promise.resolve({
      ok: true,
      message: 'Połączono · 1 model · 317 ms',
      models: [real],
      status: 200,
      latencyMs: 317,
    });
  tauri.serverModels = () => Promise.resolve({ loaded: real, available: [real] });
  const saved: unknown[] = [];
  tauri.saveSettings = (patch) => {
    saved.push(patch);
    return Promise.resolve({ ...settings, model: real });
  };
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  expect(
    await screen.findByRole('button', { name: `Model: ${real} — zarządzaj modelem na serwerze` }),
  ).toBeTruthy();
  await screen.findByText(/^\s*połączono\s*$/i);
  expect(saved).toEqual([{ model: real }]);
});

test('zmiana serwera (profil): połączenie sprawdzane od nowa, model profilu nie jest podmieniany na model starego serwera', async () => {
  const tauri = mockShellTauri();
  let server = 'A';
  const probes: string[] = [];
  tauri.testConnection = () => {
    probes.push(server);
    const models = server === 'A' ? ['gemma-4-12b'] : ['Qwen4-35B'];
    return Promise.resolve({ ok: true, message: 'Połączono', models, status: 200, latencyMs: 5 });
  };
  tauri.serverModels = () => Promise.reject(new Error('nie TabbyAPI'));
  const saved: unknown[] = [];
  tauri.saveSettings = (patch) => {
    saved.push(patch);
    return Promise.resolve(settings);
  };
  const { fixture } = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await waitFor(() => expect(probes).toEqual(['A']));
  await screen.findByText(/^\s*połączono\s*$/i);

  // the profile switch saved another server and its model
  server = 'B';
  const state = fixture.componentInstance.state;
  state.setSettings({ ...settings, apiBase: 'http://pc-b:5000/v1', model: 'Qwen4-35B' });
  state.setModel('Qwen4-35B');
  await waitFor(() => expect(probes).toEqual(['A', 'B']));
  await screen.findByRole('button', { name: /model: Qwen4-35B/i });
  await screen.findByText(/^\s*połączono\s*$/i);
  expect(state.model()).toBe('Qwen4-35B');
  expect(saved, 'the model is not "fixed" to the old server model').toEqual([]);
});

test('przy starcie aplikacja sprawdza aktualizacje; nowa wersja = chip w pasku, który otwiera ustawienia', async () => {
  const tauri = mockShellTauri();
  tauri.getSettings = () => Promise.resolve({ ...settings, updateUrl: 'https://nas.local/lllm/' });
  tauri.checkUpdate = vi.fn(() =>
    Promise.resolve({
      currentVersion: '0.1.0',
      available: { version: '0.2.0', notes: '', date: null },
    }),
  );
  @Component({ template: '' })
  class Blank {}
  const fixture = await render(App, {
    providers: [
      { provide: TauriService, useValue: tauri },
      provideRouter([{ path: 'chat', component: Blank }]),
    ],
  });
  const chip = await screen.findByRole('button', { name: /aktualizacja 0\.2\.0/i });
  expect(tauri.checkUpdate).toHaveBeenCalledTimes(1);
  chip.click();
  expect(fixture.fixture.componentInstance.state.settingsSection()).toBe('updates');
});

for (const [name, s] of [
  ['bez adresu serwera', settings],
  ['z wyłączonym sprawdzaniem', { ...settings, updateUrl: 'https://nas/', updateCheck: false }],
] as const) {
  test(`${name} aplikacja nie pyta o aktualizacje przy starcie`, async () => {
    const tauri = mockShellTauri();
    tauri.getSettings = () => Promise.resolve(s);
    tauri.checkUpdate = vi.fn();
    await render(App, {
      providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
    });
    await screen.findByText('lLLM');
    await new Promise((res) => setTimeout(res, 20));
    expect(tauri.checkUpdate).not.toHaveBeenCalled();
  });
}

test('po aktualizacji aplikacja raz pokazuje „Co nowego” z opisem wersji', async () => {
  const tauri = mockShellTauri();
  tauri.releaseNotes = vi.fn(() =>
    Promise.resolve({ version: '0.2.0', notes: '- Pamięć między rozmowami\n- Co nowego' }),
  );
  await render(App, { providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])] });
  const dialog = await screen.findByRole('dialog', { name: /zaktualizowano do wersji 0\.2\.0/i });
  expect(dialog.querySelectorAll('li').length).toBe(2);
  expect(dialog.textContent).toContain('Pamięć między rozmowami');
  // Long notes read badly in a narrow column: the same wide layout as the version history.
  expect(dialog.classList).toContain('wide');
  screen.getByRole('button', { name: 'OK' }).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(tauri.releaseNotes).toHaveBeenCalledTimes(1);
});

for (const width of [1000, 760]) {
  test(`pasek przy ${width} px: logo, po prawej chip aktualizacji, model i koło zębate — nic nie nachodzi`, async () => {
    const tauri = mockShellTauri();
    tauri.getSettings = () =>
      Promise.resolve({
        ...settings,
        model: 'Qwen4-35B-A3B-exl3-4.17bpw',
        updateUrl: 'https://nas.local/lllm/',
      });
    tauri.testConnection = () =>
      Promise.resolve({
        ok: false,
        message: 'Nie można połączyć',
        models: [],
        status: null,
        latencyMs: null,
      });
    tauri.checkUpdate = vi.fn(() =>
      Promise.resolve({
        currentVersion: '0.3.0',
        available: { version: '0.3.1', notes: '', date: null },
      }),
    );
    const { fixture } = await render(App, {
      providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
    });
    (fixture.nativeElement as HTMLElement).style.cssText = `display:block;width:${width}px`;
    const chip = await screen.findByRole('button', { name: /aktualizacja 0\.3\.1/i });
    const model = await screen.findByRole('button', { name: /model: qwen4/i });
    await screen.findByText(/brak połączenia/i);
    const bar = document.querySelector('.app-bar')!.getBoundingClientRect();
    const logo = screen.getByText('lLLM').getBoundingClientRect();
    const c = chip.getBoundingClientRect();
    const m = model.getBoundingClientRect();
    const gear = screen
      .getByRole('button', { name: 'Ustawienia (Ctrl+,)' })
      .getBoundingClientRect();
    expect(c.left).toBeGreaterThan(logo.right);
    expect(m.left).toBeGreaterThanOrEqual(c.right);
    expect(gear.left).toBeGreaterThanOrEqual(m.right);
    expect(gear.right).toBeLessThanOrEqual(bar.right);
  });
}

test('przy działającym połączeniu przycisk modelu ma zieloną kropkę, a „połączono” tylko dla czytnika ekranu', async () => {
  await render(App, {
    providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])],
  });
  const label = await screen.findByText(/^\s*połączono\s*$/i);
  expect(label.closest('button')?.getAttribute('aria-label')).toContain('gemma-4-12b');
  expect(label.classList).toContain('sr-only');
});

test('ponawianie połączenia: czas z ustawień trafia do ConnectionModel, dymek przy modelu mówi, że trwa', async () => {
  const tauri = mockShellTauri();
  tauri.getSettings = () =>
    Promise.resolve({ ...settings, reconnectIntervalMs: 2000, reconnectMaxS: 60 });
  tauri.testConnection = () =>
    Promise.resolve({
      ok: false,
      message: 'Nie można połączyć się z serwerem',
      models: [],
      status: null,
      latencyMs: null,
    });
  const { fixture } = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const app = fixture.componentInstance;
  await waitFor(() => expect(app.connection.retrying()).toBe(true));
  const chip = document.querySelector('.app-bar .model-chip') as HTMLElement;
  await waitFor(() => expect(chip.title).toMatch(/ponawiam co 2 s/i));
  app.connection.gaveUp.set(true);
  app.connection.retrying.set(false);
  await waitFor(() => expect(chip.title).toMatch(/przestałem ponawiać/i));
});

test('zdarzenie quick/ask z okna szybkiego pytania: nowa rozmowa z tym pytaniem w głównym oknie', async () => {
  const tauri = mockShellTauri();
  let ask: ((text: string) => void) | null = null;
  tauri.onQuickAsk = (cb) => {
    ask = cb;
    return Promise.resolve(() => {});
  };
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await waitFor(() => expect(ask).not.toBeNull());
  const state = fixture.fixture.componentInstance.state;
  state.setSessionId('s1');
  state.openSettings();
  ask!('Ile to 2+2?');
  expect(state.settingsSection()).toBeNull();
  expect(state.sessionId()).toBeNull();
  expect(state.quickAsk()?.text).toBe('Ile to 2+2?');
});

test('„Nowa rozmowa” z menu ikony w zasobniku działa jak Ctrl+N', async () => {
  const tauri = mockShellTauri();
  let newChat: (() => void) | null = null;
  tauri.onNewChat = (cb) => {
    newChat = cb;
    return Promise.resolve(() => {});
  };
  const fixture = await render(App, {
    providers: [
      { provide: TauriService, useValue: tauri },
      provideRouter([{ path: '**', children: [] }]),
    ],
  });
  await waitFor(() => expect(newChat).not.toBeNull());
  const state = fixture.fixture.componentInstance.state;
  state.setSessionId('s1');
  state.openSettings();
  newChat!();
  expect(state.settingsSection()).toBeNull();
  expect(state.sessionId()).toBeNull();
});

test('postęp podzadania trafia do stanu; nowa rozmowa podzadania odświeża listę sesji', async () => {
  const tauri = mockShellTauri();
  let subtask: ((p: SubtaskPayload) => void) | null = null;
  tauri.onSubtask = (cb) => {
    subtask = cb;
    return Promise.resolve(() => {});
  };
  const fixture = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  await waitFor(() => expect(subtask).not.toBeNull());
  const state = fixture.fixture.componentInstance.state;
  const reload = state.sessionsReload();
  const p: SubtaskPayload = {
    sessionId: 'a',
    callId: 'c1',
    childId: 'b',
    title: 'Podzadanie: testy',
    status: 'running',
    step: 0,
    tool: null,
  };
  subtask!(p);
  expect(state.subtasks()['b']).toEqual(p);
  expect(state.sessionsReload(), 'a new subtask session joins the list').toBe(reload + 1);
  subtask!({ ...p, step: 2, tool: 'read_file' });
  expect(state.subtasks()['b'].step).toBe(2);
  expect(state.sessionsReload(), 'progress of a known one does not reload').toBe(reload + 1);
  subtask!({ ...p, status: 'done' });
  expect(state.sessionsReload(), 'the end reloads (title, time)').toBe(reload + 2);
});

test('„Otwórz obok” w liście sesji otwiera drugi panel czatu (prawdziwe trasy i stan)', async () => {
  const tauri = mockShellTauri([
    { id: 's1', title: 'Pierwsza', createdAt: 1, updatedAt: 2, projectDir: null },
    { id: 's2', title: 'Druga', createdAt: 1, updatedAt: 1, projectDir: null },
  ]);
  const off = () => Promise.resolve(() => {});
  tauri.getMessages = () => Promise.resolve([]);
  tauri.sessionSummary = () => Promise.resolve(null);
  tauri.sessionProcesses = () => Promise.resolve([]);
  tauri.onChunk = off;
  tauri.onDone = off;
  tauri.onReasoning = off;
  tauri.onUsage = off;
  tauri.onAgentTool = off;
  tauri.onAgentNotice = off;
  tauri.onError = off;
  tauri.onAgentSteered = off;
  const { routes } = await import('./app.routes');
  const r = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter(routes)],
  });
  await r.fixture.componentInstance['router'].navigateByUrl('/chat');
  if (!r.fixture.componentInstance.state.sidebarOpen())
    r.fixture.componentInstance.state.toggleSidebar();
  (await screen.findByRole('button', { name: /^Pierwsza/ })).click();
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(1));
  screen.getByRole('button', { name: 'Otwórz obok sesję Druga' }).click();
  await waitFor(() => expect(document.querySelectorAll('app-chat').length).toBe(2));
  expect(screen.getByRole('region', { name: 'Panel 2: Druga' })).toBeTruthy();
});

test('szerokość listy sesji zmienia się uchwytem na krawędzi: mysz, klawiatura, podwójny klik (makieta v20)', async () => {
  localStorage.removeItem('lllm.sidebarWidth');
  const tauri = mockShellTauri();
  const r = await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const state = r.fixture.componentInstance.state;
  if (!state.sidebarOpen()) state.toggleSidebar();
  const handle = await screen.findByRole('separator', { name: 'Szerokość listy sesji' });
  const sidebar = document.querySelector('app-sessions') as HTMLElement;
  await waitFor(() => expect(sidebar.getBoundingClientRect().width).toBe(300));
  expect(handle.getAttribute('aria-valuenow')).toBe('300');
  expect(handle.getAttribute('aria-orientation')).toBe('vertical');

  handle.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
  await waitFor(() => expect(handle.getAttribute('aria-valuenow')).toBe('316'));
  handle.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
  await waitFor(() => expect(sidebar.getBoundingClientRect().width).toBe(520));
  handle.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
  await waitFor(() => expect(state.sidebarWidth()).toBe(300));

  const opts = { bubbles: true, pointerId: 1, button: 0 };
  handle.dispatchEvent(new PointerEvent('pointerdown', { ...opts, clientX: 300 }));
  handle.dispatchEvent(new PointerEvent('pointermove', { ...opts, clientX: 360 }));
  handle.dispatchEvent(new PointerEvent('pointerup', { ...opts, clientX: 360 }));
  await waitFor(() => expect(sidebar.getBoundingClientRect().width).toBe(360));
  handle.dispatchEvent(new PointerEvent('pointermove', { ...opts, clientX: 420 }));
  expect(state.sidebarWidth(), 'no drag after the button is released').toBe(360);
  localStorage.removeItem('lllm.sidebarWidth');
});

test('język z ustawień włącza się przy starcie (Ustawienia → Interfejs → Język)', async () => {
  const tauri = mockShellTauri();
  tauri.getSettings = () => Promise.resolve({ ...settings, language: 'en' });
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const i18n = TestBed.inject(I18nService);
  await waitFor(() => expect(i18n.lang()).toBe('en'));
});

test('prawy klik: menu na modelu, a w pustym miejscu żadnego (także przeglądarki)', async () => {
  const { fixture } = await render(App, {
    providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])],
  });
  const click = (el: Element) => {
    const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
    el.dispatchEvent(event);
    return event;
  };
  expect(click(await screen.findByText('lLLM')).defaultPrevented).toBe(true);
  expect(screen.queryByRole('menu')).toBeNull();
  click(await screen.findByRole('button', { name: /gemma-4-12b/ }));
  const menu = await screen.findByRole('menu', { name: 'Menu podręczne' });
  expect(menu.textContent).toContain('Kopiuj nazwę modelu');
  (await screen.findByRole('menuitem', { name: 'Ustawienia połączenia' })).click();
  await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
  expect(fixture.componentInstance.state.settingsSection()).toBe('connection');
});
