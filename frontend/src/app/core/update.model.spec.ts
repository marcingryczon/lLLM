import { TestBed } from '@angular/core/testing';
import { expect, test, vi } from 'vitest';
import { TauriService } from './tauri.service';
import { UpdateModel } from './update.model';
import type { UpdateProgress, UpdateStatus } from './types';

const available: UpdateStatus = {
  currentVersion: '0.1.0',
  available: { version: '0.2.0', notes: 'Nowości', date: '2026-12-05' },
};

function setup(tauri: Partial<TauriService>) {
  TestBed.configureTestingModule({ providers: [{ provide: TauriService, useValue: tauri }] });
  return TestBed.inject(UpdateModel);
}

test('sprawdzenie pokazuje dostępną wersję', async () => {
  const m = setup({ checkUpdate: vi.fn().mockResolvedValue(available) });
  const p = m.check();
  expect(m.state()).toBe('checking');
  await p;
  expect(m.state()).toBe('available');
  expect(m.available()?.version).toBe('0.2.0');
  expect(m.currentVersion()).toBe('0.1.0');
});

test('brak nowszej wersji = aktualna', async () => {
  const m = setup({
    checkUpdate: vi.fn().mockResolvedValue({ currentVersion: '0.2.0', available: null }),
  });
  await m.check();
  expect(m.state()).toBe('current');
  expect(m.available()).toBeNull();
});

test('błąd serwera trafia do komunikatu; ciche sprawdzenie przy starcie go nie pokazuje', async () => {
  const m = setup({
    checkUpdate: vi.fn().mockRejectedValue('Nie udało się sprawdzić aktualizacji: 404'),
  });
  await m.check();
  expect(m.state()).toBe('error');
  expect(m.error()).toContain('404');
  await m.check({ quiet: true });
  expect(m.state()).toBe('idle');
  expect(m.error()).toBeNull();
});

test('instalacja pokazuje postęp pobierania; błąd wraca jako komunikat', async () => {
  let progress: (p: UpdateProgress) => void = () => {};
  let fail: (e: string) => void = () => {};
  const installUpdate = vi.fn(() => new Promise<void>((_, reject) => (fail = reject)));
  const m = setup({
    checkUpdate: vi.fn().mockResolvedValue(available),
    installUpdate,
    onUpdateProgress: vi.fn(async (h) => {
      progress = h;
      return () => {};
    }),
  });
  await m.check();
  const p = m.install();
  expect(m.state()).toBe('installing');
  await vi.waitFor(() => expect(installUpdate).toHaveBeenCalled());
  progress({ downloaded: 50, total: 200 });
  expect(m.progress()).toBe(0.25);
  fail('Aktualizacja nie powiodła się: podpis');
  await p;
  expect(installUpdate).toHaveBeenCalled();
  expect(m.state()).toBe('available');
  expect(m.error()).toContain('podpis');
  expect(m.progress()).toBeNull();
});

test('wersja aplikacji jest znana bez pytania serwera aktualizacji', async () => {
  const checkUpdate = vi.fn();
  const m = setup({ appVersion: vi.fn().mockResolvedValue('0.3.0'), checkUpdate });
  await m.loadVersion();
  expect(m.currentVersion()).toBe('0.3.0');
  expect(checkUpdate).not.toHaveBeenCalled();
});

test('„Pobierz” pobiera bez instalowania; „Zainstaluj” instaluje pobraną wersję', async () => {
  let progress: (p: UpdateProgress) => void = () => {};
  let done: (v: string) => void = () => {};
  const downloadUpdate = vi.fn(() => new Promise<string>((resolve) => (done = resolve)));
  const installDownloadedUpdate = vi.fn(() => new Promise<void>(() => {}));
  const installUpdate = vi.fn();
  const m = setup({
    checkUpdate: vi.fn().mockResolvedValue(available),
    downloadUpdate,
    installDownloadedUpdate,
    installUpdate,
    onUpdateProgress: vi.fn(async (h) => {
      progress = h;
      return () => {};
    }),
  });
  await m.check();
  const p = m.download();
  expect(m.state()).toBe('downloading');
  await vi.waitFor(() => expect(downloadUpdate).toHaveBeenCalled());
  progress({ downloaded: 100, total: 200 });
  expect(m.progress()).toBe(0.5);
  done('0.2.0');
  await p;
  expect(m.state()).toBe('downloaded');
  expect(m.downloaded()).toBe('0.2.0');
  expect(m.progress()).toBeNull();
  expect(installDownloadedUpdate).not.toHaveBeenCalled();
  // a check meanwhile finds the same version: still ready to install
  await m.check();
  expect(m.state()).toBe('downloaded');
  void m.install();
  expect(m.state()).toBe('installing');
  await vi.waitFor(() => expect(installDownloadedUpdate).toHaveBeenCalled());
  expect(installUpdate).not.toHaveBeenCalled();
});

test('błąd pobierania wraca jako komunikat, wersja nadal dostępna', async () => {
  const m = setup({
    checkUpdate: vi.fn().mockResolvedValue(available),
    downloadUpdate: vi.fn().mockRejectedValue('Aktualizacja nie powiodła się: podpis'),
    onUpdateProgress: vi.fn(async () => () => {}),
  });
  await m.check();
  await m.download();
  expect(m.state()).toBe('available');
  expect(m.error()).toContain('podpis');
  expect(m.downloaded()).toBeNull();
});
