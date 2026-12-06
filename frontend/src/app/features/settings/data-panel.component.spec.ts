import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { DataPanelComponent } from './data-panel.component';
import { SettingsModel } from './settings.model';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { AppSettings, BackupInfo, ImportReport } from '../../core/types';

const INFO: BackupInfo = { dir: 'D:/lLLM/backups', count: 7, bytes: 43_200_000, lastMs: Date.now() };

async function setup(over: Partial<TauriService> = {}) {
  const tauri = new TauriService();
  tauri.backupInfo = vi.fn(async () => INFO);
  tauri.backupNow = vi.fn(async () => ({ ...INFO, count: 8 }));
  tauri.openBackupFolder = vi.fn(async () => {});
  tauri.exportData = vi.fn(async () => 'C:/Users/u/Downloads/lLLM-2026-12-06.json');
  tauri.importData = vi.fn(async (): Promise<ImportReport | null> => ({
    sessions: 12, sessionsSkipped: 3, messages: 240, memory: 4, memorySkipped: 0, settings: true,
  }));
  tauri.getSettings = vi.fn(async () => ({ dbBackup: true, dbBackupKeep: 7 }) as AppSettings);
  Object.assign(tauri, over);
  const model = new SettingsModel(tauri);
  model.form.set({ dbBackup: true, dbBackupKeep: 7 } as never);
  const state = new AppState();
  await render(DataPanelComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: SettingsModel, useValue: model },
      { provide: AppState, useValue: state },
    ],
  });
  return { tauri, model, state };
}

test('kopia bazy: przełącznik i liczba kopii idą do formularza ustawień, opis ostatniej kopii', async () => {
  const { model } = await setup();
  expect(await screen.findByText(/7 kopii, 41,2 MB/)).toBeTruthy();
  const sw = screen.getByRole('switch', { name: 'Codzienna kopia przy starcie' });
  expect(sw.getAttribute('aria-checked')).toBe('true');
  sw.click();
  expect(model.form()!.dbBackup).toBe(false);
  const keep = screen.getByRole('spinbutton', { name: 'Zachowaj ostatnie' }) as HTMLInputElement;
  keep.value = '3';
  keep.dispatchEvent(new Event('input'));
  expect(model.form()!.dbBackupKeep).toBe(3);
});

test('„Utwórz kopię teraz” i „Otwórz folder kopii”', async () => {
  const { tauri } = await setup();
  await screen.findByText(/7 kopii/);
  screen.getByRole('button', { name: 'Utwórz kopię teraz' }).click();
  expect(await screen.findByText(/8 kopii/)).toBeTruthy();
  screen.getByRole('button', { name: 'Otwórz folder kopii' }).click();
  expect(tauri.openBackupFolder).toHaveBeenCalled();
});

test('eksport zapisuje plik i mówi gdzie', async () => {
  const { tauri } = await setup();
  screen.getByRole('button', { name: 'Eksportuj do pliku…' }).click();
  expect(await screen.findByText('Zapisano: C:/Users/u/Downloads/lLLM-2026-12-06.json')).toBeTruthy();
  expect(tauri.exportData).toHaveBeenCalled();
});

test('import wybranych części: wynik, odświeżenie listy rozmów i ustawień', async () => {
  const { tauri, state } = await setup();
  const reload = state.sessionsReload();
  screen.getByRole('checkbox', { name: 'Pamięć' }).click();
  screen.getByRole('checkbox', { name: 'Ustawienia' }).click();
  screen.getByRole('button', { name: 'Importuj z pliku…' }).click();
  await waitFor(() => expect(tauri.importData).toHaveBeenCalledWith({ sessions: true, settings: true, memory: false }));
  expect(await screen.findByText(/Zaimportowano 12 rozmów, 4 wpisy pamięci i ustawienia/)).toBeTruthy();
  expect(state.sessionsReload()).toBe(reload + 1);
  expect(tauri.getSettings).toHaveBeenCalled();
});

test('bez zaznaczonych części import jest wyłączony; anulowany dialog nic nie zmienia; błąd jako alert', async () => {
  const importData = vi.fn(async (): Promise<ImportReport | null> => null);
  const { tauri } = await setup({ importData });
  screen.getByRole('checkbox', { name: 'Rozmowy' }).click();
  screen.getByRole('checkbox', { name: 'Pamięć' }).click();
  const btn = screen.getByRole('button', { name: 'Importuj z pliku…' }) as HTMLButtonElement;
  await waitFor(() => expect(btn.disabled).toBe(true));
  screen.getByRole('checkbox', { name: 'Rozmowy' }).click();
  await waitFor(() => expect(btn.disabled).toBe(false));
  btn.click();
  await waitFor(() => expect(importData).toHaveBeenCalled());
  expect(screen.queryByText(/Zaimportowano/)).toBeNull();

  tauri.importData = vi.fn(async () => { throw 'Ten plik nie jest kopią lLLM.'; });
  await waitFor(() => expect(btn.disabled).toBe(false));
  btn.click();
  expect((await screen.findByRole('alert')).textContent).toContain('Ten plik nie jest kopią lLLM.');
});
