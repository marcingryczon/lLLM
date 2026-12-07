import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { provideRouter, Router } from '@angular/router';
import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { App } from './app';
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
  mcpServers: [],
  maxTokens: 4096,
  contextLength: 0,
  maxAgentSteps: 8,
  autoTitle: true,
  notifications: true,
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
  updateCheck: true,
  updateUrl: '',
  memoryEnabled: true,
  autoCompact: true,
  profiles: [],
  recentModels: [],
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
    Promise.resolve({ id: 'n1', title: 'Nowa sesja', createdAt: 1, updatedAt: 1, projectDir: null });
  tauri.deleteSession = () => Promise.resolve();
  tauri.startupNotice = () => Promise.resolve(null);
  tauri.releaseNotes = () => Promise.resolve(null);
  tauri.testConnection = () =>
    Promise.resolve({ ok: true, message: 'Połączono · 1 model · 12 ms', models: ['gemma-4-12b'], status: 200, latencyMs: 12 });
  return tauri;
}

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
    expect(document.querySelector('.app-bar .model-chip')?.textContent)
      .toContain('gemma-4-12b'));
  expect(fixture.fixture.componentInstance.state.model()).toBe('gemma-4-12b');
});

test('app-bar ma linki do ustawien i sieci MCP', async () => {
  const tauri = mockShellTauri();
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  const settingsLink = await screen.findByRole('link', { name: /ustawienia/i });
  const mcpLink = await screen.findByRole('link', { name: /^mcp$/i });
  expect(settingsLink.getAttribute('href')).toContain('/settings');
  expect(mcpLink.getAttribute('href')).toContain('/mcp');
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
  const del = (await screen.findByRole('button', { name: /usuń sesję do usuniecia/i })) as HTMLButtonElement;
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

test('pasek tytułu: Czat, Pamięć, MCP, Statystyki — Ustawienia zawsze na końcu', async () => {
  await render(App, {
    providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])],
  });
  await screen.findByRole('link', { name: /czat/i });
  const tabs = Array.from(document.querySelectorAll('.nav-link')).map(a => a.textContent?.trim());
  expect(tabs).toEqual(['Czat', 'Pamięć', 'MCP', 'Statystyki', 'Ustawienia']);
});

@Component({ template: '' })
class BlankPage {}

test('aktywna zakładka jest oznaczona (aria-current)', async () => {
  await render(App, {
    providers: [
      { provide: TauriService, useValue: mockShellTauri() },
      provideRouter([
        { path: 'chat', component: BlankPage },
        { path: 'settings', component: BlankPage },
      ]),
    ],
  });
  await TestBed.inject(Router).navigateByUrl('/settings');
  const settingsLink = await screen.findByRole('link', { name: /ustawienia/i });
  await waitFor(() => expect(settingsLink.getAttribute('aria-current')).toBe('page'));
  expect(screen.getByRole('link', { name: /czat/i }).getAttribute('aria-current')).toBeNull();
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

test('skróty: Ctrl+, otwiera ustawienia, Ctrl+N zaczyna nowy czat, Ctrl+K szuka sesji', async () => {
  const tauri = mockShellTauri();
  @Component({ template: '' })
  class Blank {}
  const fixture = await render(App, {
    providers: [
      { provide: TauriService, useValue: tauri },
      provideRouter([
        { path: 'chat', component: Blank },
        { path: 'settings', component: Blank },
      ]),
    ],
  });
  const router = TestBed.inject(Router);
  const state = fixture.fixture.componentInstance.state;
  await screen.findByText('lLLM');

  document.dispatchEvent(new KeyboardEvent('keydown', { key: ',', ctrlKey: true }));
  await waitFor(() => expect(router.url).toBe('/settings'));

  state.setSessionId('s1');
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'n', ctrlKey: true }));
  await waitFor(() => expect(router.url).toBe('/chat'));
  expect(state.sessionId()).toBeNull();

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
  document.dispatchEvent(new KeyboardEvent('keydown', { key: ',', ctrlKey: true }));
  await waitFor(() => expect(router.url).toBe('/settings'));
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', ctrlKey: true }));
  expect(state.findRequest(), 'not in Ustawienia').toBe(1);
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
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Model na serwerze' })).toBeNull());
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
    Promise.resolve({ ok: true, message: 'Połączono · 1 model · 317 ms', models: [real], status: 200, latencyMs: 317 });
  tauri.serverModels = () => Promise.resolve({ loaded: real, available: [real] });
  const saved: unknown[] = [];
  tauri.saveSettings = patch => {
    saved.push(patch);
    return Promise.resolve({ ...settings, model: real });
  };
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])],
  });
  expect(await screen.findByRole('button', { name: `Model: ${real} — zarządzaj modelem na serwerze` })).toBeTruthy();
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
  tauri.saveSettings = patch => {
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
    Promise.resolve({ currentVersion: '0.1.0', available: { version: '0.2.0', notes: '', date: null } }),
  );
  @Component({ template: '' })
  class Blank {}
  await render(App, {
    providers: [{ provide: TauriService, useValue: tauri }, provideRouter([{ path: 'settings', component: Blank }])],
  });
  const chip = await screen.findByRole('button', { name: /aktualizacja 0\.2\.0/i });
  expect(tauri.checkUpdate).toHaveBeenCalledTimes(1);
  chip.click();
  const router = TestBed.inject(Router);
  await waitFor(() => expect(router.url).toBe('/settings?tab=updates'));
});

for (const [name, s] of [
  ['bez adresu serwera', settings],
  ['z wyłączonym sprawdzaniem', { ...settings, updateUrl: 'https://nas/', updateCheck: false }],
] as const) {
  test(`${name} aplikacja nie pyta o aktualizacje przy starcie`, async () => {
    const tauri = mockShellTauri();
    tauri.getSettings = () => Promise.resolve(s);
    tauri.checkUpdate = vi.fn();
    await render(App, { providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])] });
    await screen.findByText('lLLM');
    await new Promise(res => setTimeout(res, 20));
    expect(tauri.checkUpdate).not.toHaveBeenCalled();
  });
}

test('po aktualizacji aplikacja raz pokazuje „Co nowego” z opisem wersji', async () => {
  const tauri = mockShellTauri();
  tauri.releaseNotes = vi.fn(() => Promise.resolve({ version: '0.2.0', notes: '- Pamięć między rozmowami\n- Co nowego' }));
  await render(App, { providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])] });
  const dialog = await screen.findByRole('dialog', { name: /zaktualizowano do wersji 0\.2\.0/i });
  expect(dialog.querySelectorAll('li').length).toBe(2);
  expect(dialog.textContent).toContain('Pamięć między rozmowami');
  screen.getByRole('button', { name: 'OK' }).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(tauri.releaseNotes).toHaveBeenCalledTimes(1);
});

for (const width of [1000, 760]) {
  test(`pasek przy ${width} px: zakładki przy logo, chip aktualizacji i model po prawej, nic nie nachodzi`, async () => {
    const tauri = mockShellTauri();
    tauri.getSettings = () =>
      Promise.resolve({ ...settings, model: 'Qwen4-35B-A3B-exl3-4.17bpw', updateUrl: 'https://nas.local/lllm/' });
    tauri.testConnection = () => Promise.resolve({ ok: false, message: 'Nie można połączyć', models: [], status: null, latencyMs: null });
    tauri.checkUpdate = vi.fn(() =>
      Promise.resolve({ currentVersion: '0.3.0', available: { version: '0.3.1', notes: '', date: null } }),
    );
    const { fixture } = await render(App, { providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])] });
    (fixture.nativeElement as HTMLElement).style.cssText = `display:block;width:${width}px`;
    const chip = await screen.findByRole('button', { name: /aktualizacja 0\.3\.1/i });
    const model = await screen.findByRole('button', { name: /model: qwen4/i });
    await screen.findByText(/brak połączenia/i);
    const bar = document.querySelector('.app-bar')!.getBoundingClientRect();
    const nav = screen.getByRole('navigation', { name: 'Nawigacja' }).getBoundingClientRect();
    const logo = screen.getByText('lLLM').getBoundingClientRect();
    const c = chip.getBoundingClientRect();
    const m = model.getBoundingClientRect();
    expect(nav.left).toBeGreaterThan(logo.right);
    expect(nav.left - logo.right).toBeLessThan(40);
    expect(c.left).toBeGreaterThanOrEqual(nav.right);
    expect(m.left).toBeGreaterThanOrEqual(c.right);
    expect(m.right).toBeLessThanOrEqual(bar.right);
  });
}

test('przy działającym połączeniu przycisk modelu ma zieloną kropkę, a „połączono” tylko dla czytnika ekranu', async () => {
  await render(App, { providers: [{ provide: TauriService, useValue: mockShellTauri() }, provideRouter([])] });
  const label = await screen.findByText(/^\s*połączono\s*$/i);
  expect(label.closest('button')?.getAttribute('aria-label')).toContain('gemma-4-12b');
  expect(label.classList).toContain('sr-only');
});

test('ponawianie połączenia: czas z ustawień trafia do ConnectionModel, dymek przy modelu mówi, że trwa', async () => {
  const tauri = mockShellTauri();
  tauri.getSettings = () => Promise.resolve({ ...settings, reconnectIntervalMs: 2000, reconnectMaxS: 60 });
  tauri.testConnection = () =>
    Promise.resolve({ ok: false, message: 'Nie można połączyć się z serwerem', models: [], status: null, latencyMs: null });
  const { fixture } = await render(App, { providers: [{ provide: TauriService, useValue: tauri }, provideRouter([])] });
  const app = fixture.componentInstance;
  await waitFor(() => expect(app.connection.retrying()).toBe(true));
  const chip = document.querySelector('.app-bar .model-chip') as HTMLElement;
  await waitFor(() => expect(chip.title).toMatch(/ponawiam co 2 s/i));
  app.connection.gaveUp.set(true);
  app.connection.retrying.set(false);
  await waitFor(() => expect(chip.title).toMatch(/przestałem ponawiać/i));
});
