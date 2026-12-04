import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { McpComponent } from './mcp.component';
import { TauriService } from '../../core/tauri.service';
import { McpServer, McpServerInput } from '../../core/types';

const filesystem: McpServer = {
  id: 's1',
  name: 'filesystem',
  transport: 'stdio',
  command: 'npx',
  args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
  url: '',
  env: {},
  cwd: '',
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
    const i = store.findIndex(s => s.id === id);
    store[i] = { id, ...input };
    return Promise.resolve(store[i]);
  });
  tauri.deleteMcpServer = vi.fn((id: string) => {
    store.splice(store.findIndex(s => s.id === id), 1);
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

async function renderView(servers?: McpServer[]) {
  const mock = mockTauri(servers);
  await render(McpComponent, { providers: [{ provide: TauriService, useValue: mock.tauri }] });
  await screen.findByRole('heading', { name: /narzędzia mcp/i });
  return mock;
}

function type(label: RegExp, value: string): void {
  const el = screen.getByLabelText(label) as HTMLInputElement | HTMLTextAreaElement;
  el.value = value;
  el.dispatchEvent(new Event('input'));
}

test('lista serwerów: polecenie lub URL, statusy po sprawdzeniu i licznik połączonych', async () => {
  await renderView();
  expect(await screen.findByText('filesystem')).toBeTruthy();
  expect(screen.getByText('npx -y @modelcontextprotocol/server-filesystem D:\\Dane')).toBeTruthy();
  expect(screen.getByText('http://127.0.0.1:8443/sse')).toBeTruthy();
  expect(await screen.findByText(/serwer odpowiada · 3 narzędzia/i)).toBeTruthy();
  expect(screen.getByText(/nie udało się połączyć z serwerem/i)).toBeTruthy();
  expect(screen.getByText('1 z 2 serwerów połączonych')).toBeTruthy();
});

test('pusta lista zaprasza do dodania serwera', async () => {
  await renderView([]);
  expect(await screen.findByText(/nie masz jeszcze serwerów mcp/i)).toBeTruthy();
});

test('dodawanie stdio: tylko pola stdio, argumenty po jednym w linii, zapis zamyka okno', async () => {
  const { tauri } = await renderView([]);
  screen.getByRole('button', { name: /dodaj serwer/i }).click();
  const dialog = await screen.findByRole('dialog', { name: /dodaj serwer/i });
  expect(within(dialog).queryByLabelText(/^url/i)).toBeNull();
  type(/nazwa/i, 'fetch');
  type(/polecenie/i, 'uvx');
  type(/argumenty/i, 'mcp-server-fetch\n\n--verbose');
  within(dialog).getByRole('button', { name: /zapisz/i }).click();
  await waitFor(() =>
    expect(tauri.addMcpServer).toHaveBeenCalledWith({
      name: 'fetch', transport: 'stdio', command: 'uvx', args: ['mcp-server-fetch', '--verbose'], url: '', env: {}, cwd: '',
    }),
  );
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(await screen.findByText('fetch')).toBeTruthy();
});

test('SSE pokazuje tylko URL, a test w oknie nic nie zapisuje', async () => {
  const { tauri } = await renderView([]);
  screen.getByRole('button', { name: /dodaj serwer/i }).click();
  const dialog = await screen.findByRole('dialog');
  within(dialog).getByRole('radio', { name: 'SSE (starszy)' }).click();
  await waitFor(() => expect(within(dialog).queryByLabelText(/polecenie/i)).toBeNull());
  type(/nazwa/i, 'github');
  type(/^url/i, 'http://127.0.0.1:8443/sse');
  within(dialog).getByRole('button', { name: /testuj połączenie/i }).click();
  expect(await within(dialog).findByText(/nie udało się połączyć/i)).toBeTruthy();
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
});

test('zapis bez nazwy pokazuje błąd w oknie i nic nie wysyła', async () => {
  const { tauri } = await renderView([]);
  screen.getByRole('button', { name: /dodaj serwer/i }).click();
  const dialog = await screen.findByRole('dialog');
  within(dialog).getByRole('button', { name: /zapisz/i }).click();
  expect(await within(dialog).findByText(/nazwa serwera jest wymagana/i)).toBeTruthy();
  expect(tauri.addMcpServer).not.toHaveBeenCalled();
});

test('edycja wypełnia okno i zapisuje zmiany; usuwanie usuwa serwer', async () => {
  const { tauri } = await renderView();
  (await screen.findByRole('button', { name: 'Edytuj filesystem' })).click();
  const dialog = await screen.findByRole('dialog', { name: /edytuj serwer/i });
  expect((within(dialog).getByLabelText(/argumenty/i) as HTMLTextAreaElement).value).toBe(
    '-y\n@modelcontextprotocol/server-filesystem\nD:\\Dane',
  );
  type(/nazwa/i, 'pliki');
  within(dialog).getByRole('button', { name: /zapisz/i }).click();
  await waitFor(() => expect(tauri.updateMcpServer).toHaveBeenCalledWith('s1', expect.objectContaining({ name: 'pliki' })));

  screen.getByRole('button', { name: 'Usuń github' }).click();
  await waitFor(() => expect(tauri.deleteMcpServer).toHaveBeenCalledWith('s2'));
  await waitFor(() => expect(screen.queryByText('github')).toBeNull());
});

test('widok JSON pokazuje konfigurację w formacie mcpServers', async () => {
  await renderView();
  (await screen.findByRole('switch', { name: /konfiguracja json/i })).click();
  const json = await screen.findByLabelText(/konfiguracja serwerów mcp/i);
  const parsed = JSON.parse(json.textContent ?? '');
  expect(parsed.mcpServers.filesystem).toEqual({
    command: 'npx', args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
  });
  expect(parsed.mcpServers.github).toEqual({ type: 'sse', url: 'http://127.0.0.1:8443/sse' });
});
