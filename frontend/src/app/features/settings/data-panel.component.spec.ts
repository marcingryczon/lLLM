import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { DataPanelComponent } from './data-panel.component';
import { SettingsModel } from './settings.model';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { AppSettings, BackupInfo, CopyInfo, ImportReport } from '../../core/types';

const INFO: BackupInfo = {
  dir: 'D:/lLLM/backups',
  count: 7,
  bytes: 43_200_000,
  lastMs: Date.now(),
};

async function setup(over: Partial<TauriService> = {}, form: Partial<AppSettings> = {}) {
  const tauri = new TauriService();
  tauri.backupInfo = vi.fn(async () => INFO);
  tauri.backupNow = vi.fn(async () => ({ ...INFO, count: 8 }));
  tauri.openBackupFolder = vi.fn(async () => {});
  tauri.exportData = vi.fn(async () => 'C:/Users/u/Downloads/lLLM-2026-12-06.json');
  tauri.importData = vi.fn(async (): Promise<ImportReport | null> => ({
    sessions: 12,
    sessionsSkipped: 3,
    messages: 240,
    memory: 4,
    memorySkipped: 0,
    settings: true,
  }));
  tauri.getSettings = vi.fn(async () => ({ dbBackup: true, dbBackupKeep: 7 }) as AppSettings);
  tauri.pickFolder = vi.fn(async () => 'E:/Kopie');
  Object.assign(tauri, over);
  const model = new SettingsModel(tauri);
  model.form.set({
    dbBackup: true,
    backupMode: 'interval',
    backupEveryHours: 24,
    backupDir: '',
    dbBackupKeep: 7,
    ...form,
  } as never);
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

test('kopia zapasowa: przełącznik, tryb, co ile, folder i liczba kopii idą do formularza ustawień', async () => {
  const { model } = await setup();
  expect(await screen.findByText(/7 kopii, 41,2 MB/)).toBeTruthy();
  const sw = screen.getByRole('switch', { name: 'Twórz kopie zapasowe' });
  expect(sw.getAttribute('aria-checked')).toBe('true');

  const cyclic = screen.getByRole('radio', { name: 'Cyklicznie' }) as HTMLInputElement;
  expect(cyclic.checked).toBe(true);
  const every = screen.getByRole('spinbutton', { name: 'Co ile' }) as HTMLInputElement;
  const unit = screen.getByRole('combobox', { name: 'Jednostka' }) as HTMLSelectElement;
  // 24 h is shown as 1 day
  expect([every.value, unit.value]).toEqual(['1', 'days']);
  every.value = '3';
  every.dispatchEvent(new Event('input'));
  expect(model.form()!.backupEveryHours).toBe(72);
  unit.value = 'hours';
  unit.dispatchEvent(new Event('change'));
  expect(model.form()!.backupEveryHours).toBe(3);

  // the default folder is shown until another is chosen
  const folder = screen.getByRole('textbox', { name: 'Folder kopii' }) as HTMLInputElement;
  expect(folder.value).toBe('D:/lLLM/backups');
  screen.getByRole('button', { name: 'Wybierz folder kopii' }).click();
  await waitFor(() => expect(model.form()!.backupDir).toBe('E:/Kopie'));
  expect(folder.value).toBe('E:/Kopie');

  const keep = screen.getByRole('spinbutton', { name: 'Zachowaj ostatnie' }) as HTMLInputElement;
  keep.value = '3';
  keep.dispatchEvent(new Event('input'));
  expect(model.form()!.dbBackupKeep).toBe(3);

  (screen.getByRole('radio', { name: 'Jednorazowo' }) as HTMLInputElement).click();
  expect(model.form()!.backupMode).toBe('once');
  await waitFor(() => expect(screen.queryByRole('spinbutton', { name: 'Co ile' })).toBeNull());

  sw.click();
  expect(model.form()!.dbBackup).toBe(false);
});

test('kopie wyłączone: tylko przełącznik i opis', async () => {
  await setup({}, { dbBackup: false });
  const sw = await screen.findByRole('switch', { name: 'Twórz kopie zapasowe' });
  expect(sw.getAttribute('aria-checked')).toBe('false');
  expect(screen.queryByRole('radio')).toBeNull();
  expect(screen.queryByRole('button', { name: 'Utwórz kopię teraz' })).toBeNull();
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
  expect(
    await screen.findByText('Zapisano: C:/Users/u/Downloads/lLLM-2026-12-06.json'),
  ).toBeTruthy();
  expect(tauri.exportData).toHaveBeenCalled();
});

test('import wybranych części: wynik, odświeżenie listy rozmów i ustawień', async () => {
  const { tauri, state } = await setup();
  const reload = state.sessionsReload();
  screen.getByRole('checkbox', { name: 'Pamięć' }).click();
  screen.getByRole('checkbox', { name: 'Ustawienia' }).click();
  screen.getByRole('button', { name: 'Importuj z pliku…' }).click();
  await waitFor(() =>
    expect(tauri.importData).toHaveBeenCalledWith({
      sessions: true,
      settings: true,
      memory: false,
    }),
  );
  expect(
    await screen.findByText(/Zaimportowano 12 rozmów, 4 wpisy pamięci i ustawienia/),
  ).toBeTruthy();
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

  tauri.importData = vi.fn(async () => {
    throw 'Ten plik nie jest kopią lLLM.';
  });
  await waitFor(() => expect(btn.disabled).toBe(false));
  btn.click();
  expect((await screen.findByRole('alert')).textContent).toContain('Ten plik nie jest kopią lLLM.');
});

const COPY: CopyInfo = {
  path: 'D:/lLLM/backups/lLLM-2026-12-18-0800.zip',
  sessions: 41,
  messages: 980,
  attachments: 3,
  writtenMs: new Date(2026, 11, 18, 8, 0).getTime(),
};

test('przywracanie z kopii: najpierw pokazuje, co jest w kopii, i pyta; „Anuluj” niczego nie zmienia', async () => {
  const restore = vi.fn(async () => true);
  const { tauri } = await setup(
    { inspectBackupCopy: vi.fn(async () => COPY), restoreBackupCopy: restore },
    { dbBackup: false },
  );
  // Visible also with copies switched off: a copy may come from elsewhere.
  screen.getByRole('button', { name: 'Przywróć z kopii…' }).click();
  const dialog = within(await screen.findByRole('dialog', { name: 'Przywrócić kopię?' }));
  expect(tauri.inspectBackupCopy).toHaveBeenCalledExactlyOnceWith(null);
  const text = (await screen.findByRole('dialog')).textContent ?? '';
  expect(text).toContain('41 rozmów');
  expect(text).toContain('980 wiadomości');
  expect(text).toContain('odłożona');
  dialog.getByRole('button', { name: 'Anuluj' }).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(restore).not.toHaveBeenCalled();

  screen.getByRole('button', { name: 'Przywróć z kopii…' }).click();
  const again = within(await screen.findByRole('dialog', { name: 'Przywrócić kopię?' }));
  again.getByRole('button', { name: 'Przywróć i uruchom ponownie' }).click();
  await waitFor(() => expect(restore).toHaveBeenCalledExactlyOnceWith(COPY.path));
});

test('przywracanie z kopii: zły plik = komunikat, w wersji deweloperskiej prośba o ponowne uruchomienie', async () => {
  await setup({
    inspectBackupCopy: vi.fn(async () => {
      throw 'To nie jest kopia lLLM (plik ZIP z bazą rozmów).';
    }),
  });
  screen.getByRole('button', { name: 'Przywróć z kopii…' }).click();
  expect((await screen.findByRole('alert')).textContent).toContain('To nie jest kopia lLLM');
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('przywracanie z kopii: wersja bez restartu prosi o ponowne uruchomienie', async () => {
  await setup({
    inspectBackupCopy: vi.fn(async () => COPY),
    restoreBackupCopy: vi.fn(async () => false),
  });
  screen.getByRole('button', { name: 'Przywróć z kopii…' }).click();
  const dialog = within(await screen.findByRole('dialog', { name: 'Przywrócić kopię?' }));
  dialog.getByRole('button', { name: 'Przywróć i uruchom ponownie' }).click();
  expect((await screen.findByRole('status')).textContent).toContain('Uruchom program ponownie');
});
