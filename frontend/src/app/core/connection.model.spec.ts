import { expect, test, vi } from 'vitest';
import { ConnectionModel } from './connection.model';
import { TauriService } from './tauri.service';
import type { ConnectionStatus } from './types';

const ok: ConnectionStatus = {
  ok: true,
  message: 'Połączono · 2 modele · 40 ms',
  models: ['qwen3-27b', 'gemma3'],
  status: 200,
  latencyMs: 40,
};

function tauriWith(result: () => Promise<ConnectionStatus>) {
  const tauri = new TauriService();
  tauri.testConnection = vi.fn(result);
  return tauri;
}

test('przed pierwszym sprawdzeniem stan jest nieznany', () => {
  const m = new ConnectionModel(tauriWith(() => Promise.resolve(ok)));
  expect(m.state()).toBe('unknown');
  expect(m.status()).toBeNull();
});

test('udane sprawdzenie zapisuje wynik i stan ok', async () => {
  const m = new ConnectionModel(tauriWith(() => Promise.resolve(ok)));
  const st = await m.check();
  expect(st.ok).toBe(true);
  expect(m.state()).toBe('ok');
  expect(m.status()?.models).toEqual(['qwen3-27b', 'gemma3']);
});

test('w trakcie sprawdzania stan to checking', async () => {
  let resolve!: (s: ConnectionStatus) => void;
  const m = new ConnectionModel(tauriWith(() => new Promise((r) => (resolve = r))));
  const pending = m.check();
  expect(m.state()).toBe('checking');
  resolve(ok);
  await pending;
  expect(m.state()).toBe('ok');
});

test('wartości z formularza trafiają do backendu', async () => {
  const tauri = tauriWith(() => Promise.resolve(ok));
  const m = new ConnectionModel(tauri);
  await m.check({ apiBase: 'http://h:9/v1', apiKey: 'k' });
  expect(tauri.testConnection).toHaveBeenCalledWith({ apiBase: 'http://h:9/v1', apiKey: 'k' });
});

test('odpowiedź 401 i wyjątek backendu dają stan error z komunikatem', async () => {
  const m = new ConnectionModel(
    tauriWith(() =>
      Promise.resolve({
        ok: false,
        message: 'serwer wymaga klucza API',
        models: [],
        status: 401,
        latencyMs: null,
      }),
    ),
  );
  await m.check();
  expect(m.state()).toBe('error');
  expect(m.status()?.message).toContain('klucza');

  const broken = new ConnectionModel(tauriWith(() => Promise.reject(new Error('Brak backendu'))));
  await broken.check();
  expect(broken.state()).toBe('error');
  expect(broken.status()?.message).toContain('Brak backendu');
});

function tabby(loaded: string | null | Error) {
  const tauri = tauriWith(() => Promise.resolve(ok));
  tauri.serverModels = vi.fn(() =>
    loaded instanceof Error
      ? Promise.reject(loaded)
      : Promise.resolve({ loaded, available: ['qwen3-27b', 'gemma3'] }),
  );
  return tauri;
}

test('ostatni model jest gotowy: na liście serwera i (TabbyAPI) załadowany', async () => {
  const m = new ConnectionModel(tabby('qwen3-27b'));
  await m.check();
  await m.verifyModel('qwen3-27b');
  expect(m.state()).toBe('ok');
  expect(m.modelIssue()).toBeNull();
});

test('serwer nie zna modelu i nie ma jednoznacznego zastępstwa — ostrzeżenie', async () => {
  const m = new ConnectionModel(tabby(null));
  await m.check();
  expect(await m.verifyModel('llama-70b')).toBeNull();
  expect(m.state()).toBe('warn');
  expect(m.modelIssue()?.label).toBe('model niedostępny na serwerze');
  expect(m.modelIssue()?.detail).toContain('llama-70b');
});

test('wpisana nazwa nieznana serwerowi, ale TabbyAPI ma załadowany model — przejmujemy jego nazwę', async () => {
  const tauri = tauriWith(() => Promise.resolve({ ...ok, models: ['Qwen4-35B-A3B-exl3-4.17bpw'] }));
  tauri.serverModels = vi.fn(() =>
    Promise.resolve({
      loaded: 'Qwen4-35B-A3B-exl3-4.17bpw',
      available: ['Qwen4-35B-A3B-exl3-4.17bpw', 'Qwen3.6-27B-exl3-4bpw'],
    }),
  );
  const m = new ConnectionModel(tauri);
  await m.check();
  expect(await m.verifyModel('qwen4-35b-a3b')).toBe('Qwen4-35B-A3B-exl3-4.17bpw');
  expect(m.state()).toBe('ok');
});

test('test niezapisanych wartości z formularza nie służy do weryfikacji modelu zapisanego serwera', async () => {
  const tauri = tauriWith(() => Promise.resolve({ ...ok, models: ['gemma3'] }));
  tauri.serverModels = vi.fn(() => Promise.reject(new Error('nie TabbyAPI')));
  const m = new ConnectionModel(tauri);
  await m.check({ apiBase: 'http://inny:1234', apiKey: '' });
  expect(m.status()?.ok).toBe(true);
  expect(await m.verifyModel('qwen'), 'another server answered: nothing to replace').toBeNull();
  expect(m.modelIssue()).toBeNull();
  await m.check();
  expect(await m.verifyModel('qwen')).toBe('gemma3');
});

test('serwer bez zarządzania modelami z jednym modelem — przejmujemy go', async () => {
  const tauri = tauriWith(() => Promise.resolve({ ...ok, models: ['gemma3'] }));
  tauri.serverModels = vi.fn(() => Promise.reject(new Error('nie TabbyAPI')));
  const m = new ConnectionModel(tauri);
  await m.check();
  expect(await m.verifyModel('gemma')).toBe('gemma3');
  expect(m.modelIssue()).toBeNull();
});

test('TabbyAPI ma załadowany inny model (albo żaden) — ostrzeżenie', async () => {
  const m = new ConnectionModel(tabby('gemma3'));
  await m.check();
  await m.verifyModel('qwen3-27b');
  expect(m.state()).toBe('warn');
  expect(m.modelIssue()?.label).toBe('model nie jest załadowany');
  expect(m.modelIssue()?.detail).toContain('gemma3');

  const none = new ConnectionModel(tabby(null));
  await none.check();
  await none.verifyModel('qwen3-27b');
  expect(none.modelIssue()?.label).toBe('model nie jest załadowany');
});

test('serwer bez zarządzania modelami (nie TabbyAPI) — wystarczy lista modeli', async () => {
  const m = new ConnectionModel(tabby(new Error('Ten serwer nie obsługuje zarządzania modelami')));
  await m.check();
  await m.verifyModel('gemma3');
  expect(m.state()).toBe('ok');
});

test('bez połączenia albo bez wybranego modelu nie ma czego weryfikować', async () => {
  const down = new ConnectionModel(
    tauriWith(() => Promise.resolve({ ...ok, ok: false, models: [] })),
  );
  await down.check();
  await down.verifyModel('qwen3-27b');
  expect(down.state()).toBe('error');
  expect(down.modelIssue()).toBeNull();

  const m = new ConnectionModel(tabby('gemma3'));
  await m.check();
  await m.verifyModel('');
  expect(m.state()).toBe('ok');
});

const down: ConnectionStatus = {
  ok: false,
  message: 'Nie można połączyć się z serwerem',
  models: [],
  status: null,
  latencyMs: null,
};

test('po utracie połączenia sprawdza co X ms (po cichu), aż wróci', async () => {
  vi.useFakeTimers();
  try {
    const answers = [down, down, down, ok];
    const tauri = tauriWith(() => Promise.resolve(answers.shift() ?? ok));
    const m = new ConnectionModel(tauri);
    m.setRetry(1000, 60);
    await m.check();
    expect(m.retrying()).toBe(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(m.state()).toBe('error');
    await vi.advanceTimersByTimeAsync(2000);
    expect(tauri.testConnection).toHaveBeenCalledTimes(4);
    expect(m.state()).toBe('ok');
    expect(m.retrying()).toBe(false);
    await vi.advanceTimersByTimeAsync(5000);
    expect(tauri.testConnection).toHaveBeenCalledTimes(4);
  } finally {
    vi.useRealTimers();
  }
});

test('przestaje ponawiać po Y sekundach; bez ponawiania przy 0 i przy teście z formularza', async () => {
  vi.useFakeTimers();
  try {
    const tauri = tauriWith(() => Promise.resolve(down));
    const m = new ConnectionModel(tauri);
    m.setRetry(1000, 3);
    await m.check();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(tauri.testConnection).toHaveBeenCalledTimes(4);
    expect(m.retrying()).toBe(false);
    expect(m.gaveUp()).toBe(true);
    await m.check();
    expect(m.gaveUp()).toBe(false);
    expect(m.retrying()).toBe(true);

    const t2 = tauriWith(() => Promise.resolve(down));
    const off = new ConnectionModel(t2);
    off.setRetry(0, 60);
    await off.check();
    await off.check({ apiBase: 'http://x/v1', apiKey: '' });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(t2.testConnection).toHaveBeenCalledTimes(2);
    expect(off.retrying()).toBe(false);

    const t3 = tauriWith(() => Promise.resolve(down));
    const form = new ConnectionModel(t3);
    form.setRetry(1000, 60);
    await form.check({ apiBase: 'http://x/v1', apiKey: '' });
    await vi.advanceTimersByTimeAsync(5000);
    expect(t3.testConnection).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});

test('spóźniony wynik sprawdzenia poprzedniego połączenia nie nadpisuje nowego', async () => {
  const answers: ((s: ConnectionStatus) => void)[] = [];
  const m = new ConnectionModel(tauriWith(() => new Promise((r) => answers.push(r))));
  const first = m.check(); // server A, slow
  const second = m.check(); // the user switched to B meanwhile
  answers[1]({ ...ok, message: 'B', models: ['model-b'] });
  await second;
  answers[0]({ ok: false, message: 'A nie odpowiada', models: [], status: null, latencyMs: null });
  const late = await first;
  expect(late.message).toBe('A nie odpowiada'); // the caller still gets its own answer
  expect(m.status()?.models).toEqual(['model-b']);
  expect(m.state()).toBe('ok');
  expect(m.retrying()).toBe(false);
});
