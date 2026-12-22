import { expect, test, vi } from 'vitest';
import { envToText, McpModel } from './mcp.model';
import { TauriService } from '../../core/tauri.service';
import { McpServer, McpServerInput } from '../../core/types';

function makeTauri(servers: McpServer[] = []) {
  const tauri = new TauriService();
  const store: McpServer[] = [...servers];
  tauri.listMcpServers = () => Promise.resolve([...store]);
  tauri.addMcpServer = vi.fn((input: McpServerInput) => {
    const s: McpServer = {
      id: `id-${store.length + 1}`,
      name: input.name,
      transport: input.transport,
      command: input.command,
      args: input.args,
      url: input.url,
      env: input.env,
      cwd: input.cwd,
      trusted: input.trusted,
      disabled: input.disabled,
    };
    store.push(s);
    return Promise.resolve(s);
  });
  tauri.updateMcpServer = (id: string, input: McpServerInput) => {
    const i = store.findIndex((s) => s.id === id);
    store[i] = { ...store[i], ...input };
    return Promise.resolve(store[i]);
  };
  tauri.deleteMcpServer = (id: string) => {
    const i = store.findIndex((s) => s.id === id);
    if (i >= 0) store.splice(i, 1);
    return Promise.resolve();
  };
  tauri.testMcpServer = () => Promise.resolve({ ok: true, message: 'Serwer odpowiada' });
  return { tauri, store };
}

const stdioServer: McpServer = {
  id: 's1',
  name: 'Pliki lokalne',
  transport: 'stdio',
  command: 'npx',
  args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
  url: '',
  env: {},
  cwd: '',
  trusted: false,
  disabled: false,
};

const sseServer: McpServer = {
  id: 's2',
  name: 'Fetch',
  transport: 'sse',
  command: '',
  args: [],
  url: 'http://localhost:8001/sse',
  env: {},
  cwd: '',
  trusted: false,
  disabled: false,
};

test('wczytuje liste serwerow MCP z backendu', async () => {
  const { tauri } = makeTauri([stdioServer, sseServer]);
  const m = new McpModel(tauri);
  await m.load();
  expect(m.servers()).toHaveLength(2);
  expect(m.servers()![0].name).toBe('Pliki lokalne');
  expect(m.ready()).toBe(true);
  // the first server is open for editing right away
  expect(m.editingId()).toBe('s1');
  expect(m.draft()?.name).toBe('Pliki lokalne');
});

test('pusta lista od razu otwiera formularz nowego serwera', async () => {
  const { tauri } = makeTauri();
  const m = new McpModel(tauri);
  await m.load();
  expect(m.editingId()).toBeNull();
  expect(m.draft()?.transport).toBe('stdio');
});

test('blad wczytywania zostaje w error, ale widok sobie radzi', async () => {
  const tauri = new TauriService();
  tauri.listMcpServers = () => Promise.reject(new Error('Brak backendu'));
  const m = new McpModel(tauri);
  await m.load();
  expect(m.servers()).toEqual([]);
  expect(m.error()).toContain('Brak');
});

test('dodanie serwera bez nazwy jest blokowane na kliencie', async () => {
  const { tauri } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setTransport('stdio');
  const ok = await m.submit();
  expect(ok).toBe(false);
  expect(m.error()).toContain('Nazwa');
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
});

test('dodanie serwera SSE zapisuje url i zostawia go zaznaczonego', async () => {
  const { tauri, store } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('Fetch');
  m.setTransport('sse');
  m.setUrl('http://localhost:8001/sse');
  const ok = await m.submit();
  expect(ok).toBe(true);
  expect(store).toHaveLength(1);
  expect(store[0].url).toBe('http://localhost:8001/sse');
  expect(m.editingId()).toBe('id-1');
  expect(m.draft()?.url).toBe('http://localhost:8001/sse');
  expect(m.servers()).toHaveLength(1);
});

test('wysylka do backendu czyści pola nieistniejące dla transportu (stdio bez url)', async () => {
  const { tauri, store } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('Pliki lokalne');
  m.setTransport('stdio');
  m.setCommand('npx');
  m.setArgs(['-y', 'server-filesystem']);
  expect(await m.submit()).toBe(true);
  expect(store[0]).toMatchObject({
    id: 'id-1',
    name: 'Pliki lokalne',
    transport: 'stdio',
    command: 'npx',
    args: ['-y', 'server-filesystem'],
    url: '',
  });
});

test('edycja + zapis podmienia serwer, nie dodaje duplikatu', async () => {
  const { tauri, store } = makeTauri([stdioServer]);
  const m = new McpModel(tauri);
  await m.load();
  m.startEdit('s1');
  m.setName('Pliki lokalne v2');
  expect(await m.submit()).toBe(true);
  expect(store).toHaveLength(1);
  expect(store[0].name).toBe('Pliki lokalne v2');
  expect(m.editingId()).toBe('s1');
});

test('anulowanie wstrzymuje wysyłkę do backendu', async () => {
  const { tauri, store } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('Test');
  m.cancel();
  expect(m.draft()).toBeNull();
  expect(store).toHaveLength(0);
});

test('usunięcie usuwa serwer i zaznacza kolejny', async () => {
  const { tauri, store } = makeTauri([stdioServer, sseServer]);
  const m = new McpModel(tauri);
  await m.load();
  m.startEdit('s1');
  await m.remove('s1');
  expect(store).toHaveLength(1);
  expect(m.editingId()).toBe('s2');
  expect(m.servers()).toHaveLength(1);
  expect(m.servers()[0].id).toBe('s2');
});

test('test serwera zapisuje wynik per-serwer (ok i błąd)', async () => {
  const { tauri } = makeTauri([stdioServer, sseServer]);
  const m = new McpModel(tauri);
  await m.load();
  await m.testServer('s1');
  expect(m.status('s1')?.ok).toBe(true);
  // błąd transportu: symulowane odrzuceniem
  tauri.testMcpServer = () => Promise.reject(new Error('Nie ma procesu'));
  await m.testServer('s2');
  expect(m.status('s2')?.ok).toBe(false);
  expect(m.status('s2')?.message).toContain('proces');
});

test('test szkicu w oknie dodawania sprawdza wpisane wartości bez zapisu', async () => {
  const { tauri, store } = makeTauri();
  const probe = vi.fn(() =>
    Promise.resolve({ ok: true, message: 'Serwer odpowiada · 4 narzędzia' }),
  );
  tauri.testMcpServer = probe;
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('Pliki');
  m.setCommand('npx');
  m.setArgsText('-y\n  @modelcontextprotocol/server-filesystem \n\nD:\Dane');
  await m.testDraft();
  expect(probe).toHaveBeenCalledWith({
    name: 'Pliki',
    transport: 'stdio',
    command: 'npx',
    args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\Dane'],
    url: '',
    env: {},
    cwd: '',
    trusted: false,
    disabled: false,
  });
  expect(m.draftStatus()?.message).toContain('4 narzędzia');
  expect(store).toHaveLength(0);
  m.cancel();
  expect(m.draftStatus()).toBeNull();
});

test('„Odśwież wszystkie” sprawdza każdy serwer i liczy połączone', async () => {
  const { tauri } = makeTauri([stdioServer, sseServer]);
  tauri.testMcpServer = (input: McpServerInput) =>
    input.transport === 'stdio'
      ? Promise.resolve({ ok: true, message: 'Serwer odpowiada' })
      : Promise.reject(new Error('Nie udało się połączyć'));
  const m = new McpModel(tauri);
  await m.load();
  expect(m.connectedCount()).toBe(0);
  await m.testAll();
  expect(m.connectedCount()).toBe(1);
  expect(m.status('s2')?.ok).toBe(false);
});

test('stdio: zmienne środowiskowe KLUCZ=wartość i katalog roboczy trafiają do backendu', async () => {
  const { tauri, store } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('GitHub');
  m.setCommand('npx');
  m.setEnvText('GITHUB_TOKEN=ghp_abc=def\n\n  DEBUG = 1 \nbez-znaku-rownosci');
  m.setCwd('  D:/Projekty ');
  expect(await m.submit()).toBe(true);
  expect(store.at(-1)).toMatchObject({
    env: { GITHUB_TOKEN: 'ghp_abc=def', DEBUG: '1' },
    cwd: 'D:/Projekty',
  });
});

test('SSE nie wysyła env ani cwd', async () => {
  const { tauri, store } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('Zdalny');
  m.setEnvText('A=1');
  m.setTransport('sse');
  m.setUrl('http://h/sse');
  expect(await m.submit()).toBe(true);
  expect(store.at(-1)).toMatchObject({ env: {}, cwd: '' });
});

test('envToText odwraca parsowanie', () => {
  expect(envToText({ A: '1', B: 'x=y' })).toBe('A=1\nB=x=y');
});

test('serwer HTTP (Streamable HTTP) wymaga URL i zapisuje tylko adres', async () => {
  const { tauri, store } = makeTauri();
  const m = new McpModel(tauri);
  m.startAdd();
  m.setName('Zdalny');
  m.setCommand('npx');
  m.setTransport('http');
  expect(await m.submit()).toBe(false);
  expect(m.error()).toContain('URL');
  m.setUrl(' https://mcp.example.com/mcp ');
  expect(await m.submit()).toBe(true);
  expect(store.at(-1)).toMatchObject({
    transport: 'http',
    url: 'https://mcp.example.com/mcp',
    command: '',
    args: [],
  });
});

test('applyJson: dodaje, zmienia i usuwa serwery wg nazw z JSON-a', async () => {
  const { tauri, store } = makeTauri([stdioServer, sseServer]);
  const m = new McpModel(tauri);
  await m.load();
  const json = JSON.stringify({
    mcpServers: {
      'Pliki lokalne': { command: 'npx', args: ['-y', 'inny-serwer'] },
      Blender: { url: 'http://127.0.0.1:8888/sse' },
    },
  });
  const result = await m.applyJson(json);
  expect(result).toEqual({ added: 1, changed: 1, removed: 1 });
  expect(store.map((s) => [s.name, s.transport])).toEqual([
    ['Pliki lokalne', 'stdio'],
    ['Blender', 'sse'],
  ]);
  expect(m.servers().map((s) => s.name)).toEqual(['Pliki lokalne', 'Blender']);
  expect(m.jsonError()).toBeNull();
});

test('applyJson: błędny JSON niczego nie zapisuje i mówi, co jest nie tak', async () => {
  const { tauri, store } = makeTauri([stdioServer]);
  const m = new McpModel(tauri);
  await m.load();
  expect(await m.applyJson('{"mcpServers": {"x": {}}}')).toBeNull();
  expect(m.jsonError()).toMatch(/„x”/);
  expect(store).toHaveLength(1);
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
});

test('wyłączenie serwera zapisuje się od razu, zostawia ustawienia i nie liczy się do połączonych', async () => {
  const { tauri, store } = makeTauri([stdioServer, sseServer]);
  const m = new McpModel(tauri);
  await m.load();
  await m.testAll();
  expect(m.connectedCount()).toBe(2);
  m.setName('Pliki lokalne 2'); // an edit in the form that is not saved
  await m.setEnabled('s1', false);
  expect(store[0].disabled).toBe(true);
  expect(store[0].name, 'only the switch is saved, not the other edits').toBe('Pliki lokalne');
  expect(m.draft()?.name).toBe('Pliki lokalne 2');
  expect(m.draft()?.disabled).toBe(true);
  expect([m.enabledCount(), m.disabledCount(), m.connectedCount()]).toEqual([1, 1, 1]);
  await m.testAll();
  expect(m.status('s1'), 'a server that is off is not probed').toBeUndefined();
  await m.setEnabled('s1', true);
  expect(store[0].disabled).toBe(false);
  expect([m.enabledCount(), m.disabledCount()]).toEqual([2, 0]);
});

test('błąd zapisu przełącznika zostawia serwer taki, jaki był, i go pokazuje', async () => {
  const { tauri, store } = makeTauri([stdioServer]);
  const m = new McpModel(tauri);
  await m.load();
  tauri.updateMcpServer = () => Promise.reject(new Error('zły zapis'));
  await m.setEnabled('s1', false);
  expect(store[0].disabled).toBe(false);
  expect(m.servers()[0].disabled).toBe(false);
  expect(m.error()).toBe('zły zapis');
});
