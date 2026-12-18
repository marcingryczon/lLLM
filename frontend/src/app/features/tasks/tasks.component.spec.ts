import { render, screen, waitFor } from '@testing-library/angular';
import { expect, test, vi } from 'vitest';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { AppSettings, ScheduledTask } from '../../core/types';
import { TasksComponent } from './tasks.component';
import { newTask, scheduleLabel } from './tasks.model';

async function setup(tasks: ScheduledTask[], settings: Partial<AppSettings> = {}) {
  let list = tasks;
  const changed: (() => void)[] = [];
  const tauri = new TauriService();
  tauri.scheduledTasks = async () => list;
  tauri.saveScheduledTask = vi.fn(async (x: ScheduledTask) => {
    list = [...list.filter((y) => y.id !== x.id), { ...x, id: x.id || 'nowe' }];
    return x.id || 'nowe';
  });
  tauri.runScheduledTask = vi.fn(async () => true);
  tauri.deleteScheduledTask = vi.fn(async (id: string) => {
    list = list.filter((x) => x.id !== id);
  });
  tauri.onTasksChanged = async (handler) => {
    changed.push(handler);
    return () => undefined;
  };
  const state = new AppState();
  state.settings.set({ tray: true, closeToTray: false, ...settings } as AppSettings);
  await render(TasksComponent, {
    providers: [
      { provide: TauriService, useValue: tauri },
      { provide: AppState, useValue: state },
    ],
  });
  const setList = (next: ScheduledTask[]) => {
    list = next;
    changed.forEach((f) => f());
  };
  return { tauri, state, setList };
}

function type(field: HTMLElement, value: string) {
  (field as HTMLInputElement).value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

test('pora zadania w słowach', () => {
  expect(scheduleLabel({ ...newTask(), days: [1, 2, 3, 4, 5, 6, 7] })).toBe('codziennie o 08:00');
  expect(scheduleLabel({ ...newTask(), days: [3, 1] })).toMatch(/^pon\.?, śr\.? o 08:00$/);
  expect(scheduleLabel({ ...newTask(), everyHours: 6 })).toBe('co 6 godzin');
  expect(scheduleLabel({ ...newTask(), everyHours: 1 })).toBe('co godzinę');
});

test('nowe zadanie: domyślnie tylko czyta; dni, godzina i zapis', async () => {
  const { tauri } = await setup([]);
  expect(await screen.findByText(/zadanie to pytanie/i)).toBeTruthy();
  expect(
    screen.getByRole('switch', { name: /może zmieniać/i }).getAttribute('aria-checked'),
    'safe by default',
  ).toBe('false');
  expect(screen.getByText(/zamknięcie okna kończy/i)).toBeTruthy();
  type(screen.getByRole('textbox', { name: /nazwa/i }), 'Przegląd');
  type(
    screen.getByRole('textbox', { name: /co model ma zrobić/i }),
    'Co się zmieniło w projekcie?',
  );
  type(screen.getByLabelText('Godzina'), '07:15');
  screen.getByRole('button', { name: 'sobota' }).click();
  screen.getByRole('button', { name: 'Zapisz' }).click();
  await screen.findByText('Zapisano.');
  const sent = vi.mocked(tauri.saveScheduledTask).mock.calls[0][0];
  expect(sent).toMatchObject({
    name: 'Przegląd',
    time: '07:15',
    days: [1, 2, 3, 4, 5, 6],
    readOnly: true,
    enabled: true,
  });
  expect(screen.getByRole('button', { name: /^przegląd/i }).getAttribute('aria-current')).toBe(
    'true',
  );
});

test('zadanie można uruchomić od razu; błąd i ostatnia rozmowa są widoczne, a wpisywany tekst zostaje', async () => {
  const task = { ...newTask(), id: 'a', name: 'Raport', prompt: 'x', nextRunMs: 1_800_000_000_000 };
  const { tauri, state, setList } = await setup([task], { closeToTray: true });
  (await screen.findByRole('button', { name: 'Uruchom teraz' })).click();
  await waitFor(() => expect(tauri.runScheduledTask).toHaveBeenCalledWith('a'));
  expect(screen.queryByText(/zamknięcie okna kończy/i)).toBeNull();

  type(screen.getByRole('textbox', { name: /nazwa/i }), 'Raport dzienny');
  setList([
    { ...task, lastRunMs: 1_700_000_000_000, lastSession: 's9', lastError: 'brak serwera' },
  ]);
  expect(await screen.findByText(/brak serwera/)).toBeTruthy();
  expect(screen.getByRole<HTMLInputElement>('textbox', { name: /nazwa/i }).value).toBe(
    'Raport dzienny',
  );
  const session = { id: 's9', title: 'Raport · 17.12' };
  tauri.listSessions = async () => [session as never];
  state.openSettings('tasks');
  screen.getByRole('button', { name: /otwórz ostatnią/i }).click();
  await waitFor(() => expect(state.sessionId()).toBe('s9'));
  expect(state.settingsSection()).toBeNull();
});

const PROFILES = [
  {
    id: 'pc',
    name: 'Tabby · PC',
    apiBase: 'http://pc:5000/v1',
    apiKey: '',
    model: 'qwen',
    maxTokens: null,
    contextLength: null,
  },
  {
    id: 'lap',
    name: 'Laptop',
    apiBase: 'http://laptop:1234/v1',
    apiKey: '',
    model: 'gemma',
    maxTokens: null,
    contextLength: null,
  },
];

test('zadanie może działać na wybranym zapisanym połączeniu; domyślnie aktywne', async () => {
  const task = { ...newTask(), id: 'a', name: 'Raport', prompt: 'x' };
  const { tauri } = await setup([task], { profiles: PROFILES });
  const select = await screen.findByRole<HTMLSelectElement>('combobox', { name: 'Połączenie' });
  expect(select.value).toBe('');
  expect([...select.options].map((o) => o.text)).toEqual([
    'Aktywne połączenie',
    'Tabby · PC',
    'Laptop',
  ]);
  select.value = 'lap';
  select.dispatchEvent(new Event('change', { bubbles: true }));
  screen.getByRole('button', { name: 'Zapisz' }).click();
  await screen.findByText('Zapisano.');
  expect(vi.mocked(tauri.saveScheduledTask).mock.calls[0][0]).toMatchObject({ profile: 'lap' });
});

test('profil zadania usunięty: widać to i zadanie idzie na aktywne połączenie, póki nie wybierzesz innego', async () => {
  const task = { ...newTask(), id: 'a', name: 'Raport', prompt: 'x', profile: 'usuniety' };
  await setup([task], { profiles: PROFILES });
  expect(await screen.findByText(/profil tego zadania usunięto/i)).toBeTruthy();
});

test('bez zapisanych profili nie ma wyboru połączenia', async () => {
  await setup([{ ...newTask(), id: 'a', name: 'Raport', prompt: 'x' }]);
  await screen.findByRole('textbox', { name: /nazwa/i });
  expect(screen.queryByRole('combobox', { name: 'Połączenie' })).toBeNull();
});
