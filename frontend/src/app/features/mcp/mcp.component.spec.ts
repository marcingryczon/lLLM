import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { McpComponent } from './mcp.component';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { AppSettings, McpServer, McpServerInput } from '../../core/types';

const filesystem: McpServer = {
  id: 's1',
  name: 'filesystem',
  transport: 'stdio',
  command: 'npx',
  args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
  url: '',
  env: {},
  cwd: '',
  trusted: false,
  disabled: false,
};
const github: McpServer = {
  id: 's2',
  name: 'github',
  transport: 'sse',
  command: '',
  args: [],
  url: 'http://127.0.0.1:8443/sse',
  env: {},
  cwd: '',
  trusted: false,
  disabled: false,
};

function mockTauri(initial: McpServer[] = [filesystem, github]) {
  const store = [...initial];
  const tauri = new TauriService();
  tauri.listMcpServers = () => Promise.resolve([...store]);
  tauri.addMcpServer = vi.fn((input: McpServerInput) => {
    const s = { id: `id-${store.length + 1}`, ...input };
    store.push(s);
    return Promise.resolve(s);
  });
  tauri.updateMcpServer = vi.fn((id: string, input: McpServerInput) => {
    const i = store.findIndex((s) => s.id === id);
    store[i] = { id, ...input };
    return Promise.resolve(store[i]);
  });
  tauri.deleteMcpServer = vi.fn((id: string) => {
    store.splice(
      store.findIndex((s) => s.id === id),
      1,
    );
    return Promise.resolve();
  });
  tauri.testMcpServer = vi.fn((input: McpServerInput) =>
    Promise.resolve(
      input.transport === 'stdio'
        ? { ok: true, message: 'Serwer odpowiada · 3 narzędzia' }
        : { ok: false, message: 'Nie udało się połączyć z serwerem' },
    ),
  );
  return { tauri, store };
}

const providers = (tauri: TauriService) => [
  { provide: TauriService, useValue: tauri },
  { provide: AppState, useValue: new AppState() },
];

async function renderView(servers?: McpServer[]) {
  const mock = mockTauri(servers);
  await render(McpComponent, { providers: providers(mock.tauri) });
  await screen.findByRole('tablist', { name: 'Serwery MCP' });
  return mock;
}

function type(label: RegExp, value: string): void {
  const el = screen.getByLabelText(label) as HTMLInputElement | HTMLTextAreaElement;
  el.value = value;
  el.dispatchEvent(new Event('input'));
}

const serverTab = (name: string) => screen.findByRole('tab', { name: new RegExp(name) });

test('lista serwerów po lewej ze statusem i licznikiem; pierwszy serwer otwarty po prawej', async () => {
  await renderView();
  const fs = await serverTab('filesystem');
  expect(fs.getAttribute('aria-selected')).toBe('true');
  expect((await serverTab('github')).textContent).toContain('SSE');
  await waitFor(() => expect(fs.querySelector('.dot.ok')).not.toBeNull());
  expect(screen.getByText('1 z 2 połączonych')).toBeTruthy();
  const panel = screen.getByRole('tabpanel');
  expect((within(panel).getByLabelText(/polecenie/i) as HTMLInputElement).value).toBe('npx');
  expect(await screen.findByText(/serwer odpowiada · 3 narzędzia/i)).toBeTruthy();
});

test('pusta lista: podpowiedź i od razu formularz nowego serwera', async () => {
  await renderView([]);
  expect(await screen.findByText(/nie masz jeszcze serwerów mcp/i)).toBeTruthy();
  expect(screen.getByRole('heading', { name: 'Nowy serwer' })).toBeTruthy();
  expect(screen.getByLabelText(/nazwa/i)).toBeTruthy();
});

test('dodawanie stdio: argumenty po jednym w linii, po zapisie serwer jest na liście i zaznaczony', async () => {
  const { tauri } = await renderView([]);
  type(/nazwa/i, 'fetch');
  type(/polecenie/i, 'uvx');
  type(/argumenty/i, 'mcp-server-fetch\n\n--verbose');
  screen.getByRole('button', { name: /zapisz/i }).click();
  await waitFor(() =>
    expect(tauri.addMcpServer).toHaveBeenCalledWith({
      name: 'fetch',
      transport: 'stdio',
      command: 'uvx',
      args: ['mcp-server-fetch', '--verbose'],
      url: '',
      env: {},
      cwd: '',
      trusted: false,
      disabled: false,
    }),
  );
  const fetchTab = await serverTab('fetch');
  await waitFor(() => expect(fetchTab.getAttribute('aria-selected')).toBe('true'));
  expect(screen.getByRole('heading', { name: 'fetch' })).toBeTruthy();
});

test('„Dodaj serwer” czyści formularz; SSE pokazuje tylko URL, a test nic nie zapisuje', async () => {
  const { tauri } = await renderView();
  (await screen.findByRole('button', { name: /dodaj serwer/i })).click();
  expect(await screen.findByRole('heading', { name: 'Nowy serwer' })).toBeTruthy();
  screen.getByRole('radio', { name: 'SSE (starszy)' }).click();
  await waitFor(() => expect(screen.queryByLabelText(/polecenie/i)).toBeNull());
  type(/nazwa/i, 'zdalny');
  type(/^url/i, 'http://127.0.0.1:9000/sse');
  screen.getByRole('button', { name: /testuj połączenie/i }).click();
  expect(await screen.findByText(/nie udało się połączyć/i)).toBeTruthy();
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
  expect(screen.queryByRole('button', { name: /^usuń/i })).toBeNull();
});

test('zapis bez nazwy pokazuje błąd i nic nie wysyła', async () => {
  const { tauri } = await renderView([]);
  screen.getByRole('button', { name: /zapisz/i }).click();
  expect(await screen.findByText(/nazwa serwera jest wymagana/i)).toBeTruthy();
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
});

test('wybór serwera z listy wypełnia formularz; zapis aktualizuje, „Usuń” usuwa zaznaczony', async () => {
  const { tauri } = await renderView();
  expect((screen.getByLabelText(/argumenty/i) as HTMLTextAreaElement).value).toBe(
    '-y\n@modelcontextprotocol/server-filesystem\nD:\\Dane',
  );
  type(/nazwa/i, 'pliki');
  screen.getByRole('button', { name: /zapisz/i }).click();
  await waitFor(() =>
    expect(tauri.updateMcpServer).toHaveBeenCalledWith(
      's1',
      expect.objectContaining({ name: 'pliki' }),
    ),
  );

  (await serverTab('github')).click();
  await waitFor(() =>
    expect((screen.getByLabelText(/^url/i) as HTMLInputElement).value).toBe(
      'http://127.0.0.1:8443/sse',
    ),
  );
  screen.getByRole('button', { name: 'Usuń github' }).click();
  await waitFor(() => expect(tauri.deleteMcpServer).toHaveBeenCalledWith('s2'));
  await waitFor(() => expect(screen.queryByRole('tab', { name: /github/ })).toBeNull());
});

test('JSON pokazuje konfigurację w formacie mcpServers zamiast formularza', async () => {
  await renderView();
  (await screen.findByRole('button', { name: /^json$/i })).click();
  const json = (await screen.findByLabelText(/konfiguracja serwerów mcp/i)) as HTMLTextAreaElement;
  const parsed = JSON.parse(json.value);
  expect(parsed.mcpServers.filesystem).toEqual({
    command: 'npx',
    args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
  });
  expect(parsed.mcpServers.github).toEqual({ type: 'sse', url: 'http://127.0.0.1:8443/sse' });
  (await serverTab('filesystem')).click();
  await waitFor(() => expect(screen.queryByLabelText(/konfiguracja serwerów mcp/i)).toBeNull());
});

test('widok MCP nie przewija się przy minimalnym oknie (900×560)', async () => {
  const host = document.createElement('div');
  host.style.cssText = 'width:600px;height:490px;display:flex;flex-direction:column';
  document.body.appendChild(host);
  await renderView();
  const view = document.querySelector('.mcp-card')!.parentElement as HTMLElement;
  host.appendChild(view);
  for (const open of [
    () => serverTab('filesystem'),
    () => screen.findByRole('button', { name: /dodaj serwer/i }),
  ]) {
    (await open()).click();
    await new Promise((r) => setTimeout(r, 30));
    const panel = screen.getByRole('tabpanel');
    expect(panel.scrollHeight).toBeLessThanOrEqual(panel.clientHeight + 1);
    expect(view.scrollHeight).toBeLessThanOrEqual(view.clientHeight + 1);
  }
  host.remove();
});

test('bez serwerów z podglądu JSON da się wrócić: ponowny klik „JSON” albo „Zamknij”', async () => {
  await renderView([]);
  const json = await screen.findByRole('button', { name: /^json$/i });
  json.click();
  await screen.findByLabelText(/konfiguracja serwerów mcp/i);
  expect(json.getAttribute('aria-pressed')).toBe('true');
  json.click();
  expect(await screen.findByLabelText(/^nazwa$/i)).toBeTruthy();
  expect(json.getAttribute('aria-pressed')).toBe('false');
  json.click();
  (await screen.findByRole('button', { name: /zamknij edycję json/i })).click();
  expect(await screen.findByLabelText(/^nazwa$/i)).toBeTruthy();
});

test('w JSON-ie dodaje się, zmienia i usuwa serwery — „Zapisz” zapisuje i mówi, co się stało', async () => {
  const { tauri } = await renderView();
  (await screen.findByRole('button', { name: /^json$/i })).click();
  const json = (await screen.findByLabelText(/konfiguracja serwerów mcp/i)) as HTMLTextAreaElement;
  json.value = JSON.stringify({
    mcpServers: {
      filesystem: {
        command: 'npx',
        args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
      },
      blender: { url: 'http://127.0.0.1:8888/sse' },
    },
  });
  json.dispatchEvent(new Event('input'));
  screen.getByRole('button', { name: /^zapisz$/i }).click();
  expect(await screen.findByText(/dodane: 1, zmienione: 0, usunięte: 1/i)).toBeTruthy();
  expect(tauri.addMcpServer).toHaveBeenCalledWith(
    expect.objectContaining({ name: 'blender', transport: 'sse' }),
  );
  expect(tauri.deleteMcpServer).toHaveBeenCalledWith('s2');
  expect(await serverTab('blender')).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole('tab', { name: /github/ })).toBeNull());
});

test('błędny JSON nie zapisuje niczego, pokazuje błąd, a „Przywróć” wraca do zapisanego', async () => {
  const { tauri } = await renderView();
  (await screen.findByRole('button', { name: /^json$/i })).click();
  const json = (await screen.findByLabelText(/konfiguracja serwerów mcp/i)) as HTMLTextAreaElement;
  const saved = json.value;
  json.value = '{"mcpServers": {"zly": {}}}';
  json.dispatchEvent(new Event('input'));
  screen.getByRole('button', { name: /^zapisz$/i }).click();
  expect((await screen.findByRole('alert')).textContent).toMatch(/„zly”/);
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
  screen.getByRole('button', { name: /przywróć/i }).click();
  await waitFor(() => expect(json.value).toBe(saved));
  expect(screen.queryByRole('alert')).toBeNull();
});

test('„Zaufany” przy serwerze zapisuje się razem z nim — jego narzędzia działają bez pytania', async () => {
  const { tauri } = await renderView();
  (await serverTab('github')).click();
  await screen.findByDisplayValue('http://127.0.0.1:8443/sse');
  const trust = await screen.findByRole('switch', { name: /zaufany/i });
  expect(trust.getAttribute('aria-checked')).toBe('false');
  trust.click();
  await waitFor(() => expect(trust.getAttribute('aria-checked')).toBe('true'));
  screen.getByRole('button', { name: /^zapisz$/i }).click();
  await waitFor(() =>
    expect(tauri.updateMcpServer).toHaveBeenCalledWith(
      's2',
      expect.objectContaining({ trusted: true }),
    ),
  );
});

test('„Eksportuj…” zapisuje serwery do pliku i pokazuje jego nazwę; bez serwerów go nie ma', async () => {
  const { tauri } = await renderView([{ ...filesystem, env: { TOKEN: 'sekret' } }]);
  tauri.exportMcpFile = vi.fn(async () => 'C:\\Users\\u\\mcp.json');
  (await screen.findByRole('button', { name: /^eksportuj/i })).click();
  expect(await screen.findByText(/zapisano.*mcp\.json/i)).toBeTruthy();
  const text = vi.mocked(tauri.exportMcpFile).mock.calls[0][0];
  expect(JSON.parse(text).mcpServers.filesystem.env).toEqual({ TOKEN: '' });
});

test('bez serwerów jest tylko import', async () => {
  await renderView([]);
  expect(await screen.findByRole('button', { name: /^importuj/i })).toBeTruthy();
  expect(screen.queryByRole('button', { name: /^eksportuj/i })).toBeNull();
});

test('„Importuj…” wczytuje plik do edytora JSON — zapis i połączenie dopiero po „Zapisz”', async () => {
  const { tauri } = await renderView();
  await waitFor(() => expect(tauri.testMcpServer).toHaveBeenCalledTimes(2));
  tauri.importMcpFile = vi.fn(
    async () => '{"mcpServers": {"git": {"command": "uvx", "env": {"GIT_TOKEN": ""}}}}',
  );
  (await screen.findByRole('button', { name: /^importuj/i })).click();
  const json = (await screen.findByLabelText(/konfiguracja serwerów mcp/i)) as HTMLTextAreaElement;
  expect(Object.keys(JSON.parse(json.value).mcpServers)).toEqual(['filesystem', 'github', 'git']);
  expect(await screen.findByText(/nowe: 1, zmienione: 0/i)).toBeTruthy();
  expect(screen.getByText(/GIT_TOKEN/)).toBeTruthy();
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
  expect(tauri.testMcpServer).toHaveBeenCalledTimes(2);
  screen.getByRole('button', { name: /^zapisz$/i }).click();
  expect(await serverTab('git')).toBeTruthy();
  expect(tauri.deleteMcpServer).not.toHaveBeenCalled();
  await waitFor(() => expect(screen.queryByText(/nowe: 1/i)).toBeNull());
});

test('import: anulowane okno nic nie zmienia, zły plik pokazuje błąd', async () => {
  const { tauri } = await renderView();
  tauri.importMcpFile = vi.fn(async (): Promise<string | null> => null);
  const button = await screen.findByRole('button', { name: /^importuj/i });
  button.click();
  await waitFor(() => expect(tauri.importMcpFile).toHaveBeenCalled());
  expect(screen.queryByLabelText(/konfiguracja serwerów mcp/i)).toBeNull();
  tauri.importMcpFile = vi.fn(async () => 'to nie JSON');
  button.click();
  expect((await screen.findByRole('alert')).textContent).toMatch(/JSON/);
  expect(screen.queryByLabelText(/konfiguracja serwerów mcp/i)).toBeNull();
});

test('serwer za logowaniem: „Zaloguj się” otwiera przeglądarkę, a po powrocie widać połączenie i „Wyloguj”', async () => {
  const { tauri } = mockTauri([{ ...github, transport: 'http', url: 'https://mcp.firma.pl/mcp' }]);
  let signedIn = false;
  tauri.testMcpServer = () =>
    Promise.resolve(
      signedIn
        ? { ok: true, message: 'Serwer odpowiada · 2 narzędzia', signedIn: true }
        : { ok: false, message: 'Serwer wymaga zalogowania', needsLogin: true },
    );
  let finish = (_ok: boolean) => {};
  tauri.loginMcpServer = vi.fn(
    () =>
      new Promise<void>((done, fail) => {
        finish = (ok) => (ok ? done() : fail('Logowanie przerwane.'));
      }),
  );
  tauri.cancelMcpLogin = vi.fn(async () => finish(false));
  tauri.logoutMcpServer = vi.fn(async () => {
    signedIn = false;
  });
  await render(McpComponent, { providers: providers(tauri) });
  (await screen.findByRole('button', { name: 'Zaloguj się' })).click();
  expect(tauri.loginMcpServer).toHaveBeenCalledWith('https://mcp.firma.pl/mcp');
  (await screen.findByRole('button', { name: 'Przerwij' })).click();
  expect(await screen.findByText('Logowanie przerwane.')).toBeTruthy();

  screen.getByRole('button', { name: 'Zaloguj się' }).click();
  await screen.findByText(/dokończ logowanie/i);
  signedIn = true;
  finish(true);
  (await screen.findByRole('button', { name: 'Wyloguj' })).click();
  expect(await screen.findByRole('button', { name: 'Zaloguj się' })).toBeTruthy();
  expect(tauri.logoutMcpServer).toHaveBeenCalledWith('https://mcp.firma.pl/mcp');
});

test('narzędzia na żądanie: domyślnie włączone, przełącznik zapisuje od razu', async () => {
  const { tauri } = mockTauri();
  tauri.saveSettings = vi.fn(() => Promise.resolve({ mcpOnDemand: false } as AppSettings));
  await render(McpComponent, { providers: providers(tauri) });
  const toggle = await screen.findByRole('switch', { name: 'Narzędzia na żądanie' });
  expect(toggle.getAttribute('aria-checked')).toBe('true');
  toggle.click();
  await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('false'));
  expect(tauri.saveSettings).toHaveBeenCalledWith({ mcpOnDemand: false });
});
