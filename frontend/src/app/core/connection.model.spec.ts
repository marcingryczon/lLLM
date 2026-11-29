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
  const m = new ConnectionModel(tauriWith(() => new Promise(r => (resolve = r))));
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
      Promise.resolve({ ok: false, message: 'serwer wymaga klucza API', models: [], status: 401, latencyMs: null }),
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
